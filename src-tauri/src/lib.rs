use agent_hub_core::catalog::{
    add_skill_source, delete_prompt, extract_prompt_vars, install_skill_from_source, list_prompts,
    list_skill_sources, remove_skill_source, render_prompt, sync_skill_source, upsert_prompt,
    PromptTemplate, SkillRepoSource,
};
use agent_hub_core::config::{
    load_device_local, load_shared_config, load_sync_config, save_device_local, save_shared_config,
    save_sync_config, DeviceLocalConfig, LatencyResult, LocalAgentOverride, ProxySettings,
    RemoteHostEntry, SharedConfig, SyncConfig,
};
use agent_hub_core::discovery::{scan_agents, DetectionReport};
use agent_hub_core::drivers::hooks::{
    adopt_all_hooks, adopt_hook, apply_hook_change, delete_hook, distribute_all_hooks, list_hooks,
    list_hooks_matrix, preview_hook_change, scan_external_hooks, upsert_hook, BatchResult,
    DiscoveredExternalHook, HookEntry, HookMatrixRow,
};
use agent_hub_core::drivers::mcp::{
    adopt_all_mcps, adopt_mcp_entry, apply_mcp_change, delete_mcp_server,
    delete_mcp_server_with_agents, distribute_all_mcps, list_mcp_matrix, list_mcp_servers,
    parse_mcp_snippet, preview_mcp_change, scan_agent_mcp_servers, scan_all_external_mcps,
    set_mcp_enabled, upsert_mcp_server, DiscoveredExternalMcp, McpMatrixRow, McpServerEntry,
};
use agent_hub_core::drivers::memory::{
    adopt_agent_global_prompt, append_snippet_to_all_agents, apply_memory_push,
    list_global_prompt_statuses, load_memory, preview_memory_push, save_memory,
    switch_and_sync_all_agents, AgentPromptStatus, GlobalPromptProfile, MemoryPushMode,
    MemoryStore,
};
use agent_hub_core::drivers::plugins::{
    install_plugin_from_dir, list_plugins, toggle_plugin, uninstall_plugin, PluginEntry,
};
use agent_hub_core::drivers::skills::{
    add_skill_category, adopt_skill, auto_distribute_skills, delete_skill_category, list_hub_skills,
    list_skill_categories, push_skill_to_agent, remove_hub_skill, rename_skill_category,
    scan_external_skills, set_skill_category, uninstall_skill_from_agent, DiscoveredExternalSkill,
    DistributeSummary, SkillInfo,
};
use agent_hub_core::drivers::subagents::{
    delete_subagent, import_subagents_from_dir, install_subagent_to_agent, list_subagents,
    read_subagent_content, sync_builtin_subagent_repo, uninstall_subagent_from_agent,
    upsert_subagent, SubagentInfo, SubagentSyncResult,
};
use agent_hub_core::drivers::DiffPreview;
use agent_hub_core::paths::{
    create_snapshot, list_backups, list_snapshots, restore_backup, restore_snapshot, BackupEntry,
    HubPaths, SnapshotInfo,
};
use agent_hub_core::registry::{
    delete_custom_manifest, load_registry, refresh_remote_registry, save_manifest, AgentManifest,
};
use agent_hub_core::sync::scheduler::{SchedulerState, SyncScheduler};
use agent_hub_core::sync::{
    distribute_all_assets, list_sync_logs, run_pull_only, run_push_only, run_sync, test_connection,
    DistributeAllReport, SyncReport,
};
use agent_hub_core::updater::{
    check_for_update, download_update, UpdateCheckResult, APP_VERSION,
};
use agent_hub_core::{init_layout, AppError};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, State};

#[derive(Clone)]
struct AppState {
    hub: HubPaths,
    scheduler: SyncScheduler,
    update_cancel: Arc<AtomicBool>,
}

type CmdResult<T> = std::result::Result<T, AppError>;

async fn blocking<T, F>(f: F) -> CmdResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> CmdResult<T> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| AppError::Command(e.to_string()))?
}

// --- Agents & Registry ---
#[tauri::command]
async fn cmd_detect_agents(state: State<'_, AppState>) -> CmdResult<DetectionReport> {
    let hub = state.hub.clone();
    blocking(move || scan_agents(&hub)).await
}

#[tauri::command]
async fn cmd_list_registry(state: State<'_, AppState>) -> CmdResult<Vec<AgentManifest>> {
    let hub = state.hub.clone();
    blocking(move || load_registry(&hub)).await
}

#[tauri::command]
fn cmd_save_manifest(state: State<'_, AppState>, manifest: AgentManifest) -> CmdResult<()> {
    save_manifest(&state.hub, &manifest)?;
    state.scheduler.notify_local_mutation();
    Ok(())
}

#[tauri::command]
fn cmd_delete_custom_manifest(state: State<'_, AppState>, agent_id: String) -> CmdResult<bool> {
    delete_custom_manifest(&state.hub, &agent_id)
}

#[tauri::command]
async fn cmd_refresh_remote_registry(state: State<'_, AppState>, url: String) -> CmdResult<usize> {
    refresh_remote_registry(&state.hub, &url).await
}

