use crate::config::{
    load_device_local, load_shared_config, save_device_local, save_shared_config, InstallMode,
    LocalAgentOverride,
};
use crate::discovery::active_manifests;
use crate::paths::{copy_dir_recursive, expand_path, sha256_dir, HubPaths};
use crate::registry::AgentManifest;
use crate::{AppError, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub category: String,
    pub hub_path: String,
    pub content_hash: String,
    /// Per-agent deployment status: agent_id -> "synced" | "outdated" | "missing" | "linked"
    pub agent_status: BTreeMap<String, String>,
    /// Whether this device selected this skill for each agent.
    pub assigned_agents: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredExternalSkill {
    pub id: String,
    pub name: String,
    pub description: String,
    pub agent_id: String,
    pub path: String,
    pub content_hash: String,
    pub in_hub: bool,
    pub hub_matches: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DistributeSummary {
    pub pushed: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
}

/// Parses minimal YAML frontmatter (`name:` / `description:`) from a `SKILL.md` file.
pub fn parse_skill_frontmatter(skill_md: &Path) -> (String, String) {
    let fallback_name = skill_md
        .parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        .unwrap_or("skill")
        .to_string();
    let Ok(text) = fs::read_to_string(skill_md) else {
        return (fallback_name, String::new());
    };
    let trimmed = text.trim_start_matches('\u{feff}');
    if !trimmed.starts_with("---") {
        return (fallback_name, String::new());
    }
    let after = &trimmed[3..];
    let Some(end) = after.find("\n---") else {
        return (fallback_name, String::new());
    };
    let fm = &after[..end];
    let mut name = fallback_name;
    let mut desc = String::new();
    for line in fm.lines() {
        let l = line.trim();
        if let Some(v) = l.strip_prefix("name:") {
            let v = v.trim().trim_matches(['"', '\'']);
            if !v.is_empty() {
                name = v.to_string();
            }
        } else if let Some(v) = l.strip_prefix("description:") {
            let v = v.trim().trim_matches(['"', '\'']);
            if !v.is_empty() {
                desc = v.to_string();
            }
        }
    }
    (name, desc)
}

fn effective_push_dir(manifest: &AgentManifest, ov: &LocalAgentOverride) -> Option<PathBuf> {
    if let Some(custom) = &ov.skills_push_dir {
        if !custom.trim().is_empty() {
            return Some(expand_path(custom));
        }
    }
    manifest
        .capabilities
        .skills
        .as_ref()
        .map(|s| expand_path(&s.push_dir))
}

fn effective_scan_dirs(manifest: &AgentManifest, ov: &LocalAgentOverride) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(push) = effective_push_dir(manifest, ov) {
        dirs.push(push);
    }
    if let Some(skills) = &manifest.capabilities.skills {
        for d in &skills.scan_dirs {
            let p = expand_path(d);
            if !dirs.contains(&p) {
                dirs.push(p);
            }
        }
    }
    dirs
}

/// Lists all skills in `~/.agent-hub/skills/` and computes status against active local agents.
pub fn list_hub_skills(hub: &HubPaths) -> Result<Vec<SkillInfo>> {
    hub.ensure_dirs()?;
    let active = active_manifests(hub)?;
    let local = load_device_local(hub)?;
    let shared = load_shared_config(hub)?;
    let mut items = Vec::new();

    for entry in fs::read_dir(&hub.skills_dir).map_err(|e| AppError::io(&hub.skills_dir, e))? {
        let entry = entry.map_err(|e| AppError::io(&hub.skills_dir, e))?;
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let skill_md = dir.join("SKILL.md");
        if !skill_md.is_file() {
            continue;
        }
        let id = entry.file_name().to_string_lossy().to_string();
        let (name, description) = parse_skill_frontmatter(&skill_md);
        let content_hash = sha256_dir(&dir)?;

        let mut agent_status = BTreeMap::new();
        for (manifest, ov) in &active {
            let Some(push_dir) = effective_push_dir(manifest, ov) else {
                continue;
            };
            let target = push_dir.join(&id);
            let status = if is_link(&target) {
                "linked".to_string()
            } else if target.is_dir() && target.join("SKILL.md").is_file() {
                match sha256_dir(&target) {
                    Ok(h) if h == content_hash => "synced".to_string(),
                    Ok(_) => "outdated".to_string(),
                    Err(_) => "outdated".to_string(),
                }
            } else {
                "missing".to_string()
            };
            agent_status.insert(manifest.id.clone(), status);
        }

        let assigned_agents = local
            .skill_deployments
            .get(&id)
            .cloned()
            .unwrap_or_default();

        let category = shared
            .skill_category_map
            .get(&id)
            .cloned()
            .unwrap_or_default();

        items.push(SkillInfo {
            id,
            name,
            description,
            category,
            hub_path: dir.display().to_string(),
            content_hash,
            agent_status,
            assigned_agents,
        });
    }
    items.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(items)
}

/// Scans all active detected agents for existing skills (universal adoption without vendor-specific importers).
pub fn scan_external_skills(hub: &HubPaths) -> Result<Vec<DiscoveredExternalSkill>> {
    let active = active_manifests(hub)?;
    let mut found = Vec::new();
    let mut seen_keys = BTreeSet::new();

    for (manifest, ov) in active {
        for dir in effective_scan_dirs(&manifest, &ov) {
            if !dir.is_dir() {
                continue;
            }
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let skill_md = path.join("SKILL.md");
                if !path.is_dir() || !skill_md.is_file() {
                    continue;
                }
                let id = entry.file_name().to_string_lossy().to_string();
                let key = format!("{}::{}", manifest.id, id);
                if !seen_keys.insert(key) {
                    continue;
                }
                let (name, description) = parse_skill_frontmatter(&skill_md);
                let content_hash = sha256_dir(&path).unwrap_or_default();
                let hub_dir = hub.skills_dir.join(&id);
                let in_hub = hub_dir.is_dir() && hub_dir.join("SKILL.md").is_file();
                let hub_matches = in_hub
                    && sha256_dir(&hub_dir)
                        .map(|h| h == content_hash)
                        .unwrap_or(false);
                found.push(DiscoveredExternalSkill {
                    id,
                    name,
                    description,
                    agent_id: manifest.id.clone(),
                    path: path.display().to_string(),
                    content_hash,
                    in_hub,
                    hub_matches,
                });
            }
        }
    }
    found.sort_by(|a, b| a.id.cmp(&b.id).then(a.agent_id.cmp(&b.agent_id)));
    Ok(found)
}

