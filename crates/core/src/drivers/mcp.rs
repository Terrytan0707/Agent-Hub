use crate::config::load_device_local;
use crate::drivers::{backup_and_write, build_diff, read_text_or_empty, DiffPreview};
use crate::paths::{expand_path, read_json_or_default, write_json_atomic, HubPaths};
use crate::registry::{get_manifest, McpCapability};
use crate::{AppError, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Unified spec: `{ type: "stdio"|"http"|"sse", command?, args?, env?, cwd?, url?, headers? }`.
    pub spec: Value,
    #[serde(default)]
    pub enabled: bool,
    /// Per-agent opt-in map (stored locally or shared cleanly as IDs).
    #[serde(default)]
    pub target_agents: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct McpCatalog {
    servers: BTreeMap<String, McpServerEntry>,
}

pub fn list_mcp_servers(hub: &HubPaths) -> Result<Vec<McpServerEntry>> {
    let cat: McpCatalog = read_json_or_default(&hub.mcp_file())?;
    Ok(cat.servers.into_values().collect())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpFieldMeta {
    pub kind: String, // "env" | "header"
    pub key: String,
    pub has_value: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpMatrixRow {
    pub entry: McpServerEntry,
    /// agent_id -> "synced" | "missing" | "unsupported"
    pub agent_status: BTreeMap<String, String>,
    pub transport: String,
    pub summary: String,
    pub fields: Vec<McpFieldMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredExternalMcp {
    pub entry: McpServerEntry,
    pub agent_id: String,
    pub in_hub: bool,
}

fn build_summary(obj: &Map<String, Value>, transport: &str) -> String {
    if transport == "stdio" {
        let cmd = obj.get("command").and_then(Value::as_str).unwrap_or("");
        let args: Vec<&str> = obj
            .get("args")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        if args.is_empty() {
            cmd.to_string()
        } else {
            format!("{cmd} {}", args.join(" "))
        }
    } else {
        obj.get("url").and_then(Value::as_str).unwrap_or("").to_string()
    }
}

fn inspect_fields(obj: &Map<String, Value>) -> Vec<McpFieldMeta> {
    let mut fields = Vec::new();
    for (section, kind) in [("env", "env"), ("headers", "header")] {
        let Some(map) = obj.get(section).and_then(Value::as_object) else {
            continue;
        };
        for (key, val) in map {
            let val_str = val.as_str().unwrap_or("");
            fields.push(McpFieldMeta {
                kind: kind.into(),
                key: key.clone(),
                has_value: !val_str.trim().is_empty(),
            });
        }
    }
    fields
}

/// Lists all MCP servers in the central hub along with live per-agent presence status.
pub fn list_mcp_matrix(hub: &HubPaths) -> Result<Vec<McpMatrixRow>> {
    let hub_servers = list_mcp_servers(hub)?;
    let active = crate::discovery::active_manifests(hub)?;
    let mut present_by_agent: BTreeMap<String, std::collections::BTreeSet<String>> = BTreeMap::new();
    for (m, _) in &active {
        if m.capabilities.mcp.is_none() {
            continue;
        }
        let ids = scan_agent_mcp_servers(hub, &m.id)
            .unwrap_or_default()
            .into_iter()
            .map(|e| e.id)
            .collect();
        present_by_agent.insert(m.id.clone(), ids);
    }
    let mut rows = Vec::new();
    for entry in hub_servers {
        let obj = entry.spec.as_object().cloned().unwrap_or_default();
        let transport = infer_transport(&obj);
        let summary = build_summary(&obj, &transport);
        let fields = inspect_fields(&obj);
        let mut agent_status = BTreeMap::new();
        for (m, _) in &active {
            let Some(cap) = &m.capabilities.mcp else { continue };
            if cap.unsupported_transports.iter().any(|u| u.eq_ignore_ascii_case(&transport)) {
                agent_status.insert(m.id.clone(), "unsupported".into());
            } else if present_by_agent.get(&m.id).is_some_and(|s| s.contains(&entry.id)) {
                agent_status.insert(m.id.clone(), "synced".into());
            } else {
                agent_status.insert(m.id.clone(), "missing".into());
            }
        }
        rows.push(McpMatrixRow {
            entry,
            agent_status,
            transport,
            summary,
            fields,
        });
    }
    Ok(rows)
}

/// Adopts a single discovered external MCP server into the central hub.
pub fn adopt_mcp_entry(hub: &HubPaths, entry: McpServerEntry) -> Result<McpServerEntry> {
    upsert_mcp_server(hub, entry)
}

/// Auto-scans MCP servers across ALL active detected agents.
pub fn scan_all_external_mcps(hub: &HubPaths) -> Result<Vec<DiscoveredExternalMcp>> {
    let active = crate::discovery::active_manifests(hub)?;
    let hub_ids: std::collections::BTreeSet<String> = list_mcp_servers(hub)?
        .into_iter()
        .map(|s| s.id)
        .collect();
    let mut found = Vec::new();
    for (m, _) in active {
        if m.capabilities.mcp.is_none() {
            continue;
        }
        let servers = scan_agent_mcp_servers(hub, &m.id).unwrap_or_default();
        for entry in servers {
            let in_hub = hub_ids.contains(&entry.id);
            found.push(DiscoveredExternalMcp {
                entry,
                agent_id: m.id.clone(),
                in_hub,
            });
        }
    }
    found.sort_by(|a, b| a.entry.id.cmp(&b.entry.id).then(a.agent_id.cmp(&b.agent_id)));
    Ok(found)
}

/// Adopts every newly discovered external MCP server across all detected agents into the central hub.
pub fn adopt_all_mcps(hub: &HubPaths) -> Result<usize> {
    let discovered = scan_all_external_mcps(hub)?;
    let mut seen = std::collections::BTreeSet::new();
    let mut count = 0usize;
    for item in discovered {
        if !item.in_hub && seen.insert(item.entry.id.clone()) {
            adopt_mcp_entry(hub, item.entry)?;
            count += 1;
        }
    }
    Ok(count)
}

pub fn set_mcp_enabled(hub: &HubPaths, id: &str, enabled: bool) -> Result<McpServerEntry> {
    let mut cat: McpCatalog = read_json_or_default(&hub.mcp_file())?;
    let entry = cat
        .servers
        .get_mut(id.trim())
        .ok_or_else(|| AppError::NotFound(format!("MCP server not found: {id}")))?;
    entry.enabled = enabled;
    let out = entry.clone();
    write_json_atomic(&hub.mcp_file(), &cat)?;
    Ok(out)
}

pub fn delete_mcp_server_with_agents(
    hub: &HubPaths,
    id: &str,
    remove_from_agents: bool,
) -> Result<bool> {
    let trimmed = id.trim();
    if remove_from_agents {
        if let Ok(active) = crate::discovery::active_manifests(hub) {
            for (m, _) in active {
                if m.capabilities.mcp.is_some() {
                    let _ = apply_mcp_change(hub, &m.id, trimmed, None);
                }
            }
        }
    }
    delete_mcp_server(hub, trimmed)
}

/// Distributes all enabled MCP servers to every active compatible agent (auto-backup, skips unsupported transports & paused agents).
pub fn distribute_all_mcps(hub: &HubPaths) -> Result<crate::drivers::hooks::BatchResult> {
    let servers = list_mcp_servers(hub)?;
    let active = crate::discovery::active_manifests(hub)?;
    let mut applied = 0usize;
    let mut skipped = 0usize;
    let mut errors = Vec::new();
    for srv in &servers {
        if !srv.enabled {
            skipped += 1;
            continue;
        }
        let obj = srv.spec.as_object().cloned().unwrap_or_default();
        let transport = infer_transport(&obj);
        for (m, ov) in &active {
            if !ov.auto_distribute_mcp {
                skipped += 1;
                continue;
            }
            let Some(cap) = &m.capabilities.mcp else { continue };
            if cap.unsupported_transports.iter().any(|u| u.eq_ignore_ascii_case(&transport)) {
                skipped += 1;
                continue;
            }
            match apply_mcp_change(hub, &m.id, &srv.id, Some(srv)) {
                Ok((diff, _)) => {
                    if diff.has_changes {
                        applied += 1;
                    } else {
                        skipped += 1;
                    }
                }
                Err(e) => errors.push(format!("{} -> {}: {e}", srv.id, m.id)),
            }
        }
    }
    Ok(crate::drivers::hooks::BatchResult { applied, skipped, errors })
}

pub fn upsert_mcp_server(hub: &HubPaths, mut entry: McpServerEntry) -> Result<McpServerEntry> {
    if entry.id.trim().is_empty() {
        return Err(AppError::Invalid("MCP server id cannot be empty".into()));
    }
    if let Some(obj) = entry.spec.as_object_mut() {
        normalize_url_aliases(obj);
        let t = infer_transport(obj);
        obj.insert("type".into(), json!(t));
    }
    validate_spec(&entry.spec)?;
    entry.id = entry.id.trim().to_string();

    let mut cat: McpCatalog = read_json_or_default(&hub.mcp_file())?;
    cat.servers.insert(entry.id.clone(), entry.clone());
    write_json_atomic(&hub.mcp_file(), &cat)?;
    Ok(entry)
}

pub fn delete_mcp_server(hub: &HubPaths, id: &str) -> Result<bool> {
    let mut cat: McpCatalog = read_json_or_default(&hub.mcp_file())?;
    let removed = cat.servers.remove(id.trim()).is_some();
    if removed {
        write_json_atomic(&hub.mcp_file(), &cat)?;
    }
    Ok(removed)
}

pub fn validate_spec(spec: &Value) -> Result<()> {
    let obj = spec
        .as_object()
        .ok_or_else(|| AppError::Invalid("MCP spec must be a JSON object".into()))?;
    let transport = infer_transport(obj);
    match transport.as_str() {
        "stdio" => {
            if obj.get("command").and_then(Value::as_str).unwrap_or("").trim().is_empty() {
                return Err(AppError::Invalid("stdio MCP server requires a non-empty 'command'".into()));
            }
        }
        "http" | "sse" => {
            if obj.get("url").and_then(Value::as_str).unwrap_or("").trim().is_empty() {
                return Err(AppError::Invalid("http/sse MCP server requires a non-empty 'url'".into()));
            }
        }
        other => {
            return Err(AppError::Invalid(format!("Unsupported MCP transport: {other}")));
        }
    }
    Ok(())
}

fn normalize_url_aliases(obj: &mut Map<String, Value>) {
    let has_url = obj
        .get("url")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty());
    if has_url {
        return;
    }
    for alias in ["serverUrl", "httpUrl", "endpoint"] {
        if let Some(val) = obj
            .get(alias)
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(String::from)
        {
            obj.insert("url".into(), json!(val));
            obj.remove(alias);
            return;
        }
    }
}

fn infer_transport(obj: &Map<String, Value>) -> String {
    if let Some(t) = obj.get("type").and_then(Value::as_str) {
        let t = t.to_ascii_lowercase();
        return match t.as_str() {
            "streamable-http" | "streamable_http" | "remote" => "http".into(),
            "local" => "stdio".into(),
            _ => t,
        };
    }
    if ["url", "serverUrl", "httpUrl", "endpoint"]
        .iter()
        .any(|k| obj.get(*k).and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty()))
    {
        "http".into()
    } else {
        "stdio".into()
    }
}

/// Smart snippet parser: accepts README JSON snippets (`{ "mcpServers": { ... } }`, `{ "id": { ... } }`,
/// bare `{ "command": ... }`, or `npx -y ...` shell command).
pub fn parse_mcp_snippet(snippet: &str) -> Result<Vec<McpServerEntry>> {
    let text = snippet.trim();
    if text.is_empty() {
        return Err(AppError::Invalid("Snippet is empty".into()));
    }
    if text.starts_with('{') {
        let val: Value = json5::from_str(text)
            .map_err(|e| AppError::Invalid(format!("Invalid JSON/JSON5 snippet: {e}")))?;
        let obj = val
            .as_object()
            .ok_or_else(|| AppError::Invalid("Snippet root must be an object".into()))?;
        if let Some(servers) = obj
            .get("mcpServers")
            .or_else(|| obj.get("servers"))
            .and_then(Value::as_object)
        {
            return servers_map_to_entries(servers);
        }
        if obj.contains_key("command") || obj.contains_key("url") {
            let id = infer_id_from_spec(obj);
            return Ok(vec![McpServerEntry {
                id: id.clone(),
                name: id,
                description: String::new(),
                tags: Vec::new(),
                spec: normalize_spec(obj),
                enabled: true,
                target_agents: Vec::new(),
            }]);
        }
        return servers_map_to_entries(obj);
    }

    // Shell command fallback: e.g. `npx -y @modelcontextprotocol/server-github`
    let parts = split_shell_words(text);
    if parts.is_empty() {
        return Err(AppError::Invalid("Cannot parse MCP command snippet".into()));
    }
    let command = parts[0].clone();
    let args: Vec<Value> = parts[1..].iter().map(|s| json!(s)).collect();
    let mut obj = Map::new();
    obj.insert("type".into(), json!("stdio"));
    obj.insert("command".into(), json!(command));
    obj.insert("args".into(), Value::Array(args));
    let id = infer_id_from_spec(&obj);
    Ok(vec![McpServerEntry {
        id: id.clone(),
        name: id,
        description: String::new(),
        tags: Vec::new(),
        spec: Value::Object(obj),
        enabled: true,
        target_agents: Vec::new(),
    }])
}

fn servers_map_to_entries(map: &Map<String, Value>) -> Result<Vec<McpServerEntry>> {
    let mut out = Vec::new();
    for (id, spec_val) in map {
        let Some(spec_obj) = spec_val.as_object() else {
            continue;
        };
        out.push(McpServerEntry {
            id: id.clone(),
            name: id.clone(),
            description: String::new(),
            tags: Vec::new(),
            spec: normalize_spec(spec_obj),
            enabled: true,
            target_agents: Vec::new(),
        });
    }
    if out.is_empty() {
        return Err(AppError::Invalid("No valid MCP servers found in snippet".into()));
    }
    Ok(out)
}

fn normalize_spec(obj: &Map<String, Value>) -> Value {
    let mut out = obj.clone();
    normalize_url_aliases(&mut out);
    let transport = infer_transport(&out);
    out.insert("type".into(), json!(transport));
    Value::Object(out)
}

fn infer_id_from_spec(obj: &Map<String, Value>) -> String {
    if let Some(args) = obj.get("args").and_then(Value::as_array) {
        for arg in args.iter().rev() {
            if let Some(s) = arg.as_str() {
                if !s.starts_with('-') {
                    let clean = s
                        .rsplit('/')
                        .next()
                        .unwrap_or(s)
                        .trim_start_matches('@')
                        .trim_start_matches("server-")
                        .chars()
                        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c.to_ascii_lowercase() } else { '-' })
                        .collect::<String>();
                    if !clean.is_empty() {
                        return clean;
                    }
                }
            }
        }
    }
    obj.get("command")
        .and_then(Value::as_str)
        .unwrap_or("mcp-server")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c.to_ascii_lowercase() } else { '-' })
        .collect()
}

