pub mod git;
pub mod s3;
pub mod scheduler;
pub mod webdav;

use crate::config::{load_sync_config, SyncConfig, SyncProvider, SyncScope};
use crate::paths::{atomic_write, read_json_or_default, sha256_bytes, write_json_atomic, HubPaths};
use crate::{AppError, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

pub const SHARED_DIRS: &[&str] = &["registry", "skills", "subagents", "prompts", "memory", "hooks"];
pub const SHARED_FILES: &[&str] = &[
    "state/shared_config.json",
    "state/mcp.json",
    "state/plugins_catalog.json",
    "state/skill_sources.json",
    "state/hooks.json",
    "state/prompts.json",
    "state/memory.json",
];

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SyncState {
    /// Baseline file hashes from the last successful sync (relative POSIX path -> SHA-256).
    pub baseline_hashes: BTreeMap<String, String>,
    pub last_sync_at: Option<String>,
    pub last_result: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub provider: String,
    pub direction: String,
    pub pushed: usize,
    pub pulled: usize,
    pub conflicts: Vec<String>,
    pub deleted_local: usize,
    pub deleted_remote: usize,
    pub message: String,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteFileMeta {
    pub rel_path: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SyncManifest {
    pub updated_at: String,
    pub files: BTreeMap<String, String>,
}

/// Collects all shared files inside `hub` enabled by `scope` as `relative_posix_path -> bytes`.
pub fn collect_shared_bundle(hub: &HubPaths) -> Result<BTreeMap<String, Vec<u8>>> {
    let scope = load_sync_scope(hub);
    let mut bundle = BTreeMap::new();
    for dir_name in SHARED_DIRS {
        let dir = hub.root.join(dir_name);
        if !dir.is_dir() {
            continue;
        }
        for entry in walkdir::WalkDir::new(&dir).follow_links(false) {
            let entry = entry.map_err(|e| AppError::Invalid(e.to_string()))?;
            if !entry.file_type().is_file() {
                continue;
            }
            let rel = entry
                .path()
                .strip_prefix(&hub.root)
                .map_err(|e| AppError::Invalid(e.to_string()))?
                .to_string_lossy()
                .replace('\\', "/");
            if rel.contains("/.git/") || rel.ends_with(".tmp") {
                continue;
            }
            if !is_path_enabled_in_scope(&rel, &scope) {
                continue;
            }
            let bytes = fs::read(entry.path()).map_err(|e| AppError::io(entry.path(), e))?;
            bundle.insert(rel, bytes);
        }
    }
    for rel in SHARED_FILES {
        if !is_path_enabled_in_scope(rel, &scope) {
            continue;
        }
        let path = hub.root.join(rel);
        if path.is_file() {
            let bytes = fs::read(&path).map_err(|e| AppError::io(&path, e))?;
            bundle.insert((*rel).to_string(), bytes);
        }
    }
    Ok(bundle)
}

/// Checks whether a relative path is allowed in sync bundles (strictly excludes local-only files).
pub fn is_shared_path(rel: &str) -> bool {
    let norm = rel.replace('\\', "/");
    if norm == "state/device_local.json"
        || norm == "state/vault.bin"
        || norm == "state/vault_master.bin"
        || norm == "state/sync_config.json"
        || norm == "state/sync_state.json"
        || norm.starts_with("backups/")
        || norm.starts_with("logs/")
        || norm.starts_with("sync_work/")
        || norm.starts_with("updates/")
    {
        return false;
    }
    if SHARED_FILES.contains(&norm.as_str()) {
        return true;
    }
    SHARED_DIRS.iter().any(|d| norm.starts_with(&format!("{d}/")))
}

pub fn load_sync_scope(hub: &HubPaths) -> SyncScope {
    load_sync_config(hub).map(|c| c.scope).unwrap_or_default()
}

pub fn is_path_enabled_in_scope(rel: &str, scope: &SyncScope) -> bool {
    if !is_shared_path(rel) {
        return false;
    }
    let norm = rel.replace('\\', "/");
    if norm.starts_with("skills/") || norm == "state/skill_sources.json" {
        scope.skills
    } else if norm.starts_with("subagents/") {
        scope.subagents
    } else if norm == "state/mcp.json" {
        scope.mcp
    } else if norm.starts_with("hooks/") || norm == "state/hooks.json" {
        scope.hooks
    } else if norm.starts_with("memory/")
        || norm.starts_with("prompts/")
        || norm == "state/memory.json"
        || norm == "state/prompts.json"
    {
        scope.prompts
    } else if norm.starts_with("registry/") || norm == "state/plugins_catalog.json" {
        scope.registry
    } else if norm == "state/shared_config.json" {
        scope.skills || scope.registry
    } else {
        true
    }
}

pub fn filter_hashes_by_scope(
    hashes: &BTreeMap<String, String>,
    scope: &SyncScope,
) -> BTreeMap<String, String> {
    hashes
        .iter()
        .filter(|(k, _)| is_path_enabled_in_scope(k, scope))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

pub fn merge_baseline_preserving_unscoped(
    old_baseline: &BTreeMap<String, String>,
    new_scoped: BTreeMap<String, String>,
    scope: &SyncScope,
) -> BTreeMap<String, String> {
    let mut out = old_baseline
        .iter()
        .filter(|(k, _)| !is_path_enabled_in_scope(k, scope))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect::<BTreeMap<_, _>>();
    for (k, v) in new_scoped {
        out.insert(k, v);
    }
    out
}

/// Saves a conflict copy alongside the local file before overwriting it.
pub fn write_conflict_copy(hub: &HubPaths, rel: &str, local_bytes: &[u8]) -> Result<String> {
    let stamp = Utc::now().format("%Y%m%dT%H%M%SZ");
    let conflict_rel = format!("{rel}.conflict-{stamp}");
    let dst = hub.root.join(&conflict_rel);
    atomic_write(&dst, local_bytes)?;
    Ok(conflict_rel)
}

pub fn load_sync_state(hub: &HubPaths) -> Result<SyncState> {
    read_json_or_default(&hub.sync_state_file())
}

pub fn save_sync_state(hub: &HubPaths, state: &SyncState) -> Result<()> {
    write_json_atomic(&hub.sync_state_file(), state)
}

pub fn append_sync_log(hub: &HubPaths, report: &SyncReport) -> Result<()> {
    hub.ensure_dirs()?;
    let mut logs: Vec<SyncReport> = read_json_or_default(&hub.sync_log_file())?;
    logs.insert(0, report.clone());
    if logs.len() > 100 {
        logs.truncate(100);
    }
    write_json_atomic(&hub.sync_log_file(), &logs)
}

pub fn list_sync_logs(hub: &HubPaths) -> Result<Vec<SyncReport>> {
    read_json_or_default(&hub.sync_log_file())
}

pub fn hash_bundle(bundle: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, String> {
    bundle
        .iter()
        .map(|(k, v)| (k.clone(), sha256_bytes(v)))
        .collect()
}

/// Shared bidirectional 3-way merge planner comparing baseline, local, and remote hashes.
#[derive(Debug, Default)]
pub struct MergePlan {
    pub push: Vec<String>,
    pub pull: Vec<String>,
    pub delete_local: Vec<String>,
    pub delete_remote: Vec<String>,
    pub conflicts: Vec<String>,
}

pub fn plan_bidirectional_merge(
    baseline: &BTreeMap<String, String>,
    local: &BTreeMap<String, String>,
    remote: &BTreeMap<String, String>,
) -> MergePlan {
    let mut all_keys: BTreeSet<&String> = BTreeSet::new();
    all_keys.extend(baseline.keys());
    all_keys.extend(local.keys());
    all_keys.extend(remote.keys());

    let mut plan = MergePlan::default();
    for key in all_keys {
        let b = baseline.get(key).map(String::as_str);
        let l = local.get(key).map(String::as_str);
        let r = remote.get(key).map(String::as_str);
        match (b, l, r) {
            (_, Some(lv), Some(rv)) if lv == rv => {} // identical
            (None, Some(_), None) => plan.push.push(key.clone()),
            (None, None, Some(_)) => plan.pull.push(key.clone()),
            (None, Some(_), Some(_)) => plan.conflicts.push(key.clone()),
            (Some(bv), Some(lv), Some(rv)) => {
                if lv == bv && rv != bv {
                    plan.pull.push(key.clone());
                } else if rv == bv && lv != bv {
                    plan.push.push(key.clone());
                } else {
                    plan.conflicts.push(key.clone());
                }
            }
            (Some(bv), None, Some(rv)) => {
                if rv == bv {
                    plan.delete_remote.push(key.clone());
                } else {
                    plan.pull.push(key.clone());
                }
            }
            (Some(bv), Some(lv), None) => {
                if lv == bv {
                    plan.delete_local.push(key.clone());
                } else {
                    plan.push.push(key.clone());
                }
            }
            (Some(_), None, None) | (None, None, None) => {}
        }
    }
    plan
}

pub fn write_shared_file(hub: &HubPaths, rel: &str, bytes: &[u8]) -> Result<()> {
    if !is_shared_path(rel) {
        return Err(AppError::Sync(format!("Refusing to overwrite non-shared path: {rel}")));
    }
    let dst = hub.root.join(rel);
    atomic_write(&dst, bytes)
}

pub fn remove_shared_file(hub: &HubPaths, rel: &str) -> Result<()> {
    if !is_shared_path(rel) {
        return Err(AppError::Sync(format!("Refusing to delete non-shared path: {rel}")));
    }
    let dst = hub.root.join(rel);
    if dst.is_file() {
        fs::remove_file(&dst).map_err(|e| AppError::io(&dst, e))?;
    }
    Ok(())
}

/// Dispatches a bidirectional sync against the configured backend (Git / WebDAV / S3).
pub async fn run_sync(hub: &HubPaths, cfg_override: Option<&SyncConfig>) -> Result<SyncReport> {
    let loaded = load_sync_config(hub)?;
    let cfg = cfg_override.unwrap_or(&loaded);
    let report = match cfg.provider {
        SyncProvider::Git => git::sync_bidirectional(hub, &cfg.git)?,
        SyncProvider::Webdav => webdav::sync_bidirectional(hub, &cfg.webdav).await?,
        SyncProvider::S3 => s3::sync_bidirectional(hub, &cfg.s3).await?,
    };
    append_sync_log(hub, &report)?;
    Ok(report)
}

pub async fn run_pull_only(hub: &HubPaths) -> Result<SyncReport> {
    let cfg = load_sync_config(hub)?;
    let report = match cfg.provider {
        SyncProvider::Git => git::pull_only(hub, &cfg.git)?,
        SyncProvider::Webdav => webdav::sync_bidirectional(hub, &cfg.webdav).await?,
        SyncProvider::S3 => s3::sync_bidirectional(hub, &cfg.s3).await?,
    };
    append_sync_log(hub, &report)?;
    Ok(report)
}

pub async fn run_push_only(hub: &HubPaths) -> Result<SyncReport> {
    let cfg = load_sync_config(hub)?;
    let report = match cfg.provider {
        SyncProvider::Git => git::push_only(hub, &cfg.git)?,
        SyncProvider::Webdav => webdav::sync_bidirectional(hub, &cfg.webdav).await?,
        SyncProvider::S3 => s3::sync_bidirectional(hub, &cfg.s3).await?,
    };
    append_sync_log(hub, &report)?;
    Ok(report)
}

pub async fn test_connection(hub: &HubPaths, cfg: &SyncConfig) -> Result<String> {
    match cfg.provider {
        SyncProvider::Git => git::test_connection(&cfg.git),
        SyncProvider::Webdav => webdav::test_connection(hub, &cfg.webdav).await,
        SyncProvider::S3 => s3::test_connection(hub, &cfg.s3).await,
    }
}

pub fn ensure_git_parent(path: &Path) -> Result<()> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).map_err(|e| AppError::io(p, e))?;
    }
    Ok(())
}

/// One-click local distribution of ALL shared assets (Skills + MCP + Hooks + Active Global Prompt).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DistributeAllReport {
    pub skills_pushed: usize,
    pub mcps_applied: usize,
    pub hooks_applied: usize,
    pub prompts_applied: usize,
    pub errors: Vec<String>,
}

pub fn distribute_all_assets(hub: &HubPaths) -> Result<DistributeAllReport> {
    let mut errors = Vec::new();
    let skills_pushed = match crate::drivers::skills::auto_distribute_skills(hub) {
        Ok(s) => {
            errors.extend(s.errors);
            s.pushed
        }
        Err(e) => {
            errors.push(format!("skills: {e}"));
            0
        }
    };
    let mcps_applied = match crate::drivers::mcp::distribute_all_mcps(hub) {
        Ok(r) => {
            errors.extend(r.errors);
            r.applied
        }
        Err(e) => {
            errors.push(format!("mcp: {e}"));
            0
        }
    };
    let hooks_applied = match crate::drivers::hooks::distribute_all_hooks(hub) {
        Ok(r) => {
            errors.extend(r.errors);
            r.applied
        }
        Err(e) => {
            errors.push(format!("hooks: {e}"));
            0
        }
    };
    let prompts_applied = match crate::drivers::memory::load_memory(hub) {
        Ok(store) => {
            if let Some(pid) = store.active_profile_id {
                match crate::drivers::memory::switch_and_sync_all_agents(
                    hub,
                    &pid,
                    crate::drivers::memory::MemoryPushMode::Merge,
                ) {
                    Ok(r) => {
                        errors.extend(r.errors);
                        r.applied
                    }
                    Err(e) => {
                        errors.push(format!("prompts: {e}"));
                        0
                    }
                }
            } else {
                0
            }
        }
        Err(_) => 0,
    };
    Ok(DistributeAllReport {
        skills_pushed,
        mcps_applied,
        hooks_applied,
        prompts_applied,
        errors,
    })
}