/// Adopts a skill folder from any local directory into `~/.agent-hub/skills/<id>`.
pub fn adopt_skill(hub: &HubPaths, source_path: &Path, custom_id: Option<&str>) -> Result<String> {
    if !source_path.is_dir() || !source_path.join("SKILL.md").is_file() {
        return Err(AppError::Invalid(format!(
            "Not a valid skill folder (missing SKILL.md): {}",
            source_path.display()
        )));
    }
    let id = custom_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| source_path.file_name().map(|n| n.to_string_lossy().to_string()))
        .ok_or_else(|| AppError::Invalid("Cannot determine skill id".into()))?;
    hub.ensure_dirs()?;
    let dest = hub.skills_dir.join(&id);
    if dest.exists() {
        remove_dir_or_link(&dest)?;
    }
    copy_dir_recursive(source_path, &dest)?;
    Ok(id)
}

pub fn remove_hub_skill(hub: &HubPaths, skill_id: &str) -> Result<()> {
    let id = skill_id.trim();
    let dir = hub.skills_dir.join(id);
    if dir.exists() {
        remove_dir_or_link(&dir)?;
    }
    let mut local = load_device_local(hub)?;
    local.skill_deployments.remove(id);
    save_device_local(hub, &local)?;
    let mut shared = load_shared_config(hub)?;
    if shared.skill_category_map.remove(id).is_some() {
        save_shared_config(hub, &shared)?;
    }
    Ok(())
}

fn collect_categories(shared: &crate::config::SharedConfig) -> Vec<String> {
    let mut out = Vec::new();
    for c in &shared.skill_categories {
        let t = c.trim();
        if !t.is_empty() && !out.iter().any(|x| x == t) {
            out.push(t.to_string());
        }
    }
    for c in shared.skill_category_map.values() {
        let t = c.trim();
        if !t.is_empty() && !out.iter().any(|x| x == t) {
            out.push(t.to_string());
        }
    }
    out
}

pub fn list_skill_categories(hub: &HubPaths) -> Result<Vec<String>> {
    let shared = load_shared_config(hub)?;
    Ok(collect_categories(&shared))
}

