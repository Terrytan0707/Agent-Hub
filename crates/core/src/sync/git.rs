use crate::config::{apply_proxy_to_command, load_device_local, GitSyncConfig, ProxySettings};
use crate::paths::{atomic_write, HubPaths};
use crate::sync::{
    collect_shared_bundle, filter_hashes_by_scope, hash_bundle, is_path_enabled_in_scope,
    load_sync_scope, load_sync_state, merge_baseline_preserving_unscoped, remove_shared_file,
    save_sync_state, write_conflict_copy, write_shared_file, SyncReport,
};
use crate::{AppError, Result};
use chrono::Utc;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn git_cmd_with_proxy(cwd: &Path, args: &[&str], proxy: &ProxySettings) -> Result<String> {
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

fn git_cmd(cwd: &Path, args: &[&str]) -> Result<String> {
    git_cmd_with_proxy(cwd, args, &ProxySettings::default())
}

pub fn test_connection(cfg: &GitSyncConfig) -> Result<String> {
    let url = cfg.repo_url.trim();
    if url.is_empty() {
        return Err(AppError::Invalid("Git repo URL is empty".into()));
    }
    let tmp = std::env::temp_dir();
    let out = git_cmd(&tmp, &["ls-remote", url])?;
    let refs = out.lines().count();
    Ok(format!("Git remote reachable ({refs} refs)"))
}

fn ensure_work_repo(hub: &HubPaths, cfg: &GitSyncConfig) -> Result<PathBuf> {
    let proxy = load_device_local(hub).map(|c| c.proxy).unwrap_or_default();
    let url = cfg.repo_url.trim();
    if url.is_empty() {
        return Err(AppError::Invalid("Git repo URL is empty".into()));
    }
    let branch = if cfg.branch.trim().is_empty() {
        "main"
    } else {
        cfg.branch.trim()
    };
    let work = hub.sync_work_dir.join("git_repo");
    if work.join(".git").is_dir() {
        let _ = git_cmd_with_proxy(&work, &["remote", "set-url", "origin", url], &proxy);
        // Fetch if remote has commits; ignore empty repo errors.
        let _ = git_cmd_with_proxy(&work, &["fetch", "origin", branch], &proxy);
        let has_remote_branch = git_cmd(&work, &["rev-parse", "--verify", &format!("origin/{branch}")]).is_ok();
        if has_remote_branch {
            let has_head = git_cmd(&work, &["rev-parse", "--verify", "HEAD"]).is_ok();
            if has_head {
                let _ = git_cmd_with_proxy(&work, &["pull", "--rebase", "origin", branch], &proxy);
            } else {
                let _ = git_cmd(&work, &["checkout", "-B", branch, &format!("origin/{branch}")]);
            }
        }
        return Ok(work);
    }

    fs::create_dir_all(&work).map_err(|e| AppError::io(&work, e))?;
    // Try clone first; fallback to init for empty/new repos.
    let clone_ok = git_cmd_with_proxy(
        &hub.sync_work_dir,
        &["clone", "--branch", branch, url, "git_repo"],
        &proxy,
    );
    if clone_ok.is_err() {
        // Clear partial dir and initialize fresh
        if work.exists() {
            let _ = fs::remove_dir_all(&work);
        }
        fs::create_dir_all(&work).map_err(|e| AppError::io(&work, e))?;
        git_cmd(&work, &["init", "-b", branch])?;
        git_cmd(&work, &["remote", "add", "origin", url])?;
        // Ensure local user identity for commits inside sync work repo
        let _ = git_cmd(&work, &["config", "user.name", "Agent Hub"]);
        let _ = git_cmd(&work, &["config", "user.email", "agent-hub@local"]);
        if git_cmd_with_proxy(&work, &["fetch", "origin", branch], &proxy).is_ok() {
            let _ = git_cmd(&work, &["checkout", "-B", branch, &format!("origin/{branch}")]);
        }
    } else {
        let _ = git_cmd(&work, &["config", "user.name", "Agent Hub"]);
        let _ = git_cmd(&work, &["config", "user.email", "agent-hub@local"]);
    }
    Ok(work)
}

fn repo_root_subdir(work: &Path, cfg: &GitSyncConfig) -> PathBuf {
    let sub = cfg.remote_path.trim().trim_matches(['/', '\\']);
    if sub.is_empty() {
        work.to_path_buf()
    } else {
        work.join(sub)
    }
}

fn read_repo_bundle(repo_sub: &Path, scope: &crate::config::SyncScope) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut map = BTreeMap::new();
    if !repo_sub.is_dir() {
        return Ok(map);
    }
    for entry in walkdir::WalkDir::new(repo_sub).follow_links(false) {
        let entry = entry.map_err(|e| AppError::Invalid(e.to_string()))?;
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(repo_sub)
            .map_err(|e| AppError::Invalid(e.to_string()))?
            .to_string_lossy()
            .replace('\\', "/");
        if rel.starts_with(".git/") || rel == ".git" || !is_path_enabled_in_scope(&rel, scope) {
            continue;
        }
        let bytes = fs::read(entry.path()).map_err(|e| AppError::io(entry.path(), e))?;
        map.insert(rel, bytes);
    }
    Ok(map)
}