fn split_shell_words(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for ch in input.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => cur.push(ch),
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch.is_whitespace() => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            None => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn resolve_target_path(hub: &HubPaths, agent_id: &str) -> Result<(McpCapability, PathBuf)> {
    let manifest = get_manifest(hub, agent_id)?;
    let cap = manifest
        .capabilities
        .mcp
        .ok_or_else(|| AppError::Unsupported(format!("Agent '{agent_id}' does not declare MCP support")))?;
    let local = load_device_local(hub)?;
    let path_str = local
        .agents
        .get(agent_id)
        .and_then(|o| o.mcp_config_path.as_deref())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&cap.path);
    let target = expand_path(path_str);
    Ok((cap, target))
}

/// Computes unified diff preview for upserting or removing an MCP server in any manifest-configured agent.
pub fn preview_mcp_change(
    hub: &HubPaths,
    agent_id: &str,
    server_id: &str,
    entry: Option<&McpServerEntry>,
) -> Result<DiffPreview> {
    let (cap, target) = resolve_target_path(hub, agent_id)?;
    let before = read_text_or_empty(&target)?;
    let resolved_spec = match entry {
        Some(e) => {
            let t = infer_transport(e.spec.as_object().unwrap_or(&Map::new()));
            if cap.unsupported_transports.iter().any(|u| u.eq_ignore_ascii_case(&t)) {
                return Err(AppError::Unsupported(format!(
                    "Agent '{agent_id}' does not support MCP transport '{t}'"
                )));
            }
            Some(e.spec.clone())
        }
        None => None,
    };
    let after = match cap.driver.as_str() {
        "json-map" => apply_json_map(&before, &cap, server_id, resolved_spec.as_ref())?,
        "toml-table" => apply_toml_table(&before, &cap, server_id, resolved_spec.as_ref())?,
        "yaml-patch" => apply_yaml_patch(&before, &cap, server_id, resolved_spec.as_ref())?,
        other => return Err(AppError::Unsupported(format!("Unknown MCP driver: {other}"))),
    };
    Ok(build_diff(agent_id, &target, &before, &after))
}

