use crate::config::{apply_proxy_to_command, load_device_local, load_shared_config, save_shared_config, ProxySettings};
use crate::discovery::active_manifests;
use crate::paths::{atomic_write, expand_path, HubPaths};
use crate::registry::get_manifest;
use crate::{AppError, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const REPO_ZH_URL: &str = "https://github.com/jnMetaCode/agency-agents-zh.git";
const REPO_ZH_SOURCE: &str = "github.com/jnMetaCode/agency-agents-zh";
const REPO_EN_URL: &str = "https://github.com/msitarzewski/agency-agents.git";
const REPO_EN_SOURCE: &str = "github.com/msitarzewski/agency-agents";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub source: String,
    pub file_path: String,
    pub installed_agents: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentSyncResult {
    pub lang: String,
    pub repo_url: String,
    pub added: usize,
    pub updated: usize,
    pub unchanged: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct SubagentMeta {
    #[serde(default)]
    source: String,
}

/// Strips leading emoji / pictographic / variation selector / ZWJ characters from a display name.
pub fn strip_leading_emoji(input: &str) -> String {
    let mut chars = input.trim().chars().peekable();
    while let Some(&ch) = chars.peek() {
        let code = ch as u32;
        let is_emoji_or_decor = ch.is_whitespace()
            || matches!(code,
                0x200D          // ZWJ
                | 0xFE0E..=0xFE0F // variation selectors
                | 0x20E3        // combining enclosing keycap
                | 0x2190..=0x21FF // arrows
                | 0x2300..=0x27BF // misc technical & dingbats
                | 0x2900..=0x2B55 // arrows/misc symbols
                | 0x1F000..=0x1FAFF // emoticons, pictographs, symbols
            );
        if is_emoji_or_decor {
            chars.next();
        } else {
            break;
        }
    }
    let cleaned: String = chars.collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        input.trim().to_string()
    } else {
        trimmed.to_string()
    }
}

/// Parses leading YAML frontmatter (`name:` and `description:`) from an agent markdown file.
pub fn parse_agent_markdown(content: &str) -> Option<(String, String)> {
    let text = content.trim_start_matches('\u{feff}');
    let mut lines = text.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    let mut fm_lines = Vec::new();
    let mut closed = false;
    for line in lines {
        if line.trim() == "---" {
            closed = true;
            break;
        }
        fm_lines.push(line);
    }
    if !closed || fm_lines.is_empty() {
        return None;
    }
    let fm_text = fm_lines.join("\n");
    let parsed: serde_yaml::Value = serde_yaml::from_str(&fm_text).ok()?;
    let raw_name = parsed.get("name")?.as_str()?.trim();
    let raw_desc = parsed.get("description")?.as_str()?.trim();
    if raw_name.is_empty() || raw_desc.is_empty() {
        return None;
    }
    Some((strip_leading_emoji(raw_name), raw_desc.to_string()))
}

fn sanitize_segment(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| !matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*'))
        .collect();
    let trimmed = cleaned.trim_matches(['.', ' ']);
    if trimmed.is_empty() {
        fallback.into()
    } else {
        trimmed.to_string()
    }
}

fn find_subagent_dir(hub: &HubPaths, id: &str) -> Result<Option<(String, PathBuf)>> {
    if !hub.subagents_dir.is_dir() {
        return Ok(None);
    }
    for cat_entry in fs::read_dir(&hub.subagents_dir).map_err(|e| AppError::io(&hub.subagents_dir, e))? {
        let cat_entry = cat_entry.map_err(|e| AppError::io(&hub.subagents_dir, e))?;
        let cat_path = cat_entry.path();
        if !cat_path.is_dir() {
            continue;
        }
        let cat = cat_entry.file_name().to_string_lossy().to_string();
        let candidate = cat_path.join(id.trim());
        if candidate.is_dir() && candidate.join("agent.md").is_file() {
            return Ok(Some((cat, candidate)));
        }
    }
    Ok(None)
}

pub fn list_subagents(hub: &HubPaths) -> Result<Vec<SubagentInfo>> {
    hub.ensure_dirs()?;
    let active = active_manifests(hub)?;
    let target_dirs: Vec<(String, PathBuf)> = active
        .into_iter()
        .filter_map(|(m, _)| {
            let cap = m.capabilities.subagents?;
            Some((m.id, expand_path(&cap.dir)))
        })
        .collect();

    let mut out = Vec::new();
    if !hub.subagents_dir.is_dir() {
        return Ok(out);
    }
    for cat_entry in fs::read_dir(&hub.subagents_dir).map_err(|e| AppError::io(&hub.subagents_dir, e))? {
        let Ok(cat_entry) = cat_entry else { continue };
        let cat_path = cat_entry.path();
        if !cat_path.is_dir() {
            continue;
        }
        let category = cat_entry.file_name().to_string_lossy().to_string();
        let Ok(agent_entries) = fs::read_dir(&cat_path) else { continue };
        for entry in agent_entries.flatten() {
            let dir = entry.path();
            let md_path = dir.join("agent.md");
            if !dir.is_dir() || !md_path.is_file() {
                continue;
            }
            let id = entry.file_name().to_string_lossy().to_string();
            let Ok(text) = fs::read_to_string(&md_path) else { continue };
            let (name, description) = parse_agent_markdown(&text)
                .unwrap_or_else(|| (id.clone(), String::new()));
            let meta_path = dir.join("meta.json");
            let source = if meta_path.is_file() {
                fs::read_to_string(&meta_path)
                    .ok()
                    .and_then(|s| serde_json::from_str::<SubagentMeta>(&s).ok())
                    .map(|m| m.source)
                    .unwrap_or_default()
            } else {
                String::new()
            };
            let installed_agents: Vec<String> = target_dirs
                .iter()
                .filter(|(_, d)| d.join(format!("{id}.md")).is_file())
                .map(|(aid, _)| aid.clone())
                .collect();

            out.push(SubagentInfo {
                id,
                name,
                description,
                category: category.clone(),
                source,
                file_path: md_path.display().to_string(),
                installed_agents,
            });
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)));
    Ok(out)
}