pub fn pull_only(hub: &HubPaths, cfg: &GitSyncConfig) -> Result<SyncReport> {
    let work = ensure_work_repo(hub, cfg)?;
    let repo_sub = repo_root_subdir(&work, cfg);
    let scope = load_sync_scope(hub);
    let remote = read_repo_bundle(&repo_sub, &scope)?;
    let local = collect_shared_bundle(hub)?;
    let mut pulled = 0usize;
    let mut conflicts = Vec::new();
    let local_hashes = hash_bundle(&local);
    let remote_hashes = hash_bundle(&remote);
    let mut state = load_sync_state(hub)?;

    for (rel, bytes) in &remote {
        let r_hash = &remote_hashes[rel];
        let l_hash = local_hashes.get(rel).map(String::as_str);
        if l_hash == Some(r_hash.as_str()) {
            continue;
        }
        if let Some(lh) = l_hash {
            let base = state.baseline_hashes.get(rel).map(String::as_str);
            if base != Some(lh) && base.is_some() {
                let cpath = write_conflict_copy(hub, rel, &local[rel])?;
                conflicts.push(cpath);
            }
        }
        write_shared_file(hub, rel, bytes)?;
        pulled += 1;
    }

    let new_hashes = hash_bundle(&collect_shared_bundle(hub)?);
    state.baseline_hashes = merge_baseline_preserving_unscoped(&state.baseline_hashes, new_hashes, &scope);
    state.last_sync_at = Some(Utc::now().to_rfc3339());
    state.last_result = Some(format!("Pulled {pulled} files"));
    save_sync_state(hub, &state)?;

    Ok(SyncReport {
        provider: "git".into(),
        direction: "pull".into(),
        pushed: 0,
        pulled,
        conflicts,
        deleted_local: 0,
        deleted_remote: 0,
        message: format!("Git pull complete: {pulled} file(s) updated"),
        timestamp: Utc::now().to_rfc3339(),
    })
}

pub fn push_only(hub: &HubPaths, cfg: &GitSyncConfig) -> Result<SyncReport> {
    let work = ensure_work_repo(hub, cfg)?;
    let repo_sub = repo_root_subdir(&work, cfg);
    fs::create_dir_all(&repo_sub).map_err(|e| AppError::io(&repo_sub, e))?;

    let scope = load_sync_scope(hub);
    let local = collect_shared_bundle(hub)?;
    let remote = read_repo_bundle(&repo_sub, &scope)?;
    let local_hashes = hash_bundle(&local);
    let remote_hashes = hash_bundle(&remote);
    let mut pushed = 0usize;
    let mut deleted_remote = 0usize;

    for (rel, bytes) in &local {
        if remote_hashes.get(rel) != Some(&local_hashes[rel]) {
            atomic_write(&repo_sub.join(rel), bytes)?;
            pushed += 1;
        }
    }
    for rel in remote.keys() {
        if !local.contains_key(rel) {
            let dst = repo_sub.join(rel);
            if dst.is_file() {
                fs::remove_file(&dst).map_err(|e| AppError::io(&dst, e))?;
                deleted_remote += 1;
            }
        }
    }

    let branch = if cfg.branch.trim().is_empty() {
        "main"
    } else {
        cfg.branch.trim()
    };
    if pushed > 0 || deleted_remote > 0 {
        git_cmd(&work, &["add", "-A"])?;
        let status = git_cmd(&work, &["status", "--porcelain"])?;
        if !status.is_empty() {
            let msg = format!("chore(agent-hub): push {}", Utc::now().to_rfc3339());
            git_cmd(&work, &["commit", "-m", &msg])?;
            let proxy = load_device_local(hub).map(|c| c.proxy).unwrap_or_default();
            git_cmd_with_proxy(&work, &["push", "-u", "origin", branch], &proxy)?;
        }
    }

    let mut state = load_sync_state(hub)?;
    state.baseline_hashes = merge_baseline_preserving_unscoped(&state.baseline_hashes, local_hashes, &scope);
    state.last_sync_at = Some(Utc::now().to_rfc3339());
    let message = format!("Git push complete: {pushed} pushed, {deleted_remote} removed");
    state.last_result = Some(message.clone());
    save_sync_state(hub, &state)?;

    Ok(SyncReport {
        provider: "git".into(),
        direction: "push".into(),
        pushed,
        pulled: 0,
        conflicts: Vec::new(),
        deleted_local: 0,
        deleted_remote,
        message,
        timestamp: Utc::now().to_rfc3339(),
    })
}

