use crate::paths::{read_json_or_default, write_json_atomic, HubPaths};
use crate::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum InstallMode {
    #[default]
    Copy,
    Junction,
    Symlink,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SharedConfig {
    pub schema_version: u32,
    pub remote_registry_url: String,
    pub default_skill_category: String,
    #[serde(default = "default_subagent_lang")]
    pub subagent_source_lang: String,
    #[serde(default)]
    pub skill_categories: Vec<String>,
    #[serde(default)]
    pub skill_category_map: BTreeMap<String, String>,
}

fn default_subagent_lang() -> String {
    "zh".into()
}

impl Default for SharedConfig {
    fn default() -> Self {
        Self {
            schema_version: 1,
            remote_registry_url: String::new(),
            default_skill_category: "General".into(),
            subagent_source_lang: default_subagent_lang(),
            skill_categories: Vec::new(),
            skill_category_map: BTreeMap::new(),
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LocalAgentOverride {
    /// Whether the user explicitly enabled this agent on THIS device.
    pub enabled: bool,
    /// Archived/hidden from main workspace on THIS device (e.g., after uninstall).
    pub archived: bool,
    /// Whether auto-distribute pushes shared skills to this agent on THIS device.
    pub auto_distribute_skills: bool,
    /// Whether auto-distribute pushes shared MCP servers to this agent on THIS device.
    #[serde(default = "default_true")]
    pub auto_distribute_mcp: bool,
    /// Optional local-only path overrides.
    pub skills_push_dir: Option<String>,
    pub mcp_config_path: Option<String>,
    pub memory_main_file: Option<String>,
    pub rules_dir: Option<String>,
    pub plugins_path: Option<String>,
    pub hooks_path: Option<String>,
}

impl Default for LocalAgentOverride {
    fn default() -> Self {
        Self {
            enabled: false,
            archived: false,
            auto_distribute_skills: false,
            auto_distribute_mcp: true,
            skills_push_dir: None,
            mcp_config_path: None,
            memory_main_file: None,
            rules_dir: None,
            plugins_path: None,
            hooks_path: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationSettings {
    /// 本机技能自动分发: auto-deploy shared skills to local enabled agents on startup/change.
    pub auto_distribute_skills: bool,
    /// Git 自动推送: debounced push on local shared asset mutations.
    pub git_auto_push: bool,
    /// 启动自动拉取: pull remote sync backend when the app starts.
    pub auto_pull_on_startup: bool,
    /// 后台定时双向同步资源库
    pub background_sync_enabled: bool,
    pub sync_interval_minutes: u64,
    /// 后台定时备份
    pub auto_backup_enabled: bool,
    pub backup_interval_minutes: u64,
    pub backup_retention: usize,
}

impl Default for AutomationSettings {
    fn default() -> Self {
        Self {
            auto_distribute_skills: true,
            git_auto_push: false,
            auto_pull_on_startup: false,
            background_sync_enabled: false,
            sync_interval_minutes: 30,
            auto_backup_enabled: true,
            backup_interval_minutes: 120,
            backup_retention: 20,
        }
    }
}

fn default_accent_color() -> String {
    "#10b981".into()
}

fn default_language() -> String {
    "zh".into()
}

fn default_theme_preset() -> String {
    "emerald".into()
}

fn default_log_level() -> String {
    "info".into()
}

fn default_scan_depth() -> usize {
    5
}

fn default_proxy_mode() -> String {
    "system".into()
}

fn default_ssh_port() -> u16 {
    22
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProxySettings {
    /// "none" | "system" | "manual"
    #[serde(default = "default_proxy_mode")]
    pub mode: String,
    pub url: String,
}

impl Default for ProxySettings {
    fn default() -> Self {
        Self {
            mode: default_proxy_mode(),
            url: String::new(),
        }
    }
}

pub fn apply_proxy_to_command(cmd: &mut std::process::Command, proxy: &ProxySettings) {
    match proxy.mode.as_str() {
        "none" => {
            cmd.env_remove("HTTP_PROXY")
                .env_remove("HTTPS_PROXY")
                .env_remove("http_proxy")
                .env_remove("https_proxy")
                .env_remove("ALL_PROXY")
                .env_remove("all_proxy");
        }
        "manual" => {
            let u = proxy.url.trim();
            if !u.is_empty() {
                cmd.env("HTTP_PROXY", u)
                    .env("HTTPS_PROXY", u)
                    .env("http_proxy", u)
                    .env("https_proxy", u);
            }
        }
        _ => {}
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LatencyResult {
    pub ok: bool,
    pub status_code: Option<u16>,
    pub latency_ms: u64,
    pub message: String,
}

pub async fn test_proxy_url(proxy: &ProxySettings, url: &str) -> LatencyResult {
    let target = if url.trim().is_empty() {
        "https://github.com".to_string()
    } else {
        url.trim().to_string()
    };
    let mut builder = reqwest::Client::builder().timeout(std::time::Duration::from_secs(5));
    match proxy.mode.as_str() {
        "none" => {
            builder = builder.no_proxy();
        }
        "manual" => {
            let p_url = proxy.url.trim();
            if p_url.is_empty() {
                return LatencyResult {
                    ok: false,
                    status_code: None,
                    latency_ms: 0,
                    message: "请填写代理地址".into(),
                };
            }
            match reqwest::Proxy::all(p_url) {
                Ok(p) => builder = builder.proxy(p),
                Err(e) => {
                    return LatencyResult {
                        ok: false,
                        status_code: None,
                        latency_ms: 0,
                        message: format!("代理地址无效: {e}"),
                    };
                }
            }
        }
        _ => {}
    }
    let client = match builder.build() {
        Ok(c) => c,
        Err(e) => {
            return LatencyResult {
                ok: false,
                status_code: None,
                latency_ms: 0,
                message: e.to_string(),
            };
        }
    };
    let start = std::time::Instant::now();
    match client.get(&target).send().await {
        Ok(resp) => LatencyResult {
            ok: resp.status().is_success() || resp.status().is_redirection(),
            status_code: Some(resp.status().as_u16()),
            latency_ms: start.elapsed().as_millis() as u64,
            message: format!("HTTP {}", resp.status().as_u16()),
        },
        Err(e) => LatencyResult {
            ok: false,
            status_code: None,
            latency_ms: start.elapsed().as_millis() as u64,
            message: e.to_string(),
        },
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RemoteHostEntry {
    pub id: String,
    pub name: String,
    pub host: String,
    #[serde(default = "default_ssh_port")]
    pub port: u16,
    pub user: String,
    pub key_path: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl Default for RemoteHostEntry {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            host: String::new(),
            port: default_ssh_port(),
            user: String::new(),
            key_path: String::new(),
            enabled: true,
        }
    }
}

/// Strictly LOCAL-ONLY device state (各设备独立部署). Never synced across devices.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeviceLocalConfig {
    pub device_name: String,
    pub install_mode: InstallMode,
    pub theme: String,
    #[serde(default = "default_theme_preset")]
    pub theme_preset: String,
    #[serde(default = "default_accent_color")]
    pub accent_color: String,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default = "default_log_level")]
    pub log_level: String,
    #[serde(default = "default_scan_depth")]
    pub scan_depth: usize,
    #[serde(default)]
    pub proxy: ProxySettings,
    #[serde(default)]
    pub remote_hosts: Vec<RemoteHostEntry>,
    #[serde(default)]
    pub auto_start: bool,
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    #[serde(default)]
    pub update_source: String,
    #[serde(default = "default_true")]
    pub auto_check_update: bool,
    pub agents: BTreeMap<String, LocalAgentOverride>,
    /// Which skill IDs this device chooses to deploy to which agent IDs.
    pub skill_deployments: BTreeMap<String, Vec<String>>,
    pub automation: AutomationSettings,
    pub ignored_candidates: Vec<String>,
}

impl Default for DeviceLocalConfig {
    fn default() -> Self {
        let device_name = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .unwrap_or_else(|_| "local-device".into());
        Self {
            device_name,
            install_mode: InstallMode::Copy,
            theme: "dark".into(),
            theme_preset: default_theme_preset(),
            accent_color: default_accent_color(),
            language: default_language(),
            log_level: default_log_level(),
            scan_depth: default_scan_depth(),
            proxy: ProxySettings::default(),
            remote_hosts: Vec::new(),
            auto_start: false,
            close_to_tray: true,
            update_source: String::new(),
            auto_check_update: true,
            agents: BTreeMap::new(),
            skill_deployments: BTreeMap::new(),
            automation: AutomationSettings::default(),
            ignored_candidates: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SyncProvider {
    #[default]
    Git,
    Webdav,
    S3,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct GitSyncConfig {
    pub repo_url: String,
    pub branch: String,
    pub remote_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct WebDavSyncConfig {
    pub base_url: String,
    pub username: String,
    /// Stored strictly in local `sync_config.json`, never synced.
    pub password: String,
    pub remote_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct S3SyncConfig {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub prefix: String,
    pub access_key: String,
    pub secret_key: String,
    pub force_path_style: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncScope {
    pub skills: bool,
    pub subagents: bool,
    pub mcp: bool,
    pub hooks: bool,
    pub prompts: bool,
    pub registry: bool,
}

impl Default for SyncScope {
    fn default() -> Self {
        Self {
            skills: true,
            subagents: true,
            mcp: true,
            hooks: true,
            prompts: true,
            registry: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncConfig {
    pub enabled: bool,
    pub provider: SyncProvider,
    pub scope: SyncScope,
    pub git: GitSyncConfig,
    pub webdav: WebDavSyncConfig,
    pub s3: S3SyncConfig,
}

pub fn load_shared_config(hub: &HubPaths) -> Result<SharedConfig> {
    read_json_or_default(&hub.shared_config_file())
}

pub fn save_shared_config(hub: &HubPaths, cfg: &SharedConfig) -> Result<()> {
    write_json_atomic(&hub.shared_config_file(), cfg)
}

pub fn load_device_local(hub: &HubPaths) -> Result<DeviceLocalConfig> {
    read_json_or_default(&hub.device_local_file())
}

pub fn save_device_local(hub: &HubPaths, cfg: &DeviceLocalConfig) -> Result<()> {
    write_json_atomic(&hub.device_local_file(), cfg)
}

pub fn load_sync_config(hub: &HubPaths) -> Result<SyncConfig> {
    read_json_or_default(&hub.sync_config_file())
}

pub fn save_sync_config(hub: &HubPaths, cfg: &SyncConfig) -> Result<()> {
    write_json_atomic(&hub.sync_config_file(), cfg)
}