/// Applies an MCP server upsert or removal (with automatic pre-write backup + atomic write).
pub fn apply_mcp_change(
    hub: &HubPaths,
    agent_id: &str,
    server_id: &str,
    entry: Option<&McpServerEntry>,
) -> Result<(DiffPreview, Option<String>)> {
    let diff = preview_mcp_change(hub, agent_id, server_id, entry)?;
    if !diff.has_changes {
        return Ok((diff, None));
    }
    let reason = match entry {
        Some(_) => format!("MCP upsert '{server_id}' on '{agent_id}'"),
        None => format!("MCP remove '{server_id}' on '{agent_id}'"),
    };
    let target = PathBuf::from(&diff.target_path);
    let backup_id = backup_and_write(hub, &target, &diff.after, &reason)?;
    Ok((diff, Some(backup_id)))
}

/// Scans an agent's MCP config file and returns its discovered servers (universal adoption).
pub fn scan_agent_mcp_servers(hub: &HubPaths, agent_id: &str) -> Result<Vec<McpServerEntry>> {
    let (cap, target) = resolve_target_path(hub, agent_id)?;
    let text = read_text_or_empty(&target)?;
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    match cap.driver.as_str() {
        "json-map" => read_json_map(&text, &cap),
        "toml-table" => read_toml_table(&text, &cap),
        "yaml-patch" => read_yaml_patch(&text, &cap),
        other => Err(AppError::Unsupported(format!("Unknown MCP driver: {other}"))),
    }
}