pub fn read_subagent_content(hub: &HubPaths, id: &str) -> Result<String> {
    let (_, dir) = find_subagent_dir(hub, id)?
        .ok_or_else(|| AppError::NotFound(format!("Subagent not found: {id}")))?;
    let md_path = dir.join("agent.md");
    fs::read_to_string(&md_path).map_err(|e| AppError::io(&md_path, e))
}

pub fn upsert_subagent(
    hub: &HubPaths,
    id: &str,
    name: &str,
    description: &str,
    category: &str,
    content: &str,
) -> Result<SubagentInfo> {
    hub.ensure_dirs()?;
    let slug = sanitize_segment(id, "subagent");
    let clean_name = strip_leading_emoji(if name.trim().is_empty() { &slug } else { name });
    let clean_desc = description.trim();
    let cat = sanitize_segment(category, "Default");

    let final_md = if parse_agent_markdown(content).is_some() {
        content.to_string()
    } else {
        format!(
            "---\nname: \"{}\"\ndescription: \"{}\"\n---\n\n{}\n",
            clean_name.replace('"', "'"),
            clean_desc.replace('"', "'"),
            content.trim()
        )
    };

    if let Some((old_cat, old_dir)) = find_subagent_dir(hub, &slug)? {
        if old_cat != cat {
            let _ = fs::remove_dir_all(&old_dir);
        }
    }
    let dest = hub.subagents_dir.join(&cat).join(&slug);
    fs::create_dir_all(&dest).map_err(|e| AppError::io(&dest, e))?;
    let md_path = dest.join("agent.md");
    atomic_write(&md_path, final_md.as_bytes())?;
    let meta = SubagentMeta {
        source: "local".into(),
    };
    atomic_write(&dest.join("meta.json"), serde_json::to_string_pretty(&meta)?.as_bytes())?;

    let list = list_subagents(hub)?;
    list.into_iter()
        .find(|x| x.id == slug)
        .ok_or_else(|| AppError::NotFound(format!("Subagent not found after save: {slug}")))
}

pub fn delete_subagent(hub: &HubPaths, id: &str) -> Result<bool> {
    if let Some((_, dir)) = find_subagent_dir(hub, id)? {
        fs::remove_dir_all(&dir).map_err(|e| AppError::io(&dir, e))?;
        return Ok(true);
    }
    Ok(false)
}

pub fn install_subagent_to_agent(hub: &HubPaths, id: &str, agent_id: &str) -> Result<String> {
    let manifest = get_manifest(hub, agent_id)?;
    let cap = manifest.capabilities.subagents.ok_or_else(|| {
        AppError::Unsupported(format!("Agent '{agent_id}' does not declare subagents directory"))
    })?;
    let content = read_subagent_content(hub, id)?;
    let dir = expand_path(&cap.dir);
    fs::create_dir_all(&dir).map_err(|e| AppError::io(&dir, e))?;
    let target = dir.join(format!("{}.md", id.trim()));
    atomic_write(&target, content.as_bytes())?;
    Ok(target.display().to_string())
}

pub fn uninstall_subagent_from_agent(hub: &HubPaths, id: &str, agent_id: &str) -> Result<()> {
    let manifest = get_manifest(hub, agent_id)?;
    let cap = manifest.capabilities.subagents.ok_or_else(|| {
        AppError::Unsupported(format!("Agent '{agent_id}' does not declare subagents directory"))
    })?;
    let target = expand_path(&cap.dir).join(format!("{}.md", id.trim()));
    if target.is_file() {
        fs::remove_file(&target).map_err(|e| AppError::io(&target, e))?;
    }
    Ok(())
}

