use crate::config::load_device_local;
use crate::discovery::active_manifests;
use crate::drivers::hooks::BatchResult;
use crate::drivers::{backup_and_write, build_diff, read_text_or_empty, DiffPreview};
use crate::paths::{atomic_write, expand_path, read_json_or_default, write_json_atomic, HubPaths};
use crate::registry::get_manifest;
use crate::{AppError, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

const START_MARKER: &str = "<!-- agent-hub:start -->";
const END_MARKER: &str = "<!-- agent-hub:end -->";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MemoryPushMode {
    #[default]
    Merge,
    Takeover,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryModule {
    pub id: String,
    pub title: String,
    pub enabled: bool,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalPromptProfile {
    pub id: String,
    pub name: String,
    pub content: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MemoryStore {
    #[serde(default)]
    pub main_content: String,
    #[serde(default)]
    pub modules: Vec<MemoryModule>,
    #[serde(default)]
    pub profiles: Vec<GlobalPromptProfile>,
    #[serde(default)]
    pub active_profile_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentPromptStatus {
    pub agent_id: String,
    pub display_name: String,
    pub target_path: String,
    pub exists: bool,
    /// "synced" | "outdated" | "missing"
    pub status: String,
    pub matched_profile_id: Option<String>,
    pub preview: String,
}

pub fn load_memory(hub: &HubPaths) -> Result<MemoryStore> {
    let mut store: MemoryStore = read_json_or_default(&hub.memory_meta_file())?;
    // Backward-compatibility: promote legacy main_content into a default profile when profiles list is empty.
    if store.profiles.is_empty() && !store.main_content.trim().is_empty() {
        store.profiles.push(GlobalPromptProfile {
            id: "default".into(),
            name: "默认全局提示词".into(),
            content: store.main_content.clone(),
            updated_at: Utc::now().to_rfc3339(),
        });
        store.active_profile_id = Some("default".into());
    }
    Ok(store)
}

pub fn save_memory(hub: &HubPaths, store: &MemoryStore) -> Result<()> {
    hub.ensure_dirs()?;
    let mut next = store.clone();
    if let Some(active_id) = &next.active_profile_id {
        if let Some(p) = next.profiles.iter().find(|p| &p.id == active_id) {
            next.main_content = p.content.clone();
        }
    } else if let Some(first) = next.profiles.first() {
        next.active_profile_id = Some(first.id.clone());
        next.main_content = first.content.clone();
    }
    write_json_atomic(&hub.memory_meta_file(), &next)?;
    let composed = compose_memory(&next);
    atomic_write(&hub.memory_dir.join("AGENTS.md"), composed.as_bytes())?;
    for m in &next.modules {
        let path = hub.memory_dir.join("rules").join(format!("{}.md", m.id));
        if m.enabled {
            atomic_write(&path, m.content.as_bytes())?;
        }
    }
    Ok(())
}

pub fn compose_memory(store: &MemoryStore) -> String {
    let active_text = store
        .active_profile_id
        .as_deref()
        .and_then(|id| store.profiles.iter().find(|p| p.id == id))
        .map(|p| p.content.as_str())
        .unwrap_or(store.main_content.as_str());
    let mut parts = Vec::new();
    if !active_text.trim().is_empty() {
        parts.push(active_text.trim().to_string());
    }
    for m in &store.modules {
        if m.enabled && !m.content.trim().is_empty() {
            parts.push(format!("## {}\n\n{}", m.title.trim(), m.content.trim()));
        }
    }
    parts.join("\n\n")
}

pub fn merge_memory_content(existing: &str, block: &str) -> String {
    let wrapped = format!("{START_MARKER}\n{}\n{END_MARKER}", block.trim());
    if let (Some(start), Some(end)) = (existing.find(START_MARKER), existing.find(END_MARKER)) {
        if end >= start {
            let after_end = end + END_MARKER.len();
            let mut out = String::new();
            out.push_str(&existing[..start]);
            out.push_str(&wrapped);
            out.push_str(&existing[after_end..]);
            return out;
        }
    }
    if existing.trim().is_empty() {
        format!("{wrapped}\n")
    } else {
        format!("{}\n\n{wrapped}\n", existing.trim_end())
    }
}

fn extract_managed_or_full(text: &str) -> &str {
    if let (Some(start), Some(end)) = (text.find(START_MARKER), text.find(END_MARKER)) {
        if end >= start {
            return text[start + START_MARKER.len()..end].trim();
        }
    }
    text.trim()
}

fn resolve_agent_memory_file(hub: &HubPaths, agent_id: &str) -> Result<(PathBuf, Option<PathBuf>)> {
    let manifest = get_manifest(hub, agent_id)?;
    let mem = manifest
        .capabilities
        .memory
        .ok_or_else(|| AppError::Unsupported(format!("Agent '{agent_id}' has no memory target")))?;
    let local = load_device_local(hub)?;
    let ov = local.agents.get(agent_id);
    let main_str = ov
        .and_then(|o| o.memory_main_file.as_deref())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&mem.main_file);
    let rules_str = ov
        .and_then(|o| o.rules_dir.as_deref())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&mem.rules_dir);
    let rules = if rules_str.trim().is_empty() {
        None
    } else {
        Some(expand_path(rules_str))
    };
    Ok((expand_path(main_str), rules))
}

/// Checks live global prompt status across all active memory-capable agents.
pub fn list_global_prompt_statuses(hub: &HubPaths) -> Result<Vec<AgentPromptStatus>> {
    let store = load_memory(hub)?;
    let active_composed = compose_memory(&store);
    let active = active_manifests(hub)?;
    let mut out = Vec::new();
    for (m, _) in active {
        if m.capabilities.memory.is_none() {
            continue;
        }
        let Ok((target, _)) = resolve_agent_memory_file(hub, &m.id) else {
            continue;
        };
        let exists = target.is_file();
        let text = if exists {
            read_text_or_empty(&target).unwrap_or_default()
        } else {
            String::new()
        };
        let current_slice = extract_managed_or_full(&text);
        let matched_profile_id = store
            .profiles
            .iter()
            .find(|p| !p.content.trim().is_empty() && current_slice.contains(p.content.trim()))
            .map(|p| p.id.clone());
        let status = if !exists || text.trim().is_empty() {
            "missing".to_string()
        } else if !active_composed.trim().is_empty() && current_slice == active_composed.trim() {
            "synced".to_string()
        } else {
            "outdated".to_string()
        };
        let preview: String = text.trim().chars().take(120).collect();
        out.push(AgentPromptStatus {
            agent_id: m.id,
            display_name: m.display_name,
            target_path: target.display().to_string(),
            exists,
            status,
            matched_profile_id,
            preview,
        });
    }
    Ok(out)
}

/// Imports an agent's existing global prompt file into the shared profiles list.
pub fn adopt_agent_global_prompt(
    hub: &HubPaths,
    agent_id: &str,
    profile_name: Option<&str>,
) -> Result<GlobalPromptProfile> {
    let (target, _) = resolve_agent_memory_file(hub, agent_id)?;
    let text = read_text_or_empty(&target)?;
    let body = extract_managed_or_full(&text).to_string();
    if body.trim().is_empty() {
        return Err(AppError::Invalid(format!("{agent_id} 的全局提示词文件为空")));
    }
    let mut store = load_memory(hub)?;
    let id = uuid::Uuid::new_v4().simple().to_string()[..10].to_string();
    let name = profile_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| format!("采集自 {agent_id}"));
    let profile = GlobalPromptProfile {
        id: id.clone(),
        name,
        content: body,
        updated_at: Utc::now().to_rfc3339(),
    };
    store.profiles.push(profile.clone());
    if store.active_profile_id.is_none() {
        store.active_profile_id = Some(id);
    }
    save_memory(hub, &store)?;
    Ok(profile)
}

/// Switches the active global prompt profile and immediately syncs ALL active memory-capable agents.
pub fn switch_and_sync_all_agents(
    hub: &HubPaths,
    profile_id: &str,
    mode: MemoryPushMode,
) -> Result<BatchResult> {
    let mut store = load_memory(hub)?;
    let Some(p) = store.profiles.iter().find(|p| p.id == profile_id).cloned() else {
        return Err(AppError::NotFound(format!("未找到全局提示词方案: {profile_id}")));
    };
    store.active_profile_id = Some(p.id);
    store.main_content = p.content;
    save_memory(hub, &store)?;

    let active = active_manifests(hub)?;
    let mut applied = 0usize;
    let mut skipped = 0usize;
    let mut errors = Vec::new();
    for (m, _) in active {
        if m.capabilities.memory.is_none() {
            continue;
        }
        match apply_memory_push(hub, &m.id, mode, true) {
            Ok((diff, _, _)) => {
                if diff.has_changes {
                    applied += 1;
                } else {
                    skipped += 1;
                }
            }
            Err(e) => errors.push(format!("{}: {e}", m.id)),
        }
    }
    Ok(BatchResult { applied, skipped, errors })
}

/// Appends a paragraph to the active global prompt profile and syncs it to ALL active memory-capable agents.
pub fn append_snippet_to_all_agents(hub: &HubPaths, snippet: &str) -> Result<BatchResult> {
    let addition = snippet.trim();
    if addition.is_empty() {
        return Err(AppError::Invalid("追加内容不能为空".into()));
    }
    let mut store = load_memory(hub)?;
    if let Some(active_id) = store.active_profile_id.clone() {
        if let Some(p) = store.profiles.iter_mut().find(|p| p.id == active_id) {
            if p.content.trim().is_empty() {
                p.content = addition.to_string();
            } else {
                p.content = format!("{}\n\n{addition}", p.content.trim_end());
            }
            p.updated_at = Utc::now().to_rfc3339();
            store.main_content = p.content.clone();
        }
    } else {
        let id = "default".to_string();
        store.profiles.push(GlobalPromptProfile {
            id: id.clone(),
            name: "默认全局提示词".into(),
            content: addition.to_string(),
            updated_at: Utc::now().to_rfc3339(),
        });
        store.active_profile_id = Some(id);
        store.main_content = addition.to_string();
    }
    save_memory(hub, &store)?;

    let active = active_manifests(hub)?;
    let mut applied = 0usize;
    let mut skipped = 0usize;
    let mut errors = Vec::new();
    for (m, _) in active {
        if m.capabilities.memory.is_none() {
            continue;
        }
        match apply_memory_push(hub, &m.id, MemoryPushMode::Merge, false) {
            Ok((diff, _, _)) => {
                if diff.has_changes {
                    applied += 1;
                } else {
                    skipped += 1;
                }
            }
            Err(e) => errors.push(format!("{}: {e}", m.id)),
        }
    }
    Ok(BatchResult { applied, skipped, errors })
}

pub fn preview_memory_push(
    hub: &HubPaths,
    agent_id: &str,
    mode: MemoryPushMode,
) -> Result<DiffPreview> {
    let (target, _) = resolve_agent_memory_file(hub, agent_id)?;
    let before = read_text_or_empty(&target)?;
    let composed = compose_memory(&load_memory(hub)?);
    let after = match mode {
        MemoryPushMode::Merge => merge_memory_content(&before, &composed),
        MemoryPushMode::Takeover => format!("{composed}\n"),
    };
    Ok(build_diff(agent_id, &target, &before, &after))
}

pub fn apply_memory_push(
    hub: &HubPaths,
    agent_id: &str,
    mode: MemoryPushMode,
    push_rules: bool,
) -> Result<(DiffPreview, Option<String>, usize)> {
    let diff = preview_memory_push(hub, agent_id, mode)?;
    let backup_id = if diff.has_changes {
        let target = PathBuf::from(&diff.target_path);
        Some(backup_and_write(
            hub,
            &target,
            &diff.after,
            &format!("Memory push ({mode:?}) to '{agent_id}'"),
        )?)
    } else {
        None
    };

    let mut rules_written = 0usize;
    if push_rules {
        if let Ok((_, Some(rules_dir))) = resolve_agent_memory_file(hub, agent_id) {
            fs::create_dir_all(&rules_dir).map_err(|e| AppError::io(&rules_dir, e))?;
            for m in load_memory(hub)?.modules {
                if m.enabled && !m.content.trim().is_empty() {
                    let out = rules_dir.join(format!("{}.md", m.id));
                    atomic_write(&out, m.content.as_bytes())?;
                    rules_written += 1;
                }
            }
        }
    }
    Ok((diff, backup_id, rules_written))
}