fn apply_json_map(
    before: &str,
    cap: &McpCapability,
    server_id: &str,
    spec: Option<&Value>,
) -> Result<String> {
    let mut doc: Value = if before.trim().is_empty() {
        json!({})
    } else {
        json5::from_str(before)
            .map_err(|e| AppError::Invalid(format!("Invalid JSON config: {e}")))?
    };
    let root_key = cap.root_key.as_deref().unwrap_or("mcpServers");
    let container = ensure_json_path(&mut doc, root_key)?;
    match spec {
        Some(raw) => {
            let formatted = format_json_spec(raw, cap)?;
            container.insert(server_id.to_string(), formatted);
        }
        None => {
            container.remove(server_id);
        }
    }
    Ok(serde_json::to_string_pretty(&doc)? + "\n")
}

fn format_json_spec(spec: &Value, cap: &McpCapability) -> Result<Value> {
    let obj = spec
        .as_object()
        .ok_or_else(|| AppError::Invalid("MCP spec must be an object".into()))?;
    let transport = infer_transport(obj);
    let mut out = Map::new();
    let preset = cap.schema_preset.as_deref().unwrap_or("standard");
    let env_key = cap.env_key.as_deref().unwrap_or("env");
    let headers_key = cap.headers_key.as_deref().unwrap_or("headers");

    if preset == "opencode-mcp" {
        if transport == "stdio" {
            out.insert("type".into(), json!("local"));
            let mut cmd_arr = vec![obj.get("command").cloned().unwrap_or(json!(""))];
            if let Some(args) = obj.get("args").and_then(Value::as_array) {
                cmd_arr.extend(args.iter().cloned());
            }
            out.insert("command".into(), Value::Array(cmd_arr));
            if let Some(env) = obj.get("env") {
                out.insert(env_key.into(), env.clone());
            }
        } else {
            out.insert("type".into(), json!("remote"));
            if let Some(url) = obj.get("url") {
                out.insert("url".into(), url.clone());
            }
            if let Some(headers) = obj.get("headers") {
                out.insert(headers_key.into(), headers.clone());
            }
        }
        if let Some(ek) = &cap.enabled_key {
            out.insert(ek.clone(), json!(true));
        }
        return Ok(Value::Object(out));
    }

    if !cap.omit_type {
        out.insert("type".into(), json!(transport));
    }
    if transport == "stdio" {
        if let Some(c) = obj.get("command") {
            out.insert("command".into(), c.clone());
        }
        if let Some(a) = obj.get("args") {
            out.insert("args".into(), a.clone());
        }
        if let Some(cwd) = obj.get("cwd") {
            out.insert("cwd".into(), cwd.clone());
        }
        if let Some(env) = obj.get("env") {
            if env.as_object().is_some_and(|m| !m.is_empty()) {
                out.insert(env_key.into(), env.clone());
            }
        }
    } else {
        if let Some(u) = obj.get("url") {
            let url_key = cap.url_key.as_deref().unwrap_or("url");
            out.insert(url_key.into(), u.clone());
        }
        if let Some(h) = obj.get("headers") {
            if h.as_object().is_some_and(|m| !m.is_empty()) {
                out.insert(headers_key.into(), h.clone());
            }
        }
    }
    if let Some(dk) = &cap.disabled_key {
        out.insert(dk.clone(), json!(false));
    }
    if let Some(ek) = &cap.enabled_key {
        out.insert(ek.clone(), json!(true));
    }
    Ok(Value::Object(out))
}

