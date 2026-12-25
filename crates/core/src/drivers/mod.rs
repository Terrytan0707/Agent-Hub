pub mod hooks;
pub mod mcp;
pub mod memory;
pub mod plugins;
pub mod skills;
pub mod subagents;

use crate::paths::{atomic_write, backup_file, HubPaths};
use crate::Result;
use serde::{Deserialize, Serialize};
use similar::TextDiff;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffPreview {
    pub agent_id: String,
    pub target_path: String,
    pub before: String,
    pub after: String,
    pub unified_diff: String,
    pub has_changes: bool,
}

pub fn build_diff(agent_id: &str, target: &Path, before: &str, after: &str) -> DiffPreview {
    let label = target.display().to_string();
    let unified_diff = TextDiff::from_lines(before, after)
        .unified_diff()
        .context_radius(3)
        .header(&format!("a/{label}"), &format!("b/{label}"))
        .to_string();
    DiffPreview {
        agent_id: agent_id.to_string(),
        target_path: label,
        before: before.to_string(),
        after: after.to_string(),
        unified_diff,
        has_changes: before != after,
    }
}

pub fn read_text_or_empty(path: &Path) -> Result<String> {
    if !path.exists() {
        return Ok(String::new());
    }
    fs::read_to_string(path).map_err(|e| crate::AppError::io(path, e))
}

/// Backs up target, then writes new content atomically. Returns the backup ID.
pub fn backup_and_write(
    hub: &HubPaths,
    target: &Path,
    new_content: &str,
    reason: &str,
) -> Result<String> {
    let backup = backup_file(hub, target, reason)?;
    atomic_write(target, new_content.as_bytes())?;
    Ok(backup.id)
}