pub fn add_skill_category(hub: &HubPaths, name: &str) -> Result<Vec<String>> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(AppError::Invalid("Category name cannot be empty".into()));
    }
    let mut shared = load_shared_config(hub)?;
    if !shared.skill_categories.iter().any(|c| c.trim() == trimmed) {
        shared.skill_categories.push(trimmed.to_string());
        save_shared_config(hub, &shared)?;
    }
    Ok(collect_categories(&shared))
}

pub fn rename_skill_category(hub: &HubPaths, old_name: &str, new_name: &str) -> Result<Vec<String>> {
    let old_t = old_name.trim();
    let new_t = new_name.trim();
    if old_t.is_empty() || new_t.is_empty() {
        return Err(AppError::Invalid("Category name cannot be empty".into()));
    }
    let mut shared = load_shared_config(hub)?;
    let mut next_cats = Vec::new();
    let mut replaced = false;
    for c in &shared.skill_categories {
        let t = c.trim();
        let target = if t == old_t {
            replaced = true;
            new_t
        } else {
            t
        };
        if !target.is_empty() && !next_cats.iter().any(|x: &String| x == target) {
            next_cats.push(target.to_string());
        }
    }
    if !replaced && !next_cats.iter().any(|x| x == new_t) {
        next_cats.push(new_t.to_string());
    }
    shared.skill_categories = next_cats;
    for val in shared.skill_category_map.values_mut() {
        if val.trim() == old_t {
            *val = new_t.to_string();
        }
    }
    save_shared_config(hub, &shared)?;
    Ok(collect_categories(&shared))
}

pub fn delete_skill_category(hub: &HubPaths, name: &str) -> Result<Vec<String>> {
    let target = name.trim();
    let mut shared = load_shared_config(hub)?;
    shared.skill_categories.retain(|c| c.trim() != target);
    shared.skill_category_map.retain(|_, v| v.trim() != target);
    save_shared_config(hub, &shared)?;
    Ok(collect_categories(&shared))
}

pub fn set_skill_category(hub: &HubPaths, skill_id: &str, category: &str) -> Result<()> {
    let id = skill_id.trim();
    let cat = category.trim();
    let mut shared = load_shared_config(hub)?;
    if cat.is_empty() {
        shared.skill_category_map.remove(id);
    } else {
        shared.skill_category_map.insert(id.to_string(), cat.to_string());
        if !shared.skill_categories.iter().any(|c| c.trim() == cat) {
            shared.skill_categories.push(cat.to_string());
        }
    }
    save_shared_config(hub, &shared)?;
    Ok(())
}

/// Deploys a hub skill to a target agent using Copy, Junction (Windows), or Symlink.
pub fn push_skill_to_agent(
    hub: &HubPaths,
    skill_id: &str,
    agent_id: &str,
    mode_override: Option<InstallMode>,
) -> Result<String> {
    let src = hub.skills_dir.join(skill_id.trim());
    if !src.is_dir() || !src.join("SKILL.md").is_file() {
        return Err(AppError::NotFound(format!("Hub skill not found: {skill_id}")));
    }
    let manifest = crate::registry::get_manifest(hub, agent_id)?;
    let mut local = load_device_local(hub)?;
    let ov = local.agents.get(agent_id).cloned().unwrap_or_default();
    let push_dir = effective_push_dir(&manifest, &ov)
        .ok_or_else(|| AppError::Unsupported(format!("Agent '{agent_id}' has no skills pushDir")))?;
    fs::create_dir_all(&push_dir).map_err(|e| AppError::io(&push_dir, e))?;
    let target = push_dir.join(skill_id.trim());
    if target.exists() || is_link(&target) {
        remove_dir_or_link(&target)?;
    }
    let mode = mode_override.unwrap_or(local.install_mode);
    match mode {
        InstallMode::Copy => {
            copy_dir_recursive(&src, &target)?;
        }
        InstallMode::Junction => {
            create_dir_junction(&src, &target)?;
        }
        InstallMode::Symlink => {
            create_dir_symlink(&src, &target)?;
        }
    }

    // Track per-device assignment (local-only, never synced)
    let assigned = local
        .skill_deployments
        .entry(skill_id.trim().to_string())
        .or_default();
    if !assigned.contains(&agent_id.to_string()) {
        assigned.push(agent_id.to_string());
    }
    save_device_local(hub, &local)?;
    Ok(target.display().to_string())
}