#[tauri::command]
fn cmd_update_local_agent(
    state: State<'_, AppState>,
    agent_id: String,
    ov: LocalAgentOverride,
) -> CmdResult<()> {
    let mut local = load_device_local(&state.hub)?;
    local.agents.insert(agent_id, ov);
    save_device_local(&state.hub, &local)
}

#[tauri::command]
fn cmd_ignore_candidate(state: State<'_, AppState>, candidate_id: String) -> CmdResult<()> {
    let mut local = load_device_local(&state.hub)?;
    if !local.ignored_candidates.contains(&candidate_id) {
        local.ignored_candidates.push(candidate_id);
        save_device_local(&state.hub, &local)?;
    }
    Ok(())
}

#[tauri::command]
fn cmd_get_shared_config(state: State<'_, AppState>) -> CmdResult<SharedConfig> {
    load_shared_config(&state.hub)
}

#[tauri::command]
fn cmd_save_shared_config(state: State<'_, AppState>, cfg: SharedConfig) -> CmdResult<()> {
    save_shared_config(&state.hub, &cfg)?;
    state.scheduler.notify_local_mutation();
    Ok(())
}

#[tauri::command]
fn cmd_get_device_local(state: State<'_, AppState>) -> CmdResult<DeviceLocalConfig> {
    load_device_local(&state.hub)
}

#[tauri::command]
fn cmd_get_auto_start(state: State<'_, AppState>) -> CmdResult<bool> {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new("reg.exe");
        cmd.args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            "/v",
            "AgentHub",
        ]);
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
        if let Ok(out) = cmd.output() {
            return Ok(out.status.success());
        }
    }
    let local = load_device_local(&state.hub)?;
    Ok(local.auto_start)
}

#[tauri::command]
fn cmd_set_auto_start(state: State<'_, AppState>, enabled: bool) -> CmdResult<bool> {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new("reg.exe");
        if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| AppError::Command(e.to_string()))?;
            let val = format!("\"{}\"", exe.display());
            cmd.args([
                "add",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "AgentHub",
                "/t",
                "REG_SZ",
                "/d",
                &val,
                "/f",
            ]);
        } else {
            cmd.args([
                "delete",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "AgentHub",
                "/f",
            ]);
        }
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
        let out = cmd.output().map_err(|e| AppError::Command(e.to_string()))?;
        if enabled && !out.status.success() {
            return Err(AppError::Command(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ));
        }
    }
    let mut local = load_device_local(&state.hub)?;
    local.auto_start = enabled;
    save_device_local(&state.hub, &local)?;
    Ok(enabled)
}

#[tauri::command]
fn cmd_save_device_local(state: State<'_, AppState>, cfg: DeviceLocalConfig) -> CmdResult<()> {
    save_device_local(&state.hub, &cfg)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct HubPathsInfo {
    root: String,
    logs_dir: String,
    sync_work_dir: String,
    backups_dir: String,
    skills_dir: String,
    subagents_dir: String,
}

#[tauri::command]
fn cmd_get_hub_paths(state: State<'_, AppState>) -> CmdResult<HubPathsInfo> {
    state.hub.ensure_dirs()?;
    Ok(HubPathsInfo {
        root: state.hub.root.display().to_string(),
        logs_dir: state.hub.logs_dir.display().to_string(),
        sync_work_dir: state.hub.sync_work_dir.display().to_string(),
        backups_dir: state.hub.backups_dir.display().to_string(),
        skills_dir: state.hub.skills_dir.display().to_string(),
        subagents_dir: state.hub.subagents_dir.display().to_string(),
    })
}

#[tauri::command]
fn cmd_open_folder(path: String) -> CmdResult<()> {
    let p = PathBuf::from(path.trim());
    if !p.exists() {
        let _ = std::fs::create_dir_all(&p);
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer.exe")
            .arg(&p)
            .spawn()
            .map_err(|e| AppError::Command(e.to_string()))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&p)
            .spawn()
            .map_err(|e| AppError::Command(e.to_string()))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&p)
            .spawn()
            .map_err(|e| AppError::Command(e.to_string()))?;
    }
    Ok(())
}

#[tauri::command]
async fn cmd_test_proxy(proxy: ProxySettings, url: String) -> CmdResult<LatencyResult> {
    Ok(agent_hub_core::config::test_proxy_url(&proxy, &url).await)
}

#[tauri::command]
async fn cmd_test_remote_host(host: RemoteHostEntry) -> CmdResult<LatencyResult> {
    blocking(move || {
        if host.host.trim().is_empty() || host.user.trim().is_empty() {
            return Ok(LatencyResult {
                ok: false,
                status_code: None,
                latency_ms: 0,
                message: "请填写主机地址和用户名".into(),
            });
        }
        let mut cmd = std::process::Command::new("ssh");
        cmd.args([
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=5",
            "-o",
            "StrictHostKeyChecking=accept-new",
            "-p",
            &host.port.max(1).to_string(),
        ]);
        if !host.key_path.trim().is_empty() {
            cmd.args(["-i", host.key_path.trim()]);
        }
        cmd.arg(format!("{}@{}", host.user.trim(), host.host.trim()))
            .arg("echo ok");
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let start = std::time::Instant::now();
        match cmd.output() {
            Ok(out) => {
                let ms = start.elapsed().as_millis() as u64;
                if out.status.success() {
                    Ok(LatencyResult {
                        ok: true,
                        status_code: Some(0),
                        latency_ms: ms,
                        message: "SSH 连接成功".into(),
                    })
                } else {
                    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    Ok(LatencyResult {
                        ok: false,
                        status_code: out.status.code().map(|c| c as u16),
                        latency_ms: ms,
                        message: if err.is_empty() { "SSH 连接失败".into() } else { err },
                    })
                }
            }
            Err(e) => Ok(LatencyResult {
                ok: false,
                status_code: None,
                latency_ms: start.elapsed().as_millis() as u64,
                message: format!("无法启动 ssh: {e}"),
            }),
        }
    })
    .await
}

