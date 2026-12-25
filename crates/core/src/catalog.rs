use crate::drivers::skills::adopt_skill;
use crate::paths::{read_json_or_default, write_json_atomic, HubPaths};
use crate::{AppError, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptTemplate {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub content: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PromptsCatalog {
    prompts: BTreeMap<String, PromptTemplate>,
}

pub fn list_prompts(hub: &HubPaths) -> Result<Vec<PromptTemplate>> {
    let cat: PromptsCatalog = read_json_or_default(&hub.prompts_file())?;
    let mut list: Vec<PromptTemplate> = cat.prompts.into_values().collect();
    list.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(list)
}

pub fn upsert_prompt(hub: &HubPaths, mut prompt: PromptTemplate) -> Result<PromptTemplate> {
    if prompt.title.trim().is_empty() || prompt.content.trim().is_empty() {
        return Err(AppError::Invalid("Prompt requires non-empty title and content".into()));
    }
    if prompt.id.trim().is_empty() {
        prompt.id = uuid::Uuid::new_v4().simple().to_string()[..12].to_string();
    }
    prompt.updated_at = Utc::now().to_rfc3339();
    let mut cat: PromptsCatalog = read_json_or_default(&hub.prompts_file())?;
    cat.prompts.insert(prompt.id.clone(), prompt.clone());
    write_json_atomic(&hub.prompts_file(), &cat)?;
    Ok(prompt)
}

pub fn delete_prompt(hub: &HubPaths, id: &str) -> Result<bool> {
    let mut cat: PromptsCatalog = read_json_or_default(&hub.prompts_file())?;
    let removed = cat.prompts.remove(id.trim()).is_some();
    if removed {
        write_json_atomic(&hub.prompts_file(), &cat)?;
    }
    Ok(removed)
}

/// Extracts `{{var}}` variable names from a prompt template in order of first appearance.
pub fn extract_prompt_vars(template: &str) -> Vec<String> {
    let mut vars = Vec::new();
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            break;
        };
        let key = after[..end].trim();
        if !key.is_empty() && !key.starts_with("secret:") && !vars.contains(&key.to_string()) {
            vars.push(key.to_string());
        }
        rest = &after[end + 2..];
    }
    vars
}

/// Interpolates `{{var}}` placeholders in a prompt template.
pub fn render_prompt(template: &str, values: &BTreeMap<String, String>) -> String {
    let mut out = template.to_string();
    for (k, v) in values {
        out = out.replace(&format!("{{{{{k}}}}}"), v);
        out = out.replace(&format!("{{{{ {k} }}}}"), v);
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillRepoSource {
    pub id: String,
    pub name: String,
    pub repo_url: String,
    #[serde(default = "default_branch")]
    pub branch: String,
    #[serde(default)]
    pub last_synced_at: Option<String>,
    #[serde(default)]
    pub discovered_skills: Vec<String>,
}

fn default_branch() -> String {
    "main".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct SourcesCatalog {
    sources: BTreeMap<String, SkillRepoSource>,
}

pub fn list_skill_sources(hub: &HubPaths) -> Result<Vec<SkillRepoSource>> {
    let cat: SourcesCatalog = read_json_or_default(&hub.skill_sources_file())?;
    Ok(cat.sources.into_values().collect())
}

pub fn add_skill_source(hub: &HubPaths, name: &str, repo_url: &str, branch: &str) -> Result<SkillRepoSource> {
    if repo_url.trim().is_empty() {
        return Err(AppError::Invalid("Repository URL cannot be empty".into()));
    }
    let id = uuid::Uuid::new_v4().simple().to_string()[..10].to_string();
    let src = SkillRepoSource {
        id: id.clone(),
        name: if name.trim().is_empty() {
            repo_url
                .rsplit('/')
                .next()
                .unwrap_or("skills-repo")
                .trim_end_matches(".git")
                .to_string()
        } else {
            name.trim().to_string()
        },
        repo_url: repo_url.trim().to_string(),
        branch: if branch.trim().is_empty() {
            "main".into()
        } else {
            branch.trim().to_string()
        },
        last_synced_at: None,
        discovered_skills: Vec::new(),
    };
    let mut cat: SourcesCatalog = read_json_or_default(&hub.skill_sources_file())?;
    cat.sources.insert(id, src.clone());
    write_json_atomic(&hub.skill_sources_file(), &cat)?;
    Ok(src)
}

pub fn remove_skill_source(hub: &HubPaths, id: &str) -> Result<bool> {
    let mut cat: SourcesCatalog = read_json_or_default(&hub.skill_sources_file())?;
    let removed = cat.sources.remove(id.trim()).is_some();
    if removed {
        write_json_atomic(&hub.skill_sources_file(), &cat)?;
    }
    Ok(removed)
}

/// Clones or pulls a subscribed Git skill repository and scans all `SKILL.md` directories inside it.
pub fn sync_skill_source(hub: &HubPaths, id: &str) -> Result<SkillRepoSource> {
    let mut cat: SourcesCatalog = read_json_or_default(&hub.skill_sources_file())?;
    let src = cat
        .sources
        .get_mut(id.trim())
        .ok_or_else(|| AppError::NotFound(format!("Skill source not found: {id}")))?;
    let cache_root = hub.sync_work_dir.join("skill_sources");
    fs::create_dir_all(&cache_root).map_err(|e| AppError::io(&cache_root, e))?;
    let repo_dir = cache_root.join(&src.id);

    if repo_dir.join(".git").is_dir() {
        run_git(&repo_dir, &["pull", "--ff-only"])?;
    } else {
        if repo_dir.exists() {
            let _ = fs::remove_dir_all(&repo_dir);
        }
        run_git(
            &cache_root,
            &[
                "clone",
                "--depth",
                "1",
                "--branch",
                &src.branch,
                &src.repo_url,
                &src.id,
            ],
        )?;
    }

    let mut discovered = Vec::new();
    for entry in walkdir::WalkDir::new(&repo_dir).max_depth(5) {
        let Ok(entry) = entry else { continue };
        if entry.file_type().is_file() && entry.file_name() == "SKILL.md" {
            if let Some(parent) = entry.path().parent() {
                if let Ok(rel) = parent.strip_prefix(&repo_dir) {
                    let rel_str = rel.to_string_lossy().replace('\\', "/");
                    if !rel_str.is_empty() && !rel_str.contains(".git") {
                        discovered.push(rel_str);
                    }
                }
            }
        }
    }
    discovered.sort();
    src.discovered_skills = discovered;
    src.last_synced_at = Some(Utc::now().to_rfc3339());
    let result = src.clone();
    write_json_atomic(&hub.skill_sources_file(), &cat)?;
    Ok(result)
}

pub fn install_skill_from_source(hub: &HubPaths, source_id: &str, rel_path: &str) -> Result<String> {
    let repo_dir = hub.sync_work_dir.join("skill_sources").join(source_id.trim());
    let src_dir = repo_dir.join(rel_path.trim());
    let custom_id = src_dir.file_name().and_then(|n| n.to_str());
    adopt_skill(hub, &src_dir, custom_id)
}

fn run_git(cwd: &Path, args: &[&str]) -> Result<String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(cwd).args(args);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let out = cmd.output().map_err(|e| AppError::Command(format!("git failed to start: {e}")))?;
    if !out.status.success() {
        return Err(AppError::Command(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}
