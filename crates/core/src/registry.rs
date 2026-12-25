use crate::paths::{atomic_write, HubPaths};
use crate::{AppError, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;

/// Embedded default declarative agent manifests (zero hardcoded agent names in Rust logic).
const EMBEDDED_MANIFESTS: &[(&str, &str)] = &[
    ("codex", include_str!("../../../registry/agents/codex.json")),
    ("antigravity", include_str!("../../../registry/agents/antigravity.json")),
    ("deepseek-harness", include_str!("../../../registry/agents/deepseek-harness.json")),
    ("claude-code", include_str!("../../../registry/agents/claude-code.json")),
    ("cursor", include_str!("../../../registry/agents/cursor.json")),
    ("windsurf", include_str!("../../../registry/agents/windsurf.json")),
    ("opencode", include_str!("../../../registry/agents/opencode.json")),
    ("copilot", include_str!("../../../registry/agents/copilot.json")),
    ("openclaw", include_str!("../../../registry/agents/openclaw.json")),
    ("pi", include_str!("../../../registry/agents/pi.json")),
    ("gemini-cli", include_str!("../../../registry/agents/gemini-cli.json")),
    ("cline", include_str!("../../../registry/agents/cline.json")),
];

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct DetectRules {
    pub dirs: Vec<String>,
    pub files: Vec<String>,
    pub binaries: Vec<String>,
    pub env_vars: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct SkillsCapability {
    pub scan_dirs: Vec<String>,
    pub push_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct SubagentsCapability {
    pub dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct McpCapability {
    /// Generic format driver: "json-map" | "toml-table" | "yaml-patch"
    pub driver: String,
    pub path: String,
    pub alt_paths: Vec<String>,
    /// Key or dotted path for json-map/toml-table (e.g. "mcpServers", "mcp_servers", "mcp.servers")
    pub root_key: Option<String>,
    /// Schema preset: "standard" | "codex-toml" | "opencode-mcp" | "cordis-mcp"
    pub schema_preset: Option<String>,
    pub headers_key: Option<String>,
    pub env_key: Option<String>,
    pub url_key: Option<String>,
    pub omit_type: bool,
    pub disabled_key: Option<String>,
    pub enabled_key: Option<String>,
    pub id_prefix: Option<String>,
    pub match_field: Option<String>,
    pub match_value: Option<String>,
    pub unsupported_transports: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct MemoryCapability {
    pub main_file: String,
    pub rules_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PluginsCapability {
    /// "dir-list" | "json-list" | "yaml-patch"
    pub driver: String,
    pub path: String,
    pub root_key: Option<String>,
    pub match_field: Option<String>,
    pub exclude_values: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct HooksCapability {
    /// "json-map" | "yaml-patch" | "dir-list"
    pub driver: String,
    pub path: String,
    #[serde(default)]
    pub scan_paths: Vec<String>,
    pub root_key: Option<String>,
    pub match_field: Option<String>,
    pub match_value: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CliCapability {
    pub binary: String,
    pub version_args: Vec<String>,
    pub install_cmd: Option<String>,
    pub update_cmd: Option<String>,
    pub env_keys: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentCapabilities {
    pub skills: Option<SkillsCapability>,
    pub subagents: Option<SubagentsCapability>,
    pub mcp: Option<McpCapability>,
    pub memory: Option<MemoryCapability>,
    pub plugins: Option<PluginsCapability>,
    pub hooks: Option<HooksCapability>,
    pub cli: Option<CliCapability>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentManifest {
    pub id: String,
    pub display_name: String,
    #[serde(default)]
    pub vendor: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub homepage: String,
    #[serde(default)]
    pub detect: DetectRules,
    #[serde(default)]
    pub capabilities: AgentCapabilities,
    #[serde(default)]
    pub is_custom: bool,
}

pub fn validate_manifest(m: &AgentManifest) -> Result<()> {
    let id = m.id.trim();
    if id.is_empty() {
        return Err(AppError::Invalid("Manifest id cannot be empty".into()));
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(AppError::Invalid(format!(
            "Manifest id '{id}' may only contain ASCII letters, digits, -, _"
        )));
    }
    if m.display_name.trim().is_empty() {
        return Err(AppError::Invalid("Manifest displayName cannot be empty".into()));
    }
    if let Some(mcp) = &m.capabilities.mcp {
        if !matches!(mcp.driver.as_str(), "json-map" | "toml-table" | "yaml-patch") {
            return Err(AppError::Invalid(format!(
                "Unsupported MCP driver '{}' in manifest '{id}'",
                mcp.driver
            )));
        }
    }
    if let Some(p) = &m.capabilities.plugins {
        if !matches!(p.driver.as_str(), "dir-list" | "json-list" | "yaml-patch") {
            return Err(AppError::Invalid(format!(
                "Unsupported plugins driver '{}' in manifest '{id}'",
                p.driver
            )));
        }
    }
    if let Some(h) = &m.capabilities.hooks {
        if !matches!(h.driver.as_str(), "json-map" | "yaml-patch" | "dir-list") {
            return Err(AppError::Invalid(format!(
                "Unsupported hooks driver '{}' in manifest '{id}'",
                h.driver
            )));
        }
    }
    Ok(())
}

/// Loads embedded default manifests merged with user/override manifests in `~/.agent-hub/registry/`.
pub fn load_registry(hub: &HubPaths) -> Result<Vec<AgentManifest>> {
    let mut map: BTreeMap<String, AgentManifest> = BTreeMap::new();
    for (_key, raw) in EMBEDDED_MANIFESTS {
        let mut m: AgentManifest = serde_json::from_str(raw)?;
        m.is_custom = false;
        map.insert(m.id.clone(), m);
    }
    if hub.registry_dir.is_dir() {
        for entry in fs::read_dir(&hub.registry_dir).map_err(|e| AppError::io(&hub.registry_dir, e))? {
            let entry = entry.map_err(|e| AppError::io(&hub.registry_dir, e))?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let text = fs::read_to_string(&path).map_err(|e| AppError::io(&path, e))?;
            let mut m: AgentManifest = serde_json::from_str(&text)
                .map_err(|e| AppError::Invalid(format!("Invalid manifest {}: {e}", path.display())))?;
            validate_manifest(&m)?;
            m.is_custom = !map.contains_key(&m.id);
            map.insert(m.id.clone(), m);
        }
    }
    Ok(map.into_values().collect())
}

pub fn get_manifest(hub: &HubPaths, agent_id: &str) -> Result<AgentManifest> {
    load_registry(hub)?
        .into_iter()
        .find(|m| m.id == agent_id)
        .ok_or_else(|| AppError::NotFound(format!("Agent manifest not found: {agent_id}")))
}

pub fn save_manifest(hub: &HubPaths, manifest: &AgentManifest) -> Result<()> {
    validate_manifest(manifest)?;
    hub.ensure_dirs()?;
    let path = hub.registry_dir.join(format!("{}.json", manifest.id.trim()));
    let json = serde_json::to_string_pretty(manifest)?;
    atomic_write(&path, json.as_bytes())
}

pub fn delete_custom_manifest(hub: &HubPaths, agent_id: &str) -> Result<bool> {
    let path = hub.registry_dir.join(format!("{agent_id}.json"));
    if path.exists() {
        fs::remove_file(&path).map_err(|e| AppError::io(&path, e))?;
        return Ok(true);
    }
    Ok(false)
}

/// Fetches a remote JSON array of AgentManifest entries and saves them into `~/.agent-hub/registry/`.
pub async fn refresh_remote_registry(hub: &HubPaths, url: &str) -> Result<usize> {
    let url = url.trim();
    if url.is_empty() {
        return Err(AppError::Invalid("Remote registry URL is empty".into()));
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| AppError::Http(e.to_string()))?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| AppError::Http(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(AppError::Http(format!("Remote registry returned HTTP {}", resp.status())));
    }
    let manifests: Vec<AgentManifest> = resp
        .json()
        .await
        .map_err(|e| AppError::Http(format!("Invalid remote registry JSON: {e}")))?;
    let mut count = 0usize;
    for m in manifests {
        save_manifest(hub, &m)?;
        count += 1;
    }
    Ok(count)
}