// --- Skills ---
#[tauri::command]
async fn cmd_list_skills(state: State<'_, AppState>) -> CmdResult<Vec<SkillInfo>> {
    let hub = state.hub.clone();
    blocking(move || list_hub_skills(&hub)).await
}

#[tauri::command]
fn cmd_list_skill_categories(state: State<'_, AppState>) -> CmdResult<Vec<String>> {
    list_skill_categories(&state.hub)
}

#[tauri::command]
fn cmd_add_skill_category(state: State<'_, AppState>, name: String) -> CmdResult<Vec<String>> {
    let cats = add_skill_category(&state.hub, &name)?;
    state.scheduler.notify_local_mutation();
    Ok(cats)
}

#[tauri::command]
fn cmd_rename_skill_category(
    state: State<'_, AppState>,
    old_name: String,
    new_name: String,
) -> CmdResult<Vec<String>> {
    let cats = rename_skill_category(&state.hub, &old_name, &new_name)?;
    state.scheduler.notify_local_mutation();
    Ok(cats)
}

#[tauri::command]
fn cmd_delete_skill_category(state: State<'_, AppState>, name: String) -> CmdResult<Vec<String>> {
    let cats = delete_skill_category(&state.hub, &name)?;
    state.scheduler.notify_local_mutation();
    Ok(cats)
}

#[tauri::command]
fn cmd_set_skill_category(
    state: State<'_, AppState>,
    skill_id: String,
    category: String,
) -> CmdResult<()> {
    set_skill_category(&state.hub, &skill_id, &category)?;
    state.scheduler.notify_local_mutation();
    Ok(())
}

// --- Subagents ---
#[tauri::command]
async fn cmd_list_subagents(state: State<'_, AppState>) -> CmdResult<Vec<SubagentInfo>> {
    let hub = state.hub.clone();
    blocking(move || list_subagents(&hub)).await
}

#[tauri::command]
async fn cmd_read_subagent_content(state: State<'_, AppState>, id: String) -> CmdResult<String> {
    let hub = state.hub.clone();
    blocking(move || read_subagent_content(&hub, &id)).await
}

#[tauri::command]
async fn cmd_upsert_subagent(
    state: State<'_, AppState>,
    id: String,
    name: String,
    description: String,
    category: String,
    content: String,
) -> CmdResult<SubagentInfo> {
    let hub = state.hub.clone();
    let sched = state.scheduler.clone();
    blocking(move || {
        let info = upsert_subagent(&hub, &id, &name, &description, &category, &content)?;
        sched.notify_local_mutation();
        Ok(info)
    })
    .await
}

#[tauri::command]
async fn cmd_delete_subagent(state: State<'_, AppState>, id: String) -> CmdResult<bool> {
    let hub = state.hub.clone();
    let sched = state.scheduler.clone();
    blocking(move || {
        let ok = delete_subagent(&hub, &id)?;
        if ok {
            sched.notify_local_mutation();
        }
        Ok(ok)
    })
    .await
}

#[tauri::command]
async fn cmd_install_subagent(
    state: State<'_, AppState>,
    id: String,
    agent_id: String,
) -> CmdResult<String> {
    let hub = state.hub.clone();
    blocking(move || install_subagent_to_agent(&hub, &id, &agent_id)).await
}

#[tauri::command]
async fn cmd_uninstall_subagent(
    state: State<'_, AppState>,
    id: String,
    agent_id: String,
) -> CmdResult<()> {
    let hub = state.hub.clone();
    blocking(move || uninstall_subagent_from_agent(&hub, &id, &agent_id)).await
}

#[tauri::command]
async fn cmd_import_subagents_dir(
    state: State<'_, AppState>,
    dir: String,
) -> CmdResult<(usize, usize, usize)> {
    let hub = state.hub.clone();
    let sched = state.scheduler.clone();
    blocking(move || {
        let res = import_subagents_from_dir(&hub, &PathBuf::from(dir), "local")?;
        if res.0 > 0 || res.1 > 0 {
            sched.notify_local_mutation();
        }
        Ok(res)
    })
    .await
}

#[tauri::command]
async fn cmd_sync_builtin_subagents(
    state: State<'_, AppState>,
    lang: String,
) -> CmdResult<SubagentSyncResult> {
    let hub = state.hub.clone();
    let sched = state.scheduler.clone();
    blocking(move || {
        let res = sync_builtin_subagent_repo(&hub, &lang)?;
        if res.added > 0 || res.updated > 0 {
            sched.notify_local_mutation();
        }
        Ok(res)
    })
    .await
}