fn ensure_json_path<'a>(doc: &'a mut Value, dotted: &str) -> Result<&'a mut Map<String, Value>> {
    let mut cur = doc;
    for seg in dotted.split('.').filter(|s| !s.is_empty()) {
        if !cur.is_object() {
            *cur = json!({});
        }
        cur = cur
            .as_object_mut()
            .unwrap()
            .entry(seg.to_string())
            .or_insert_with(|| json!({}));
    }
    if !cur.is_object() {
        *cur = json!({});
    }
    Ok(cur.as_object_mut().unwrap())
}

fn read_json_map(text: &str, cap: &McpCapability) -> Result<Vec<McpServerEntry>> {
    let doc: Value = json5::from_str(text)
        .map_err(|e| AppError::Invalid(format!("Invalid JSON config: {e}")))?;
    let root_key = cap.root_key.as_deref().unwrap_or("mcpServers");
    let mut cur = &doc;
    for seg in root_key.split('.').filter(|s| !s.is_empty()) {
        let Some(next) = cur.get(seg) else {
            return Ok(Vec::new());
        };
        cur = next;
    }
    let Some(map) = cur.as_object() else {
        return Ok(Vec::new());
    };
    let mut entries = Vec::new();
    for (id, raw) in map {
        let Some(obj) = raw.as_object() else {
            continue;
        };
        let mut norm = Map::new();
        if cap.schema_preset.as_deref() == Some("opencode-mcp") {
            let t = obj.get("type").and_then(Value::as_str).unwrap_or("local");
            if t == "local" {
                norm.insert("type".into(), json!("stdio"));
                if let Some(arr) = obj.get("command").and_then(Value::as_array) {
                    if let Some(first) = arr.first() {
                        norm.insert("command".into(), first.clone());
                    }
                    if arr.len() > 1 {
                        norm.insert("args".into(), Value::Array(arr[1..].to_vec()));
                    }
                }
                if let Some(env) = obj.get("environment") {
                    norm.insert("env".into(), env.clone());
                }
            } else {
                norm.insert("type".into(), json!("http"));
                if let Some(u) = obj.get("url") {
                    norm.insert("url".into(), u.clone());
                }
                if let Some(h) = obj.get("headers") {
                    norm.insert("headers".into(), h.clone());
                }
            }
        } else {
            norm = obj.clone();
            normalize_url_aliases(&mut norm);
            let t = infer_transport(&norm);
            norm.insert("type".into(), json!(t));
            norm.remove("disabled");
            norm.remove("enabled");
        }
        entries.push(McpServerEntry {
            id: id.clone(),
            name: id.clone(),
            description: String::new(),
            tags: Vec::new(),
            spec: Value::Object(norm),
            enabled: obj.get("disabled").and_then(Value::as_bool) != Some(true),
            target_agents: Vec::new(),
        });
    }
    Ok(entries)
}