/// Imports every valid markdown agent definition under `src_dir` (up to depth 4).
/// Category is taken from the first subdirectory segment under `src_dir` (or `"Default"` at root).
pub fn import_subagents_from_dir(
    hub: &HubPaths,
    src_dir: &Path,
    source_label: &str,
) -> Result<(usize, usize, usize)> {
    if !src_dir.is_dir() {
        return Err(AppError::NotFound(format!(
            "Subagents directory not found: {}",
            src_dir.display()
        )));
    }
    hub.ensure_dirs()?;
    let mut added = 0usize;
    let mut updated = 0usize;
    let mut unchanged = 0usize;

    for entry in walkdir::WalkDir::new(src_dir).max_depth(4).follow_links(false) {
        let Ok(entry) = entry else { continue };
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()).map(|s| s.eq_ignore_ascii_case("md")) != Some(true) {
            continue;
        }
        let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let upper = fname.to_ascii_uppercase();
        if upper == "README.MD"
            || upper == "CONTRIBUTING.MD"
            || upper == "LICENSE.MD"
            || upper == "CHANGELOG.MD"
            || upper == "AGENTS.MD"
            || upper == "CLAUDE.MD"
        {
            continue;
        }
        let Ok(rel) = path.strip_prefix(src_dir) else { continue };
        let parts: Vec<String> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_string())
            .collect();
        if parts.iter().any(|p| p == ".git" || p == "node_modules" || p.starts_with('.')) {
            continue;
        }
        let Ok(content) = fs::read_to_string(path) else { continue };
        if parse_agent_markdown(&content).is_none() {
            continue;
        }
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("agent");
        let slug = sanitize_segment(stem, "agent");
        let category = if parts.len() >= 2 {
            sanitize_segment(&parts[0], "Default")
        } else {
            "Default".into()
        };

        let existing = find_subagent_dir(hub, &slug)?;
        let dest = hub.subagents_dir.join(&category).join(&slug);
        let md_path = dest.join("agent.md");
        match existing {
            Some((old_cat, old_dir)) => {
                let old_md = old_dir.join("agent.md");
                let old_text = fs::read_to_string(&old_md).unwrap_or_default();
                if old_cat == category && old_text == content {
                    unchanged += 1;
                    continue;
                }
                if old_cat != category {
                    let _ = fs::remove_dir_all(&old_dir);
                }
                fs::create_dir_all(&dest).map_err(|e| AppError::io(&dest, e))?;
                atomic_write(&md_path, content.as_bytes())?;
                let meta = SubagentMeta {
                    source: source_label.into(),
                };
                atomic_write(&dest.join("meta.json"), serde_json::to_string_pretty(&meta)?.as_bytes())?;
                updated += 1;
            }
            None => {
                fs::create_dir_all(&dest).map_err(|e| AppError::io(&dest, e))?;
                atomic_write(&md_path, content.as_bytes())?;
                let meta = SubagentMeta {
                    source: source_label.into(),
                };
                atomic_write(&dest.join("meta.json"), serde_json::to_string_pretty(&meta)?.as_bytes())?;
                added += 1;
            }
        }
    }
    Ok((added, updated, unchanged))
}

fn git_run(cwd: &Path, args: &[&str], proxy: &ProxySettings) -> Result<String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(cwd).args(args);
    apply_proxy_to_command(&mut cmd, proxy);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let out = cmd
        .output()
        .map_err(|e| AppError::Sync(format!("Failed to invoke git: {e}")))?;
    if !out.status.success() {
        return Err(AppError::Sync(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn sync_builtin_subagent_repo(hub: &HubPaths, lang: &str) -> Result<SubagentSyncResult> {
    hub.ensure_dirs()?;
    let proxy = load_device_local(hub).map(|c| c.proxy).unwrap_or_default();
    let (eff_lang, repo_url, source_label) = if lang.eq_ignore_ascii_case("en") {
        ("en", REPO_EN_URL, REPO_EN_SOURCE)
    } else {
        ("zh", REPO_ZH_URL, REPO_ZH_SOURCE)
    };
    let mut shared = load_shared_config(hub)?;
    if shared.subagent_source_lang != eff_lang {
        shared.subagent_source_lang = eff_lang.into();
        let _ = save_shared_config(hub, &shared);
    }

    let repo_dir = hub.sync_work_dir.join(format!("subagents_repo_{eff_lang}"));
    if repo_dir.join(".git").is_dir() {
        let _ = git_run(&repo_dir, &["pull", "--ff-only"], &proxy);
    } else {
        if repo_dir.exists() {
            let _ = fs::remove_dir_all(&repo_dir);
        }
        let name = format!("subagents_repo_{eff_lang}");
        git_run(&hub.sync_work_dir, &["clone", "--depth", "1", repo_url, &name], &proxy)?;
    }

    let (added, updated, unchanged) = import_subagents_from_dir(hub, &repo_dir, source_label)?;
    Ok(SubagentSyncResult {
        lang: eff_lang.into(),
        repo_url: repo_url.into(),
        added,
        updated,
        unchanged,
        total: added + updated + unchanged,
    })
}