#[tauri::command]
async fn cmd_scan_external_skills(state: State<'_, AppState>) -> CmdResult<Vec<DiscoveredExternalSkill>> {
    let hub = state.hub.clone();
    blocking(move || scan_external_skills(&hub)).await
}

#[tauri::command]
async fn cmd_adopt_skill(
    state: State<'_, AppState>,
    source_path: String,
    custom_id: Option<String>,
) -> CmdResult<String> {
    let hub = state.hub.clone();
    let sched = state.scheduler.clone();
    blocking(move || {
        let id = adopt_skill(&hub, &PathBuf::from(source_path), custom_id.as_deref())?;
        sched.notify_local_mutation();
        Ok(id)
    })
    .await
}

#[tauri::command]
async fn cmd_remove_hub_skill(state: State<'_, AppState>, skill_id: String) -> CmdResult<()> {
    let hub = state.hub.clone();
    let sched = state.scheduler.clone();
    blocking(move || {
        remove_hub_skill(&hub, &skill_id)?;
        sched.notify_local_mutation();
        Ok(())
    })
    .await
}

#[tauri::command]
async fn cmd_push_skill(
    state: State<'_, AppState>,
    skill_id: String,
    agent_id: String,
) -> CmdResult<String> {
    let hub = state.hub.clone();
    blocking(move || push_skill_to_agent(&hub, &skill_id, &agent_id, None)).await
}

#[tauri::command]
async fn cmd_uninstall_skill(
    state: State<'_, AppState>,
    skill_id: String,
    agent_id: String,
) -> CmdResult<()> {
    let hub = state.hub.clone();
    blocking(move || uninstall_skill_from_agent(&hub, &skill_id, &agent_id)).await
}

#[tauri::command]
async fn cmd_auto_distribute_skills(state: State<'_, AppState>) -> CmdResult<DistributeSummary> {
    let hub = state.hub.clone();
    blocking(move || auto_distribute_skills(&hub)).await
}

#[tauri::command]
fn cmd_list_skill_sources(state: State<'_, AppState>) -> CmdResult<Vec<SkillRepoSource>> {
    list_skill_sources(&state.hub)
}

#[tauri::command]
fn cmd_add_skill_source(
    state: State<'_, AppState>,
    name: String,
    repo_url: String,
    branch: String,
) -> CmdResult<SkillRepoSource> {
    let s = add_skill_source(&state.hub, &name, &repo_url, &branch)?;
    state.scheduler.notify_local_mutation();
    Ok(s)
}

#[tauri::command]
fn cmd_remove_skill_source(state: State<'_, AppState>, id: String) -> CmdResult<bool> {
    let ok = remove_skill_source(&state.hub, &id)?;
    state.scheduler.notify_local_mutation();
    Ok(ok)
}

#[tauri::command]
async fn cmd_sync_skill_source(state: State<'_, AppState>, id: String) -> CmdResult<SkillRepoSource> {
    let hub = state.hub.clone();
    blocking(move || sync_skill_source(&hub, &id)).await
}

#[tauri::command]
async fn cmd_install_skill_from_source(
    state: State<'_, AppState>,
    source_id: String,
    rel_path: String,
) -> CmdResult<String> {
    let hub = state.hub.clone();
    let sched = state.scheduler.clone();
    blocking(move || {
        let id = install_skill_from_source(&hub, &source_id, &rel_path)?;
        sched.notify_local_mutation();
        Ok(id)
    })
    .await
}

// --- MCP ---
#[tauri::command]
async fn cmd_list_mcp(state: State<'_, AppState>) -> CmdResult<Vec<McpServerEntry>> {
    let hub = state.hub.clone();
    blocking(move || list_mcp_servers(&hub)).await
}

#[tauri::command]
async fn cmd_list_mcp_matrix(state: State<'_, AppState>) -> CmdResult<Vec<McpMatrixRow>> {
    let hub = state.hub.clone();
    blocking(move || list_mcp_matrix(&hub)).await
}

#[tauri::command]
async fn cmd_scan_all_external_mcps(state: State<'_, AppState>) -> CmdResult<Vec<DiscoveredExternalMcp>> {
    let hub = state.hub.clone();
    blocking(move || scan_all_external_mcps(&hub)).await
}

#[tauri::command]
async fn cmd_adopt_all_mcps(state: State<'_, AppState>) -> CmdResult<usize> {
    let hub = state.hub.clone();
    let sched = state.scheduler.clone();
    blocking(move || {
        let n = adopt_all_mcps(&hub)?;
        sched.notify_local_mutation();
        Ok(n)
    })
    .await
}

#[tauri::command]
async fn cmd_distribute_all_mcps(state: State<'_, AppState>) -> CmdResult<BatchResult> {
    let hub = state.hub.clone();
    blocking(move || distribute_all_mcps(&hub)).await
}

#[tauri::command]
fn cmd_adopt_mcp(state: State<'_, AppState>, entry: McpServerEntry) -> CmdResult<McpServerEntry> {
    let e = adopt_mcp_entry(&state.hub, entry)?;
    state.scheduler.notify_local_mutation();
    Ok(e)
}