fn apply_toml_table(
    before: &str,
    cap: &McpCapability,
    server_id: &str,
    spec: Option<&Value>,
) -> Result<String> {
    let mut doc: toml_edit::DocumentMut = if before.trim().is_empty() {
        toml_edit::DocumentMut::new()
    } else {
        before
            .parse::<toml_edit::DocumentMut>()
            .map_err(|e| AppError::Toml(e.to_string()))?
    };
    let root_key = cap.root_key.as_deref().unwrap_or("mcp_servers");
    if !doc.contains_key(root_key) {
        doc[root_key] = toml_edit::Item::Table(toml_edit::Table::new());
    }
    let root_tbl = doc[root_key]
        .as_table_mut()
        .ok_or_else(|| AppError::Toml(format!("'{root_key}' is not a TOML table")))?;
    match spec {
        Some(val) => {
            let obj = val
                .as_object()
                .ok_or_else(|| AppError::Invalid("MCP spec must be an object".into()))?;
            let transport = infer_transport(obj);
            let mut tbl = toml_edit::Table::new();
            let headers_key = cap.headers_key.as_deref().unwrap_or("http_headers");
            let env_key = cap.env_key.as_deref().unwrap_or("env");
            if !cap.omit_type {
                tbl["type"] = toml_edit::value(transport.as_str());
            }
            if transport == "stdio" {
                if let Some(cmd) = obj.get("command").and_then(Value::as_str) {
                    tbl["command"] = toml_edit::value(cmd);
                }
                if let Some(args) = obj.get("args").and_then(Value::as_array) {
                    let mut arr = toml_edit::Array::new();
                    for a in args {
                        if let Some(s) = a.as_str() {
                            arr.push(s);
                        }
                    }
                    tbl["args"] = toml_edit::value(arr);
                }
                if let Some(cwd) = obj.get("cwd").and_then(Value::as_str) {
                    if !cwd.trim().is_empty() {
                        tbl["cwd"] = toml_edit::value(cwd);
                    }
                }
                if let Some(env) = obj.get("env").and_then(Value::as_object) {
                    if !env.is_empty() {
                        let mut sub = toml_edit::Table::new();
                        for (k, v) in env {
                            if let Some(s) = v.as_str() {
                                sub[k.as_str()] = toml_edit::value(s);
                            }
                        }
                        tbl[env_key] = toml_edit::Item::Table(sub);
                    }
                }
            } else {
                if let Some(url) = obj.get("url").and_then(Value::as_str) {
                    tbl["url"] = toml_edit::value(url);
                }
                if let Some(headers) = obj.get("headers").and_then(Value::as_object) {
                    if !headers.is_empty() {
                        let mut sub = toml_edit::Table::new();
                        for (k, v) in headers {
                            if let Some(s) = v.as_str() {
                                sub[k.as_str()] = toml_edit::value(s);
                            }
                        }
                        tbl[headers_key] = toml_edit::Item::Table(sub);
                    }
                }
            }
            if let Some(ek) = &cap.enabled_key {
                tbl[ek.as_str()] = toml_edit::value(true);
            }
            root_tbl.insert(server_id, toml_edit::Item::Table(tbl));
        }
        None => {
            root_tbl.remove(server_id);
        }
    }
    Ok(doc.to_string())
}