pub fn uninstall_skill_from_agent(
    hub: &HubPaths,
    skill_id: &str,
    agent_id: &str,
) -> Result<()> {
    let manifest = crate::registry::get_manifest(hub, agent_id)?;
    let mut local = load_device_local(hub)?;
    let ov = local.agents.get(agent_id).cloned().unwrap_or_default();
    if let Some(push_dir) = effective_push_dir(&manifest, &ov) {
        let target = push_dir.join(skill_id.trim());
        if target.exists() || is_link(&target) {
            remove_dir_or_link(&target)?;
        }
    }
    if let Some(list) = local.skill_deployments.get_mut(skill_id.trim()) {
        list.retain(|id| id != agent_id);
    }
    save_device_local(hub, &local)?;
    Ok(())
}

/// 本机技能自动分发: deploys all hub skills assigned on this device (or all hub skills to agents with
/// `auto_distribute_skills = true` if no explicit assignment list exists for that skill).
pub fn auto_distribute_skills(hub: &HubPaths) -> Result<DistributeSummary> {
    let local = load_device_local(hub)?;
    let active = active_manifests(hub)?;
    let mut pushed = 0usize;
    let mut skipped = 0usize;
    let mut errors = Vec::new();

    if !hub.skills_dir.is_dir() {
        return Ok(DistributeSummary {
            pushed,
            skipped,
            errors,
        });
    }

    let skill_ids: Vec<String> = fs::read_dir(&hub.skills_dir)
        .map_err(|e| AppError::io(&hub.skills_dir, e))?
        .flatten()
        .filter(|e| e.path().is_dir() && e.path().join("SKILL.md").is_file())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();

    for skill_id in skill_ids {
        let hub_dir = hub.skills_dir.join(&skill_id);
        let hub_hash = match sha256_dir(&hub_dir) {
            Ok(h) => h,
            Err(e) => {
                errors.push(format!("{skill_id}: {e}"));
                continue;
            }
        };
        let explicit = local.skill_deployments.get(&skill_id);
        for (manifest, ov) in &active {
            let should_deploy = match explicit {
                Some(list) if !list.is_empty() => list.contains(&manifest.id),
                _ => ov.auto_distribute_skills,
            };
            if !should_deploy {
                skipped += 1;
                continue;
            }
            let Some(push_dir) = effective_push_dir(manifest, ov) else {
                skipped += 1;
                continue;
            };
            let target = push_dir.join(&skill_id);
            if is_link(&target) {
                skipped += 1;
                continue;
            }
            if target.is_dir() && target.join("SKILL.md").is_file() {
                if sha256_dir(&target).ok().as_deref() == Some(hub_hash.as_str()) {
                    skipped += 1;
                    continue;
                }
            }
            match push_skill_to_agent(hub, &skill_id, &manifest.id, None) {
                Ok(_) => pushed += 1,
                Err(e) => errors.push(format!("{skill_id} -> {}: {e}", manifest.id)),
            }
        }
    }
    Ok(DistributeSummary {
        pushed,
        skipped,
        errors,
    })
}

pub fn is_link(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        return (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0;
    }
    #[cfg(not(target_os = "windows"))]
    false
}

pub fn remove_dir_or_link(path: &Path) -> Result<()> {
    if is_link(path) {
        // On Windows, junctions and directory symlinks are removed with remove_dir (never remove_dir_all).
        fs::remove_dir(path)
            .or_else(|_| fs::remove_file(path))
            .map_err(|e| AppError::io(path, e))?;
        return Ok(());
    }
    if path.is_dir() {
        fs::remove_dir_all(path).map_err(|e| AppError::io(path, e))?;
    } else if path.exists() {
        fs::remove_file(path).map_err(|e| AppError::io(path, e))?;
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn create_dir_junction(src: &Path, dst: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let out = std::process::Command::new("cmd.exe")
        .args([
            "/C",
            "mklink",
            "/J",
            &dst.display().to_string(),
            &src.display().to_string(),
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| AppError::Command(e.to_string()))?;
    if !out.status.success() {
        return Err(AppError::Command(format!(
            "mklink /J failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn create_dir_junction(src: &Path, dst: &Path) -> Result<()> {
    create_dir_symlink(src, dst)
}

fn create_dir_symlink(src: &Path, dst: &Path) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        std::os::windows::fs::symlink_dir(src, dst).map_err(|e| AppError::io(dst, e))
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::os::unix::fs::symlink(src, dst).map_err(|e| AppError::io(dst, e))
    }
}