#[tauri::command]
fn cmd_set_mcp_enabled(
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> CmdResult<McpServerEntry> {
    let e = set_mcp_enabled(&state.hub, &id, enabled)?;
    state.scheduler.notify_local_mutation();
    Ok(e)
}

#[tauri::command]
async fn cmd_delete_mcp_with_agents(
    state: State<'_, AppState>,
    id: String,
    remove_from_agents: bool,
) -> CmdResult<bool> {
    let hub = state.hub.clone();
    let sched = state.scheduler.clone();
    blocking(move || {
        let ok = delete_mcp_server_with_agents(&hub, &id, remove_from_agents)?;
        sched.notify_local_mutation();
        Ok(ok)
    })
    .await
}

#[tauri::command]
fn cmd_upsert_mcp(state: State<'_, AppState>, entry: McpServerEntry) -> CmdResult<McpServerEntry> {
    let e = upsert_mcp_server(&state.hub, entry)?;
    state.scheduler.notify_local_mutation();
    Ok(e)
}

#[tauri::command]
fn cmd_delete_mcp(state: State<'_, AppState>, id: String) -> CmdResult<bool> {
    let ok = delete_mcp_server(&state.hub, &id)?;
    state.scheduler.notify_local_mutation();
    Ok(ok)
}

#[tauri::command]
fn cmd_parse_mcp_snippet(snippet: String) -> CmdResult<Vec<McpServerEntry>> {
    parse_mcp_snippet(&snippet)
}

#[tauri::command]
async fn cmd_scan_agent_mcp(state: State<'_, AppState>, agent_id: String) -> CmdResult<Vec<McpServerEntry>> {
    let hub = state.hub.clone();
    blocking(move || scan_agent_mcp_servers(&hub, &agent_id)).await
}

#[tauri::command]
fn cmd_preview_mcp(
    state: State<'_, AppState>,
    agent_id: String,
    server_id: String,
    entry: Option<McpServerEntry>,
) -> CmdResult<DiffPreview> {
    preview_mcp_change(&state.hub, &agent_id, &server_id, entry.as_ref())
}

#[tauri::command]
fn cmd_apply_mcp(
    state: State<'_, AppState>,
    agent_id: String,
    server_id: String,
    entry: Option<McpServerEntry>,
) -> CmdResult<(DiffPreview, Option<String>)> {
    apply_mcp_change(&state.hub, &agent_id, &server_id, entry.as_ref())
}

// --- Hooks ---
#[tauri::command]
async fn cmd_list_hooks(state: State<'_, AppState>) -> CmdResult<Vec<HookEntry>> {
    let hub = state.hub.clone();
    blocking(move || list_hooks(&hub)).await
}

#[tauri::command]
async fn cmd_list_hooks_matrix(state: State<'_, AppState>) -> CmdResult<Vec<HookMatrixRow>> {
    let hub = state.hub.clone();
    blocking(move || list_hooks_matrix(&hub)).await
}

#[tauri::command]
async fn cmd_scan_external_hooks(state: State<'_, AppState>) -> CmdResult<Vec<DiscoveredExternalHook>> {
    let hub = state.hub.clone();
    blocking(move || scan_external_hooks(&hub)).await
}

#[tauri::command]
fn cmd_adopt_hook(state: State<'_, AppState>, item: DiscoveredExternalHook) -> CmdResult<HookEntry> {
    let h = adopt_hook(&state.hub, item)?;
    state.scheduler.notify_local_mutation();
    Ok(h)
}

#[tauri::command]
async fn cmd_adopt_all_hooks(state: State<'_, AppState>) -> CmdResult<usize> {
    let hub = state.hub.clone();
    let sched = state.scheduler.clone();
    blocking(move || {
        let n = adopt_all_hooks(&hub)?;
        sched.notify_local_mutation();
        Ok(n)
    })
    .await
}

#[tauri::command]
async fn cmd_distribute_all_hooks(state: State<'_, AppState>) -> CmdResult<BatchResult> {
    let hub = state.hub.clone();
    blocking(move || distribute_all_hooks(&hub)).await
}

#[tauri::command]
fn cmd_upsert_hook(state: State<'_, AppState>, entry: HookEntry) -> CmdResult<HookEntry> {
    let h = upsert_hook(&state.hub, entry)?;
    state.scheduler.notify_local_mutation();
    Ok(h)
}

#[tauri::command]
fn cmd_delete_hook(state: State<'_, AppState>, id: String) -> CmdResult<bool> {
    let ok = delete_hook(&state.hub, &id)?;
    state.scheduler.notify_local_mutation();
    Ok(ok)
}

#[tauri::command]
fn cmd_preview_hook(
    state: State<'_, AppState>,
    agent_id: String,
    hook_id: String,
    hook: Option<HookEntry>,
) -> CmdResult<DiffPreview> {
    preview_hook_change(&state.hub, &agent_id, &hook_id, hook.as_ref())
}

#[tauri::command]
fn cmd_apply_hook(
    state: State<'_, AppState>,
    agent_id: String,
    hook_id: String,
    hook: Option<HookEntry>,
) -> CmdResult<(DiffPreview, Option<String>)> {
    apply_hook_change(&state.hub, &agent_id, &hook_id, hook.as_ref())
}

// --- Plugins ---
#[tauri::command]
async fn cmd_list_plugins(state: State<'_, AppState>) -> CmdResult<Vec<PluginEntry>> {
    let hub = state.hub.clone();
    blocking(move || list_plugins(&hub)).await
}

#[tauri::command]
fn cmd_toggle_plugin(
    state: State<'_, AppState>,
    agent_id: String,
    plugin_id: String,
    enabled: bool,
) -> CmdResult<()> {
    toggle_plugin(&state.hub, &agent_id, &plugin_id, enabled)
}

#[tauri::command]
fn cmd_install_plugin_dir(
    state: State<'_, AppState>,
    agent_id: String,
    src_dir: String,
) -> CmdResult<String> {
    install_plugin_from_dir(&state.hub, &agent_id, &PathBuf::from(src_dir))
}

#[tauri::command]
fn cmd_uninstall_plugin(
    state: State<'_, AppState>,
    agent_id: String,
    plugin_id: String,
) -> CmdResult<()> {
    uninstall_plugin(&state.hub, &agent_id, &plugin_id)
}

// --- Prompts & Global Prompts ---
#[tauri::command]
fn cmd_list_prompts(state: State<'_, AppState>) -> CmdResult<Vec<PromptTemplate>> {
    list_prompts(&state.hub)
}

#[tauri::command]
fn cmd_upsert_prompt(state: State<'_, AppState>, prompt: PromptTemplate) -> CmdResult<PromptTemplate> {
    let p = upsert_prompt(&state.hub, prompt)?;
    state.scheduler.notify_local_mutation();
    Ok(p)
}

#[tauri::command]
fn cmd_delete_prompt(state: State<'_, AppState>, id: String) -> CmdResult<bool> {
    let ok = delete_prompt(&state.hub, &id)?;
    state.scheduler.notify_local_mutation();
    Ok(ok)
}

#[tauri::command]
fn cmd_extract_prompt_vars(template: String) -> Vec<String> {
    extract_prompt_vars(&template)
}

#[tauri::command]
fn cmd_render_prompt(template: String, values: BTreeMap<String, String>) -> String {
    render_prompt(&template, &values)
}

#[tauri::command]
fn cmd_load_memory(state: State<'_, AppState>) -> CmdResult<MemoryStore> {
    load_memory(&state.hub)
}

#[tauri::command]
fn cmd_save_memory(state: State<'_, AppState>, store: MemoryStore) -> CmdResult<()> {
    save_memory(&state.hub, &store)?;
    state.scheduler.notify_local_mutation();
    Ok(())
}

#[tauri::command]
async fn cmd_list_global_prompt_statuses(state: State<'_, AppState>) -> CmdResult<Vec<AgentPromptStatus>> {
    let hub = state.hub.clone();
    blocking(move || list_global_prompt_statuses(&hub)).await
}

#[tauri::command]
fn cmd_adopt_agent_global_prompt(
    state: State<'_, AppState>,
    agent_id: String,
    profile_name: Option<String>,
) -> CmdResult<GlobalPromptProfile> {
    let p = adopt_agent_global_prompt(&state.hub, &agent_id, profile_name.as_deref())?;
    state.scheduler.notify_local_mutation();
    Ok(p)
}

#[tauri::command]
async fn cmd_switch_and_sync_all_prompts(
    state: State<'_, AppState>,
    profile_id: String,
    mode: MemoryPushMode,
) -> CmdResult<BatchResult> {
    let hub = state.hub.clone();
    let sched = state.scheduler.clone();
    blocking(move || {
        let r = switch_and_sync_all_agents(&hub, &profile_id, mode)?;
        sched.notify_local_mutation();
        Ok(r)
    })
    .await
}

#[tauri::command]
async fn cmd_append_snippet_all_prompts(
    state: State<'_, AppState>,
    snippet: String,
) -> CmdResult<BatchResult> {
    let hub = state.hub.clone();
    let sched = state.scheduler.clone();
    blocking(move || {
        let r = append_snippet_to_all_agents(&hub, &snippet)?;
        sched.notify_local_mutation();
        Ok(r)
    })
    .await
}

#[tauri::command]
fn cmd_preview_memory_push(
    state: State<'_, AppState>,
    agent_id: String,
    mode: MemoryPushMode,
) -> CmdResult<DiffPreview> {
    preview_memory_push(&state.hub, &agent_id, mode)
}

#[tauri::command]
fn cmd_apply_memory_push(
    state: State<'_, AppState>,
    agent_id: String,
    mode: MemoryPushMode,
    push_rules: bool,
) -> CmdResult<(DiffPreview, Option<String>, usize)> {
    apply_memory_push(&state.hub, &agent_id, mode, push_rules)
}

// --- Sync & Backups ---
#[tauri::command]
fn cmd_get_sync_config(state: State<'_, AppState>) -> CmdResult<SyncConfig> {
    load_sync_config(&state.hub)
}

#[tauri::command]
fn cmd_save_sync_config(state: State<'_, AppState>, cfg: SyncConfig) -> CmdResult<()> {
    save_sync_config(&state.hub, &cfg)
}

#[tauri::command]
async fn cmd_test_sync_connection(state: State<'_, AppState>, cfg: SyncConfig) -> CmdResult<String> {
    test_connection(&state.hub, &cfg).await
}

#[tauri::command]
async fn cmd_run_sync(state: State<'_, AppState>) -> CmdResult<SyncReport> {
    run_sync(&state.hub, None).await
}

#[tauri::command]
async fn cmd_run_pull(state: State<'_, AppState>) -> CmdResult<SyncReport> {
    run_pull_only(&state.hub).await
}

#[tauri::command]
async fn cmd_run_push(state: State<'_, AppState>) -> CmdResult<SyncReport> {
    run_push_only(&state.hub).await
}

#[tauri::command]
async fn cmd_distribute_all_assets(state: State<'_, AppState>) -> CmdResult<DistributeAllReport> {
    let hub = state.hub.clone();
    blocking(move || distribute_all_assets(&hub)).await
}

#[tauri::command]
fn cmd_list_sync_logs(state: State<'_, AppState>) -> CmdResult<Vec<SyncReport>> {
    list_sync_logs(&state.hub)
}

#[tauri::command]
async fn cmd_scheduler_status(state: State<'_, AppState>) -> CmdResult<SchedulerState> {
    Ok(state.scheduler.status().await)
}

#[tauri::command]
fn cmd_list_backups(
    state: State<'_, AppState>,
    target_filter: Option<String>,
) -> CmdResult<Vec<BackupEntry>> {
    list_backups(&state.hub, target_filter.as_deref())
}

#[tauri::command]
fn cmd_restore_backup(state: State<'_, AppState>, backup_id: String) -> CmdResult<String> {
    restore_backup(&state.hub, &backup_id)
}

#[tauri::command]
fn cmd_list_snapshots(state: State<'_, AppState>) -> CmdResult<Vec<SnapshotInfo>> {
    list_snapshots(&state.hub)
}

#[tauri::command]
fn cmd_create_snapshot(state: State<'_, AppState>, reason: String) -> CmdResult<SnapshotInfo> {
    let local = load_device_local(&state.hub)?;
    create_snapshot(&state.hub, &reason, local.automation.backup_retention)
}

#[tauri::command]
fn cmd_restore_snapshot(state: State<'_, AppState>, snapshot_id: String) -> CmdResult<SnapshotInfo> {
    restore_snapshot(&state.hub, &snapshot_id)
}

// --- App Auto-Update ---
#[tauri::command]
fn cmd_app_version() -> String {
    APP_VERSION.to_string()
}

#[tauri::command]
async fn cmd_check_update(
    state: State<'_, AppState>,
    source_override: Option<String>,
) -> CmdResult<UpdateCheckResult> {
    check_for_update(&state.hub, source_override.as_deref()).await
}

#[tauri::command]
async fn cmd_download_update(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    info: UpdateCheckResult,
) -> CmdResult<String> {
    state.update_cancel.store(false, Ordering::Release);
    let cancel = state.update_cancel.clone();
    let app_handle = app.clone();
    let path = download_update(&state.hub, &info, cancel, move |p| {
        let _ = app_handle.emit("app-update-progress", p);
    })
    .await?;
    Ok(path.display().to_string())
}

#[tauri::command]
fn cmd_cancel_update_download(state: State<'_, AppState>) -> CmdResult<()> {
    state.update_cancel.store(true, Ordering::Release);
    Ok(())
}

#[tauri::command]
fn cmd_install_downloaded_update(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> CmdResult<()> {
    use std::io::Read;
    let raw = PathBuf::from(path.trim());
    let canonical = std::fs::canonicalize(&raw).map_err(|e| AppError::io(&raw, e))?;
    std::fs::create_dir_all(&state.hub.updates_dir)
        .map_err(|e| AppError::io(&state.hub.updates_dir, e))?;
    let updates_root = std::fs::canonicalize(&state.hub.updates_dir)
        .map_err(|e| AppError::io(&state.hub.updates_dir, e))?;
    if !canonical.starts_with(&updates_root) {
        return Err(AppError::Invalid("安装包不在更新目录内".into()));
    }
    let is_exe = canonical
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    if !is_exe {
        return Err(AppError::Invalid("目标文件不是 .exe 安装包".into()));
    }
    let mut f = std::fs::File::open(&canonical).map_err(|e| AppError::io(&canonical, e))?;
    let mut magic = [0u8; 2];
    let n = f.read(&mut magic).map_err(|e| AppError::io(&canonical, e))?;
    if n < 2 || magic != [0x4D, 0x5A] {
        return Err(AppError::Invalid("安装包文件头无效".into()));
    }
    std::process::Command::new(&canonical)
        .args(["/P", "/R"])
        .spawn()
        .map_err(|e| AppError::Command(format!("启动安装程序失败: {e}")))?;
    app.exit(0);
    Ok(())
}

pub fn run() {
    let hub = init_layout().expect("Failed to initialize ~/.agent-hub");
    let crash_log = hub.logs_dir.join("crash.log");
    std::panic::set_hook(Box::new(move |info| {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&crash_log)
        {
            let _ = writeln!(f, "PANIC: {info}");
        }
    }));

    let scheduler = SyncScheduler::new(hub.clone());
    let close_hub = hub.clone();
    let app_state = AppState {
        hub: hub.clone(),
        scheduler: scheduler.clone(),
        update_cancel: Arc::new(AtomicBool::new(false)),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(app_state)
        .on_window_event(move |window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let hide = load_device_local(&close_hub)
                    .map(|c| c.close_to_tray)
                    .unwrap_or(true);
                if hide {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .setup(move |app| {
            let sched = scheduler.clone();
            tauri::async_runtime::spawn(async move {
                sched.spawn();
            });

            let show_i = MenuItem::with_id(app, "show", "显示主窗口", true, None::<&str>)?;
            let sync_i = MenuItem::with_id(app, "sync", "立即双向同步", true, None::<&str>)?;
            let dist_i = MenuItem::with_id(app, "dist", "分发全部到本机", true, None::<&str>)?;
            let snap_i = MenuItem::with_id(app, "backup", "立即备份快照", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "退出 Agent Hub", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_i, &sync_i, &dist_i, &snap_i, &quit_i])?;
            let tray_hub = hub.clone();

            let mut tray = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("Agent Hub")
                .show_menu_on_left_click(false)
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        if let Some(w) = tray.app_handle().get_webview_window("main") {
                            let _ = w.unminimize();
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                })
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.unminimize();
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "sync" => {
                        let h = tray_hub.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = run_sync(&h, None).await;
                        });
                    }
                    "dist" => {
                        let h = tray_hub.clone();
                        tauri::async_runtime::spawn_blocking(move || {
                            let _ = distribute_all_assets(&h);
                        });
                    }
                    "backup" => {
                        if let Ok(local) = load_device_local(&tray_hub) {
                            let _ = create_snapshot(&tray_hub, "tray", local.automation.backup_retention);
                        }
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            let _ = tray.build(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            cmd_detect_agents,
            cmd_list_registry,
            cmd_save_manifest,
            cmd_delete_custom_manifest,
            cmd_refresh_remote_registry,
            cmd_update_local_agent,
            cmd_ignore_candidate,
            cmd_get_shared_config,
            cmd_save_shared_config,
            cmd_get_device_local,
            cmd_save_device_local,
            cmd_get_auto_start,
            cmd_set_auto_start,
            cmd_get_hub_paths,
            cmd_open_folder,
            cmd_test_proxy,
            cmd_test_remote_host,
            cmd_list_skills,
            cmd_list_skill_categories,
            cmd_add_skill_category,
            cmd_rename_skill_category,
            cmd_delete_skill_category,
            cmd_set_skill_category,
            cmd_list_subagents,
            cmd_read_subagent_content,
            cmd_upsert_subagent,
            cmd_delete_subagent,
            cmd_install_subagent,
            cmd_uninstall_subagent,
            cmd_import_subagents_dir,
            cmd_sync_builtin_subagents,
            cmd_scan_external_skills,
            cmd_adopt_skill,
            cmd_remove_hub_skill,
            cmd_push_skill,
            cmd_uninstall_skill,
            cmd_auto_distribute_skills,
            cmd_list_skill_sources,
            cmd_add_skill_source,
            cmd_remove_skill_source,
            cmd_sync_skill_source,
            cmd_install_skill_from_source,
            cmd_list_mcp,
            cmd_list_mcp_matrix,
            cmd_scan_all_external_mcps,
            cmd_adopt_all_mcps,
            cmd_adopt_mcp,
            cmd_set_mcp_enabled,
            cmd_delete_mcp_with_agents,
            cmd_distribute_all_mcps,
            cmd_upsert_mcp,
            cmd_delete_mcp,
            cmd_parse_mcp_snippet,
            cmd_scan_agent_mcp,
            cmd_preview_mcp,
            cmd_apply_mcp,
            cmd_list_hooks,
            cmd_list_hooks_matrix,
            cmd_scan_external_hooks,
            cmd_adopt_hook,
            cmd_adopt_all_hooks,
            cmd_distribute_all_hooks,
            cmd_upsert_hook,
            cmd_delete_hook,
            cmd_preview_hook,
            cmd_apply_hook,
            cmd_list_plugins,
            cmd_toggle_plugin,
            cmd_install_plugin_dir,
            cmd_uninstall_plugin,
            cmd_list_prompts,
            cmd_upsert_prompt,
            cmd_delete_prompt,
            cmd_extract_prompt_vars,
            cmd_render_prompt,
            cmd_load_memory,
            cmd_save_memory,
            cmd_list_global_prompt_statuses,
            cmd_adopt_agent_global_prompt,
            cmd_switch_and_sync_all_prompts,
            cmd_append_snippet_all_prompts,
            cmd_preview_memory_push,
            cmd_apply_memory_push,
            cmd_get_sync_config,
            cmd_save_sync_config,
            cmd_test_sync_connection,
            cmd_run_sync,
            cmd_run_pull,
            cmd_run_push,
            cmd_distribute_all_assets,
            cmd_list_sync_logs,
            cmd_scheduler_status,
            cmd_list_backups,
            cmd_restore_backup,
            cmd_list_snapshots,
            cmd_create_snapshot,
            cmd_restore_snapshot,
            cmd_app_version,
            cmd_check_update,
            cmd_download_update,
            cmd_cancel_update_download,
            cmd_install_downloaded_update,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Agent Hub");
}