fn read_toml_table(text: &str, cap: &McpCapability) -> Result<Vec<McpServerEntry>> {
    let doc = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| AppError::Toml(e.to_string()))?;
    let root_key = cap.root_key.as_deref().unwrap_or("mcp_servers");
    let Some(tbl) = doc.get(root_key).and_then(|i| i.as_table()) else {
        return Ok(Vec::new());
    };
    let headers_key = cap.headers_key.as_deref().unwrap_or("http_headers");
    let env_key = cap.env_key.as_deref().unwrap_or("env");
    let mut out = Vec::new();
    for (id, item) in tbl.iter() {
        let Some(sub) = item.as_table() else {
            continue;
        };
        let mut norm = Map::new();
        if let Some(url) = sub.get("url").and_then(|v| v.as_str()) {
            norm.insert("type".into(), json!("http"));
            norm.insert("url".into(), json!(url));
            if let Some(h) = sub.get(headers_key).and_then(|v| v.as_table()) {
                let mut hmap = Map::new();
                for (k, v) in h.iter() {
                    if let Some(s) = v.as_str() {
                        hmap.insert(k.to_string(), json!(s));
                    }
                }
                if !hmap.is_empty() {
                    norm.insert("headers".into(), Value::Object(hmap));
                }
            }
        } else if let Some(cmd) = sub.get("command").and_then(|v| v.as_str()) {
            norm.insert("type".into(), json!("stdio"));
            norm.insert("command".into(), json!(cmd));
            if let Some(args) = sub.get("args").and_then(|v| v.as_array()) {
                let arr: Vec<Value> = args
                    .iter()
                    .filter_map(|v| v.as_str())
                    .map(|s| json!(s))
                    .collect();
                norm.insert("args".into(), Value::Array(arr));
            }
            if let Some(env) = sub.get(env_key).and_then(|v| v.as_table()) {
                let mut emap = Map::new();
                for (k, v) in env.iter() {
                    if let Some(s) = v.as_str() {
                        emap.insert(k.to_string(), json!(s));
                    }
                }
                if !emap.is_empty() {
                    norm.insert("env".into(), Value::Object(emap));
                }
            }
        } else {
            continue;
        }
        out.push(McpServerEntry {
            id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            tags: Vec::new(),
            spec: Value::Object(norm),
            enabled: sub.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true),
            target_agents: Vec::new(),
        });
    }
    Ok(out)
}

