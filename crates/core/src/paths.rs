use crate::{AppError, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Central layout for Agent Hub data directory (`~/.agent-hub/` or `$AGENT_HUB_HOME`).
#[derive(Debug, Clone)]
pub struct HubPaths {
    pub root: PathBuf,
    /// Shared across devices (syncable)
    pub registry_dir: PathBuf,
    pub skills_dir: PathBuf,
    pub subagents_dir: PathBuf,
    pub prompts_dir: PathBuf,
    pub memory_dir: PathBuf,
    pub hooks_dir: PathBuf,
    pub state_dir: PathBuf,
    /// Local-only (never synced)
    pub backups_dir: PathBuf,
    pub snapshots_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub sync_work_dir: PathBuf,
    pub updates_dir: PathBuf,
}

impl HubPaths {
    pub fn resolve() -> Result<Self> {
        let root = if let Ok(custom) = std::env::var("AGENT_HUB_HOME") {
            if !custom.trim().is_empty() {
                PathBuf::from(custom.trim())
            } else {
                default_home_dir()?.join(".agent-hub")
            }
        } else {
            default_home_dir()?.join(".agent-hub")
        };
        Ok(Self::from_root(root))
    }

    pub fn from_root(root: PathBuf) -> Self {
        let backups_dir = root.join("backups");
        Self {
            registry_dir: root.join("registry"),
            skills_dir: root.join("skills"),
            subagents_dir: root.join("subagents"),
            prompts_dir: root.join("prompts"),
            memory_dir: root.join("memory"),
            hooks_dir: root.join("hooks"),
            state_dir: root.join("state"),
            snapshots_dir: backups_dir.join("snapshots"),
            backups_dir,
            logs_dir: root.join("logs"),
            sync_work_dir: root.join("sync_work"),
            updates_dir: root.join("updates"),
            root,
        }
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        for dir in [
            &self.root,
            &self.registry_dir,
            &self.skills_dir,
            &self.subagents_dir,
            &self.prompts_dir,
            &self.memory_dir,
            &self.memory_dir.join("rules"),
            &self.hooks_dir,
            &self.state_dir,
            &self.backups_dir,
            &self.snapshots_dir,
            &self.logs_dir,
            &self.sync_work_dir,
            &self.updates_dir,
        ] {
            fs::create_dir_all(dir).map_err(|e| AppError::io(dir, e))?;
        }
        Ok(())
    }

    // Shared state files (safe to sync, zero raw secrets)
    pub fn shared_config_file(&self) -> PathBuf {
        self.state_dir.join("shared_config.json")
    }
    pub fn mcp_file(&self) -> PathBuf {
        self.state_dir.join("mcp.json")
    }
    pub fn plugins_catalog_file(&self) -> PathBuf {
        self.state_dir.join("plugins_catalog.json")
    }
    pub fn skill_sources_file(&self) -> PathBuf {
        self.state_dir.join("skill_sources.json")
    }
    pub fn hooks_file(&self) -> PathBuf {
        self.state_dir.join("hooks.json")
    }
    pub fn prompts_file(&self) -> PathBuf {
        self.state_dir.join("prompts.json")
    }
    pub fn memory_meta_file(&self) -> PathBuf {
        self.state_dir.join("memory.json")
    }

    // Local-only state files (NEVER synced)
    pub fn device_local_file(&self) -> PathBuf {
        self.state_dir.join("device_local.json")
    }
    pub fn sync_config_file(&self) -> PathBuf {
        self.state_dir.join("sync_config.json")
    }
    pub fn sync_state_file(&self) -> PathBuf {
        self.state_dir.join("sync_state.json")
    }
    pub fn sync_log_file(&self) -> PathBuf {
        self.logs_dir.join("sync_log.json")
    }
    pub fn backup_index_file(&self) -> PathBuf {
        self.backups_dir.join("index.json")
    }
}

pub fn default_home_dir() -> Result<PathBuf> {
    if let Ok(over) = std::env::var("AGENT_HUB_TEST_USER_HOME") {
        if !over.trim().is_empty() {
            return Ok(PathBuf::from(over.trim()));
        }
    }
    dirs::home_dir().ok_or_else(|| AppError::NotFound("Cannot resolve user home directory".into()))
}

/// Expands `~`, `%VAR%`, and `$VAR` in manifest paths.
pub fn expand_path(raw: &str) -> PathBuf {
    let mut s = raw.trim().to_string();
    if s == "~" || s.starts_with("~/") || s.starts_with("~\\") {
        if let Ok(home) = default_home_dir() {
            let rest = s.strip_prefix('~').unwrap_or("");
            let rest = rest.trim_start_matches(['/', '\\']);
            s = if rest.is_empty() {
                home.display().to_string()
            } else {
                home.join(rest).display().to_string()
            };
        }
    }
    // Expand Windows %VAR%
    let skip_real_env = std::env::var_os("AGENT_HUB_TEST_USER_HOME").is_some();
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '%' {
            if let Some(end) = chars[i + 1..].iter().position(|&c| c == '%') {
                let name: String = chars[i + 1..i + 1 + end].iter().collect();
                if !skip_real_env {
                    if let Ok(val) = std::env::var(&name) {
                        out.push_str(&val);
                        i = i + end + 2;
                        continue;
                    }
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    PathBuf::from(out)
}

/// Atomically writes bytes via a temp file in the same directory and renames over target.
pub fn atomic_write(path: &Path, content: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
        }
    }
    let tmp_name = format!(
        ".{}.tmp-{}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
        uuid::Uuid::new_v4().simple()
    );
    let tmp_path = path.with_file_name(tmp_name);
    {
        let mut f = fs::File::create(&tmp_path).map_err(|e| AppError::io(&tmp_path, e))?;
        f.write_all(content).map_err(|e| AppError::io(&tmp_path, e))?;
        f.sync_all().map_err(|e| AppError::io(&tmp_path, e))?;
    }
    // On Windows fs::rename replaces existing files cleanly on modern Rust/Win10+.
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(AppError::io(path, err));
    }
    Ok(())
}

pub fn read_json_or_default<T: serde::de::DeserializeOwned + Default>(path: &Path) -> Result<T> {
    if !path.exists() {
        return Ok(T::default());
    }
    let text = fs::read_to_string(path).map_err(|e| AppError::io(path, e))?;
    if text.trim().is_empty() {
        return Ok(T::default());
    }
    Ok(serde_json::from_str(&text)?)
}

pub fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let text = serde_json::to_string_pretty(value)?;
    atomic_write(path, text.as_bytes())
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn sha256_dir(dir: &Path) -> Result<String> {
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for entry in walkdir::WalkDir::new(dir).follow_links(false) {
        let entry = entry.map_err(|e| AppError::Invalid(e.to_string()))?;
        if entry.file_type().is_file() {
            let rel = entry
                .path()
                .strip_prefix(dir)
                .map_err(|e| AppError::Invalid(e.to_string()))?
                .to_string_lossy()
                .replace('\\', "/");
            if rel.starts_with(".git/") || rel == ".git" {
                continue;
            }
            files.push((rel, entry.path().to_path_buf()));
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hasher = Sha256::new();
    for (rel, path) in files {
        hasher.update(rel.as_bytes());
        hasher.update(b"\0");
        let bytes = fs::read(&path).map_err(|e| AppError::io(&path, e))?;
        hasher.update(&bytes);
        hasher.update(b"\n");
    }
    Ok(hex::encode(hasher.finalize()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupEntry {
    pub id: String,
    pub target_path: String,
    pub backup_path: String,
    pub reason: String,
    pub created_at: String,
    pub existed_before: bool,
}

/// Backs up an external agent config file before mutating it.
pub fn backup_file(hub: &HubPaths, target: &Path, reason: &str) -> Result<BackupEntry> {
    let id = format!(
        "{}-{}",
        Utc::now().format("%Y%m%dT%H%M%SZ"),
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    );
    let existed = target.exists();
    let safe_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config");
    let backup_path = hub.backups_dir.join(format!("{id}-{safe_name}.bak"));
    if existed {
        fs::copy(target, &backup_path).map_err(|e| AppError::io(&backup_path, e))?;
    } else {
        atomic_write(&backup_path, b"")?;
    }
    let entry = BackupEntry {
        id,
        target_path: target.display().to_string(),
        backup_path: backup_path.display().to_string(),
        reason: reason.to_string(),
        created_at: Utc::now().to_rfc3339(),
        existed_before: existed,
    };
    let mut index: Vec<BackupEntry> = read_json_or_default(&hub.backup_index_file())?;
    index.insert(0, entry.clone());
    if index.len() > 200 {
        for old in index.drain(200..) {
            let _ = fs::remove_file(&old.backup_path);
        }
    }
    write_json_atomic(&hub.backup_index_file(), &index)?;
    Ok(entry)
}

pub fn list_backups(hub: &HubPaths, target_filter: Option<&str>) -> Result<Vec<BackupEntry>> {
    let index: Vec<BackupEntry> = read_json_or_default(&hub.backup_index_file())?;
    Ok(match target_filter {
        Some(f) if !f.trim().is_empty() => index
            .into_iter()
            .filter(|e| e.target_path.eq_ignore_ascii_case(f.trim()))
            .collect(),
        _ => index,
    })
}

pub fn restore_backup(hub: &HubPaths, backup_id: &str) -> Result<String> {
    let index: Vec<BackupEntry> = read_json_or_default(&hub.backup_index_file())?;
    let entry = index
        .into_iter()
        .find(|e| e.id == backup_id)
        .ok_or_else(|| AppError::NotFound(format!("Backup not found: {backup_id}")))?;
    let target = PathBuf::from(&entry.target_path);
    if !entry.existed_before {
        if target.exists() {
            fs::remove_file(&target).map_err(|e| AppError::io(&target, e))?;
        }
        return Ok(format!("Removed {} (did not exist before backup)", entry.target_path));
    }
    let bytes = fs::read(&entry.backup_path).map_err(|e| AppError::io(&entry.backup_path, e))?;
    atomic_write(&target, &bytes)?;
    Ok(format!("Restored {}", entry.target_path))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotInfo {
    pub id: String,
    pub path: String,
    pub created_at: String,
    pub file_count: usize,
    pub total_bytes: u64,
    pub reason: String,
}

const SNAPSHOT_DIRS: &[&str] = &["registry", "skills", "subagents", "prompts", "memory", "hooks"];
const SNAPSHOT_SHARED_FILES: &[&str] = &[
    "state/shared_config.json",
    "state/mcp.json",
    "state/plugins_catalog.json",
    "state/skill_sources.json",
    "state/hooks.json",
    "state/prompts.json",
    "state/memory.json",
];

/// Creates a local backup snapshot of all shared (sanitized) assets.
pub fn create_snapshot(hub: &HubPaths, reason: &str, retention: usize) -> Result<SnapshotInfo> {
    hub.ensure_dirs()?;
    let id = format!(
        "snap-{}-{}",
        Utc::now().format("%Y%m%dT%H%M%SZ"),
        &uuid::Uuid::new_v4().simple().to_string()[..6]
    );
    let dest = hub.snapshots_dir.join(&id);
    fs::create_dir_all(&dest).map_err(|e| AppError::io(&dest, e))?;
    let mut file_count = 0usize;
    let mut total_bytes = 0u64;

    for sub in SNAPSHOT_DIRS {
        let src = hub.root.join(sub);
        if src.is_dir() {
            let (c, b) = copy_dir_recursive(&src, &dest.join(sub))?;
            file_count += c;
            total_bytes += b;
        }
    }
    for rel in SNAPSHOT_SHARED_FILES {
        let src = hub.root.join(rel);
        if src.is_file() {
            let dst = dest.join(rel);
            if let Some(p) = dst.parent() {
                fs::create_dir_all(p).map_err(|e| AppError::io(p, e))?;
            }
            let len = fs::copy(&src, &dst).map_err(|e| AppError::io(&dst, e))?;
            file_count += 1;
            total_bytes += len;
        }
    }

    let info = SnapshotInfo {
        id: id.clone(),
        path: dest.display().to_string(),
        created_at: Utc::now().to_rfc3339(),
        file_count,
        total_bytes,
        reason: reason.to_string(),
    };
    write_json_atomic(&dest.join("snapshot.json"), &info)?;

    // Prune oldest snapshots beyond retention
    let max_keep = retention.max(1);
    let all = list_snapshots(hub)?;
    if all.len() > max_keep {
        for old in &all[max_keep..] {
            let _ = fs::remove_dir_all(&old.path);
        }
    }
    Ok(info)
}

pub fn list_snapshots(hub: &HubPaths) -> Result<Vec<SnapshotInfo>> {
    if !hub.snapshots_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    for entry in fs::read_dir(&hub.snapshots_dir).map_err(|e| AppError::io(&hub.snapshots_dir, e))? {
        let entry = entry.map_err(|e| AppError::io(&hub.snapshots_dir, e))?;
        let meta_path = entry.path().join("snapshot.json");
        if meta_path.is_file() {
            if let Ok(info) = read_json_or_default::<SnapshotInfo>(&meta_path) {
                items.push(info);
            }
        }
    }
    items.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(items)
}

pub fn restore_snapshot(hub: &HubPaths, snapshot_id: &str) -> Result<SnapshotInfo> {
    let snap_dir = hub.snapshots_dir.join(snapshot_id);
    if !snap_dir.is_dir() {
        return Err(AppError::NotFound(format!("Snapshot not found: {snapshot_id}")));
    }
    let info: SnapshotInfo = read_json_or_default(&snap_dir.join("snapshot.json"))?;
    for sub in SNAPSHOT_DIRS {
        let src = snap_dir.join(sub);
        let dst = hub.root.join(sub);
        if src.is_dir() {
            if dst.exists() {
                fs::remove_dir_all(&dst).map_err(|e| AppError::io(&dst, e))?;
            }
            copy_dir_recursive(&src, &dst)?;
        }
    }
    for rel in SNAPSHOT_SHARED_FILES {
        let src = snap_dir.join(rel);
        if src.is_file() {
            let dst = hub.root.join(rel);
            let bytes = fs::read(&src).map_err(|e| AppError::io(&src, e))?;
            atomic_write(&dst, &bytes)?;
        }
    }
    Ok(info)
}

pub fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(usize, u64)> {
    fs::create_dir_all(dst).map_err(|e| AppError::io(dst, e))?;
    let mut count = 0usize;
    let mut bytes = 0u64;
    for entry in walkdir::WalkDir::new(src).follow_links(false) {
        let entry = entry.map_err(|e| AppError::Invalid(e.to_string()))?;
        let rel = entry
            .path()
            .strip_prefix(src)
            .map_err(|e| AppError::Invalid(e.to_string()))?;
        if rel.as_os_str().is_empty() {
            continue;
        }
        let target = dst.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target).map_err(|e| AppError::io(&target, e))?;
        } else if entry.file_type().is_file() {
            if let Some(p) = target.parent() {
                fs::create_dir_all(p).map_err(|e| AppError::io(p, e))?;
            }
            bytes += fs::copy(entry.path(), &target).map_err(|e| AppError::io(&target, e))?;
            count += 1;
        }
    }
    Ok((count, bytes))
}

impl Default for SnapshotInfo {
    fn default() -> Self {
        Self {
            id: String::new(),
            path: String::new(),
            created_at: String::new(),
            file_count: 0,
            total_bytes: 0,
            reason: String::new(),
        }
    }
}