pub fn sync_bidirectional(hub: &HubPaths, cfg: &GitSyncConfig) -> Result<SyncReport> {
    let work = ensure_work_repo(hub, cfg)?;
    let repo_sub = repo_root_subdir(&work, cfg);
    fs::create_dir_all(&repo_sub).map_err(|e| AppError::io(&repo_sub, e))?;

    let scope = load_sync_scope(hub);
    let local = collect_shared_bundle(hub)?;
    let remote = read_repo_bundle(&repo_sub, &scope)?;
    let local_hashes = hash_bundle(&local);
    let remote_hashes = hash_bundle(&remote);
    let mut state = load_sync_state(hub)?;
    let scoped_baseline = filter_hashes_by_scope(&state.baseline_hashes, &scope);

    let plan = crate::sync::plan_bidirectional_merge(&scoped_baseline, &local_hashes, &remote_hashes);
    let mut pushed = 0usize;
    let mut pulled = 0usize;
    let mut deleted_local = 0usize;
    let mut deleted_remote = 0usize;
    let mut conflicts = Vec::new();

    for rel in &plan.pull {
        if let Some(bytes) = remote.get(rel) {
            write_shared_file(hub, rel, bytes)?;
            pulled += 1;
        }
    }
    for rel in &plan.delete_local {
        remove_shared_file(hub, rel)?;
        deleted_local += 1;
    }
    for rel in &plan.push {
        if let Some(bytes) = local.get(rel) {
            let dst = repo_sub.join(rel);
            atomic_write(&dst, bytes)?;
            pushed += 1;
        }
    }
    for rel in &plan.delete_remote {
        let dst = repo_sub.join(rel);
        if dst.is_file() {
            fs::remove_file(&dst).map_err(|e| AppError::io(&dst, e))?;
            deleted_remote += 1;
        }
    }
    // Resolve conflicts safely: preserve conflict copy of remote, keep local in hub & repo, surface path.
    for rel in &plan.conflicts {
        if let (Some(l_bytes), Some(r_bytes)) = (local.get(rel), remote.get(rel)) {
            let cpath = write_conflict_copy(hub, rel, r_bytes)?;
            conflicts.push(cpath);
            let dst = repo_sub.join(rel);
            atomic_write(&dst, l_bytes)?;
            pushed += 1;
        }
    }

    let branch = if cfg.branch.trim().is_empty() {
        "main"
    } else {
        cfg.branch.trim()
    };

    if pushed > 0 || deleted_remote > 0 {
        git_cmd(&work, &["add", "-A"])?;
        let status = git_cmd(&work, &["status", "--porcelain"])?;
        if !status.is_empty() {
            let msg = format!("chore(agent-hub): sync {}", Utc::now().to_rfc3339());
            git_cmd(&work, &["commit", "-m", &msg])?;
            let proxy = load_device_local(hub).map(|c| c.proxy).unwrap_or_default();
            git_cmd_with_proxy(&work, &["push", "-u", "origin", branch], &proxy)?;
        }
    }

    let new_local = collect_shared_bundle(hub)?;
    state.baseline_hashes = merge_baseline_preserving_unscoped(
        &state.baseline_hashes,
        hash_bundle(&new_local),
        &scope,
    );
    state.last_sync_at = Some(Utc::now().to_rfc3339());
    let message = format!(
        "Git sync complete: pushed {pushed}, pulled {pulled}, conflicts {}",
        conflicts.len()
    );
    state.last_result = Some(message.clone());
    save_sync_state(hub, &state)?;

    Ok(SyncReport {
        provider: "git".into(),
        direction: "bidirectional".into(),
        pushed,
        pulled,
        conflicts,
        deleted_local,
        deleted_remote,
        message,
        timestamp: Utc::now().to_rfc3339(),
    })
}