/// Generic YAML array patch driver (preserves all non-matching entries such as ui-chat, ui-theme, llm-pi-ai).
fn apply_yaml_patch(
    before: &str,
    cap: &McpCapability,
    server_id: &str,
    spec: Option<&Value>,
) -> Result<String> {
    let mut seq: Vec<serde_yaml::Value> = if before.trim().is_empty() {
        Vec::new()
    } else {
        let parsed: serde_yaml::Value = serde_yaml::from_str(before)?;
        match parsed {
            serde_yaml::Value::Sequence(s) => s,
            serde_yaml::Value::Null => Vec::new(),
            _ => return Err(AppError::Invalid("Expected YAML array at root for yaml-patch driver".into())),
        }
    };

    let match_field = cap.match_field.as_deref().unwrap_or("name");
    let match_value = cap.match_value.as_deref().unwrap_or("@deepseek-ai/dsh-mcp-client");
    let id_prefix = cap.id_prefix.as_deref().unwrap_or("mcp-");
    let entry_id = format!("{id_prefix}{server_id}");

    let existing_idx = seq.iter().position(|item| {
        let is_kind = item
            .get(match_field)
            .and_then(serde_yaml::Value::as_str)
            == Some(match_value);
        let id_match = item.get("id").and_then(serde_yaml::Value::as_str) == Some(entry_id.as_str())
            || item
                .get("config")
                .and_then(|c| c.get("serverName"))
                .and_then(serde_yaml::Value::as_str)
                == Some(server_id);
        is_kind && id_match
    });

    match spec {
        Some(val) => {
            let obj = val
                .as_object()
                .ok_or_else(|| AppError::Invalid("MCP spec must be an object".into()))?;
            let transport = infer_transport(obj);
            let mut cfg = serde_yaml::Mapping::new();
            cfg.insert("serverName".into(), serde_yaml::Value::String(server_id.to_string()));
            cfg.insert(
                "transport".into(),
                serde_yaml::Value::String(if transport == "stdio" {
                    "stdio".into()
                } else {
                    "streamable-http".into()
                }),
            );
            if transport == "stdio" {
                if let Some(cmd) = obj.get("command").and_then(Value::as_str) {
                    cfg.insert("command".into(), serde_yaml::Value::String(cmd.to_string()));
                }
                if let Some(args) = obj.get("args") {
                    cfg.insert("args".into(), serde_yaml::to_value(args)?);
                }
                if let Some(cwd) = obj.get("cwd").and_then(Value::as_str) {
                    cfg.insert("cwd".into(), serde_yaml::Value::String(cwd.to_string()));
                }
                if let Some(env) = obj.get("env") {
                    cfg.insert("env".into(), serde_yaml::to_value(env)?);
                }
            } else {
                if let Some(url) = obj.get("url").and_then(Value::as_str) {
                    cfg.insert("url".into(), serde_yaml::Value::String(url.to_string()));
                }
                if let Some(headers) = obj.get("headers") {
                    cfg.insert("headers".into(), serde_yaml::to_value(headers)?);
                }
            }

            let mut entry = serde_yaml::Mapping::new();
            entry.insert("id".into(), serde_yaml::Value::String(entry_id));
            entry.insert(
                serde_yaml::Value::String(match_field.to_string()),
                serde_yaml::Value::String(match_value.to_string()),
            );
            entry.insert("config".into(), serde_yaml::Value::Mapping(cfg));

            let yaml_entry = serde_yaml::Value::Mapping(entry);
            if let Some(idx) = existing_idx {
                seq[idx] = yaml_entry;
            } else {
                seq.push(yaml_entry);
            }
        }
        None => {
            if let Some(idx) = existing_idx {
                seq.remove(idx);
            }
        }
    }

    Ok(serde_yaml::to_string(&seq)?)
}

fn read_yaml_patch(text: &str, cap: &McpCapability) -> Result<Vec<McpServerEntry>> {
    let parsed: serde_yaml::Value = serde_yaml::from_str(text)?;
    let Some(seq) = parsed.as_sequence() else {
        return Ok(Vec::new());
    };
    let match_field = cap.match_field.as_deref().unwrap_or("name");
    let match_value = cap.match_value.as_deref().unwrap_or("@deepseek-ai/dsh-mcp-client");
    let mut out = Vec::new();
    for item in seq {
        if item.get(match_field).and_then(serde_yaml::Value::as_str) != Some(match_value) {
            continue;
        }
        let Some(cfg) = item.get("config") else {
            continue;
        };
        let Some(id) = cfg.get("serverName").and_then(serde_yaml::Value::as_str) else {
            continue;
        };
        let mut json_cfg = serde_json::to_value(cfg)?;
        if let Some(map) = json_cfg.as_object_mut() {
            let t = map
                .remove("transport")
                .and_then(|v| v.as_str().map(String::from))
                .unwrap_or_else(|| "stdio".into());
            map.remove("serverName");
            map.insert(
                "type".into(),
                json!(if t == "streamable-http" { "http" } else { "stdio" }),
            );
        }
        out.push(McpServerEntry {
            id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            tags: Vec::new(),
            spec: json_cfg,
            enabled: item.get("disabled").and_then(serde_yaml::Value::as_bool) != Some(true),
            target_agents: Vec::new(),
        });
    }
    Ok(out)
}
