use crate::config::load_device_local;
use crate::discovery::active_manifests;
use crate::drivers::{backup_and_write, build_diff, read_text_or_empty, DiffPreview};
use crate::paths::{atomic_write, expand_path, read_json_or_default, write_json_atomic, HubPaths};
use crate::registry::{get_manifest, HooksCapability};
use crate::{AppError, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookEntry {
    pub id: String,
    pub name: String,
    pub event: String,
    #[serde(default)]
    pub matcher: String,
    pub command: String,
    #[serde(default)]
    pub command_windows: Option<String>,
    #[serde(default)]
    pub status_message: Option<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredExternalHook {
    pub id: String,
    pub name: String,
    pub event: String,
    pub matcher: String,
    pub command: String,
    pub command_windows: Option<String>,
    pub status_message: Option<String>,
    pub timeout_secs: Option<u64>,
    pub agent_id: String,
    pub source_label: String,
    pub source_path: String,
    pub in_hub: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookMatrixRow {
    pub entry: HookEntry,
    /// agent_id -> "synced" | "missing" | "disabled"
    pub agent_status: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchResult {
    pub applied: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct HooksCatalog {
    hooks: BTreeMap<String, HookEntry>,
}

pub fn list_hooks(hub: &HubPaths) -> Result<Vec<HookEntry>> {
    let cat: HooksCatalog = read_json_or_default(&hub.hooks_file())?;
    Ok(cat.hooks.into_values().collect())
}

pub fn upsert_hook(hub: &HubPaths, entry: HookEntry) -> Result<HookEntry> {
    if entry.id.trim().is_empty() || entry.event.trim().is_empty() || entry.command.trim().is_empty() {
        return Err(AppError::Invalid("Hook requires non-empty id, event, and command".into()));
    }
    let mut entry = entry;
    entry.id = entry.id.trim().to_string();
    let mut cat: HooksCatalog = read_json_or_default(&hub.hooks_file())?;
    cat.hooks.insert(entry.id.clone(), entry.clone());
    write_json_atomic(&hub.hooks_file(), &cat)?;
    Ok(entry)
}

pub fn delete_hook(hub: &HubPaths, id: &str) -> Result<bool> {
    let mut cat: HooksCatalog = read_json_or_default(&hub.hooks_file())?;
    let removed = cat.hooks.remove(id.trim()).is_some();
    if removed {
        write_json_atomic(&hub.hooks_file(), &cat)?;
    }
    Ok(removed)
}

fn resolve_hooks_target(hub: &HubPaths, agent_id: &str) -> Result<(HooksCapability, PathBuf)> {
    let manifest = get_manifest(hub, agent_id)?;
    let cap = manifest
        .capabilities
        .hooks
        .ok_or_else(|| AppError::Unsupported(format!("Agent '{agent_id}' does not declare hooks support")))?;
    let local = load_device_local(hub)?;
    let p = local
        .agents
        .get(agent_id)
        .and_then(|o| o.hooks_path.as_deref())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&cap.path);
    let target = expand_path(p);
    Ok((cap, target))
}

fn slug(s: &str) -> String {
    let out: String = s
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    out.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
}

/// Scans all active agents' global hooks configs AND declared plugin directories (`scanPaths`) for hooks.json.
pub fn scan_external_hooks(hub: &HubPaths) -> Result<Vec<DiscoveredExternalHook>> {
    let active = active_manifests(hub)?;
    let hub_hooks = list_hooks(hub)?;
    let hub_sigs: BTreeSet<String> = hub_hooks
        .iter()
        .map(|h| format!("{}|{}|{}", h.event, h.matcher, h.command.trim()))
        .collect();
    let mut found = Vec::new();
    let mut seen_keys = BTreeSet::new();

    for (manifest, ov) in active {
        let Some(cap) = manifest.capabilities.hooks else {
            continue;
        };
        let mut scan_targets: Vec<PathBuf> = Vec::new();
        let main_path = ov
            .hooks_path
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&cap.path);
        scan_targets.push(expand_path(main_path));
        for sp in &cap.scan_paths {
            let p = expand_path(sp);
            if !scan_targets.contains(&p) {
                scan_targets.push(p);
            }
        }

        for target in scan_targets {
            if !target.exists() {
                continue;
            }
            if target.is_dir() {
                if cap.driver == "dir-list" {
                    for entry in fs::read_dir(&target).into_iter().flatten().flatten() {
                        let p = entry.path();
                        if !p.is_file() {
                            continue;
                        }
                        let name = entry.file_name().to_string_lossy().to_string();
                        let cmd = fs::read_to_string(&p).unwrap_or_default();
                        let id = slug(&format!("{}-{}", manifest.id, name));
                        let sig = format!("script||{cmd}");
                        let key = format!("{}|{}", manifest.id, p.display());
                        if !seen_keys.insert(key) {
                            continue;
                        }
                        found.push(DiscoveredExternalHook {
                            id,
                            name,
                            event: "Script".into(),
                            matcher: String::new(),
                            command: cmd,
                            command_windows: None,
                            status_message: None,
                            timeout_secs: None,
                            agent_id: manifest.id.clone(),
                            source_label: "脚本目录".into(),
                            source_path: p.display().to_string(),
                            in_hub: hub_sigs.contains(&sig),
                        });
                    }
                } else {
                    // Walk plugin/cache dirs for hooks.json
                    for entry in walkdir::WalkDir::new(&target).max_depth(6).follow_links(false) {
                        let Ok(entry) = entry else { continue };
                        if entry.file_type().is_file() && entry.file_name() == "hooks.json" {
                            parse_json_hooks_file(
                                entry.path(),
                                &manifest.id,
                                cap.root_key.as_deref().unwrap_or("hooks"),
                                &hub_sigs,
                                &mut seen_keys,
                                &mut found,
                            );
                        }
                    }
                }
            } else if target.is_file() {
                match cap.driver.as_str() {
                    "json-map" => parse_json_hooks_file(
                        &target,
                        &manifest.id,
                        cap.root_key.as_deref().unwrap_or("hooks"),
                        &hub_sigs,
                        &mut seen_keys,
                        &mut found,
                    ),
                    "yaml-patch" => parse_yaml_hooks_file(
                        &target,
                        &manifest.id,
                        cap.match_field.as_deref().unwrap_or("name"),
                        cap.match_value.as_deref().unwrap_or("@deepseek-ai/dsh-hooks"),
                        &hub_sigs,
                        &mut seen_keys,
                        &mut found,
                    ),
                    _ => {}
                }
            }
        }
    }
    found.sort_by(|a, b| a.agent_id.cmp(&b.agent_id).then(a.event.cmp(&b.event)).then(a.id.cmp(&b.id)));
    Ok(found)
}

fn parse_json_hooks_file(
    path: &Path,
    agent_id: &str,
    root_key: &str,
    hub_sigs: &BTreeSet<String>,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<DiscoveredExternalHook>,
) {
    let Ok(text) = fs::read_to_string(path) else { return };
    if text.trim().is_empty() {
        return;
    }
    let Ok(doc) = json5::from_str::<Value>(&text) else { return };
    let Some(hooks_map) = doc.get(root_key).and_then(Value::as_object) else { return };

    let source_label = path
        .parent()
        .and_then(|p| {
            if p.file_name().and_then(|n| n.to_str()) == Some("hooks") {
                p.parent().and_then(|pp| pp.parent()).and_then(|ppp| ppp.file_name())
            } else {
                p.file_name()
            }
        })
        .and_then(|n| n.to_str())
        .unwrap_or("global")
        .to_string();

    for (event, entries) in hooks_map {
        let Some(arr) = entries.as_array() else { continue };
        for (grp_idx, grp) in arr.iter().enumerate() {
            let matcher = grp.get("matcher").and_then(Value::as_str).unwrap_or("").to_string();
            let inner = grp.get("hooks").and_then(Value::as_array);
            if let Some(list) = inner {
                for (item_idx, h) in list.iter().enumerate() {
                    let cmd = h.get("command").and_then(Value::as_str).unwrap_or("").trim().to_string();
                    if cmd.is_empty() {
                        continue;
                    }
                    let cmd_win = h.get("commandWindows").and_then(Value::as_str).map(String::from);
                    let status_msg = h.get("statusMessage").and_then(Value::as_str).map(String::from);
                    let timeout = h.get("timeout").and_then(Value::as_u64);
                    let dedup = format!("{agent_id}|{event}|{matcher}|{cmd}");
                    if !seen.insert(dedup) {
                        continue;
                    }
                    let sig = format!("{event}|{matcher}|{cmd}");
                    let short_id = match grp.get("_managedBy").and_then(Value::as_str) {
                        Some(m) if m.starts_with("agent-hub:") => m.trim_start_matches("agent-hub:").to_string(),
                        _ => slug(&format!("{source_label}-{event}-{grp_idx}-{item_idx}")),
                    };
                    let name = status_msg
                        .clone()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| format!("{source_label} · {event}"));
                    out.push(DiscoveredExternalHook {
                        id: short_id,
                        name,
                        event: event.clone(),
                        matcher: matcher.clone(),
                        command: cmd,
                        command_windows: cmd_win,
                        status_message: status_msg,
                        timeout_secs: timeout,
                        agent_id: agent_id.to_string(),
                        source_label: source_label.clone(),
                        source_path: path.display().to_string(),
                        in_hub: hub_sigs.contains(&sig),
                    });
                }
            }
        }
    }
}

fn parse_yaml_hooks_file(
    path: &PathBuf,
    agent_id: &str,
    match_field: &str,
    match_value: &str,
    hub_sigs: &BTreeSet<String>,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<DiscoveredExternalHook>,
) {
    let Ok(text) = fs::read_to_string(path) else { return };
    let Ok(serde_yaml::Value::Sequence(seq)) = serde_yaml::from_str::<serde_yaml::Value>(&text) else { return };
    for item in seq {
        if item.get(match_field).and_then(serde_yaml::Value::as_str) != Some(match_value) {
            continue;
        }
        let Some(cfg) = item.get("config") else { continue };
        let event = cfg.get("event").and_then(serde_yaml::Value::as_str).unwrap_or("").to_string();
        let command = cfg.get("command").and_then(serde_yaml::Value::as_str).unwrap_or("").to_string();
        if event.is_empty() || command.is_empty() {
            continue;
        }
        let matcher = cfg.get("matcher").and_then(serde_yaml::Value::as_str).unwrap_or("").to_string();
        let dedup = format!("{agent_id}|{event}|{matcher}|{command}");
        if !seen.insert(dedup) {
            continue;
        }
        let id = item
            .get("id")
            .and_then(serde_yaml::Value::as_str)
            .unwrap_or("hook")
            .trim_start_matches("hook-")
            .to_string();
        let sig = format!("{event}|{matcher}|{}", command.trim());
        out.push(DiscoveredExternalHook {
            id: id.clone(),
            name: id,
            event,
            matcher,
            command,
            command_windows: None,
            status_message: None,
            timeout_secs: cfg.get("timeoutSecs").and_then(serde_yaml::Value::as_u64),
            agent_id: agent_id.to_string(),
            source_label: "cordis".into(),
            source_path: path.display().to_string(),
            in_hub: hub_sigs.contains(&sig),
        });
    }
}

pub fn adopt_hook(hub: &HubPaths, item: DiscoveredExternalHook) -> Result<HookEntry> {
    let entry = HookEntry {
        id: if item.id.trim().is_empty() { slug(&format!("{}-{}", item.agent_id, item.event)) } else { item.id },
        name: if item.name.trim().is_empty() { item.event.clone() } else { item.name },
        event: item.event,
        matcher: item.matcher,
        command: item.command,
        command_windows: item.command_windows,
        status_message: item.status_message,
        description: format!("采集自 {}", item.source_label),
        enabled: true,
        timeout_secs: item.timeout_secs,
    };
    upsert_hook(hub, entry)
}

pub fn adopt_all_hooks(hub: &HubPaths) -> Result<usize> {
    let discovered = scan_external_hooks(hub)?;
    let mut count = 0usize;
    for item in discovered {
        if !item.in_hub {
            adopt_hook(hub, item)?;
            count += 1;
        }
    }
    Ok(count)
}

pub fn list_hooks_matrix(hub: &HubPaths) -> Result<Vec<HookMatrixRow>> {
    let hooks = list_hooks(hub)?;
    let active = active_manifests(hub)?;
    let discovered = scan_external_hooks(hub).unwrap_or_default();
    let sigs_by_agent: BTreeMap<String, BTreeSet<String>> = {
        let mut m: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for d in discovered {
            m.entry(d.agent_id)
                .or_default()
                .insert(format!("{}|{}|{}", d.event, d.matcher, d.command.trim()));
        }
        m
    };

    let mut rows = Vec::new();
    for entry in hooks {
        let sig = format!("{}|{}|{}", entry.event, entry.matcher, entry.command.trim());
        let mut agent_status = BTreeMap::new();
        for (manifest, _) in &active {
            if manifest.capabilities.hooks.is_none() {
                continue;
            }
            let present = sigs_by_agent
                .get(&manifest.id)
                .is_some_and(|s| s.contains(&sig));
            agent_status.insert(
                manifest.id.clone(),
                if present { "synced".into() } else { "missing".into() },
            );
        }
        rows.push(HookMatrixRow { entry, agent_status });
    }
    Ok(rows)
}

pub fn distribute_all_hooks(hub: &HubPaths) -> Result<BatchResult> {
    let hooks = list_hooks(hub)?;
    let active = active_manifests(hub)?;
    let mut applied = 0usize;
    let mut skipped = 0usize;
    let mut errors = Vec::new();
    for h in &hooks {
        if !h.enabled {
            skipped += 1;
            continue;
        }
        for (manifest, _) in &active {
            if manifest.capabilities.hooks.is_none() {
                continue;
            }
            match apply_hook_change(hub, &manifest.id, &h.id, Some(h)) {
                Ok((diff, _)) => {
                    if diff.has_changes {
                        applied += 1;
                    } else {
                        skipped += 1;
                    }
                }
                Err(e) => errors.push(format!("{} -> {}: {e}", h.id, manifest.id)),
            }
        }
    }
    Ok(BatchResult { applied, skipped, errors })
}

pub fn preview_hook_change(
    hub: &HubPaths,
    agent_id: &str,
    hook_id: &str,
    hook: Option<&HookEntry>,
) -> Result<DiffPreview> {
    let (cap, target) = resolve_hooks_target(hub, agent_id)?;
    let before = read_text_or_empty(&target)?;
    let after = match cap.driver.as_str() {
        "json-map" => apply_json_hook(&before, &cap, hook_id, hook)?,
        "yaml-patch" => apply_yaml_hook(&before, &cap, hook_id, hook)?,
        "dir-list" => {
            let script_path = target.join(format!("{hook_id}.sh"));
            let before_s = read_text_or_empty(&script_path)?;
            let after_s = hook.map(|h| h.command.clone()).unwrap_or_default();
            return Ok(build_diff(agent_id, &script_path, &before_s, &after_s));
        }
        other => return Err(AppError::Unsupported(format!("Unknown hooks driver: {other}"))),
    };
    Ok(build_diff(agent_id, &target, &before, &after))
}

pub fn apply_hook_change(
    hub: &HubPaths,
    agent_id: &str,
    hook_id: &str,
    hook: Option<&HookEntry>,
) -> Result<(DiffPreview, Option<String>)> {
    let (cap, target) = resolve_hooks_target(hub, agent_id)?;
    if cap.driver == "dir-list" {
        fs::create_dir_all(&target).map_err(|e| AppError::io(&target, e))?;
        let script_path = target.join(format!("{hook_id}.sh"));
        let diff = preview_hook_change(hub, agent_id, hook_id, hook)?;
        match hook {
            Some(h) => atomic_write(&script_path, h.command.as_bytes())?,
            None if script_path.exists() => fs::remove_file(&script_path).map_err(|e| AppError::io(&script_path, e))?,
            None => {}
        }
        return Ok((diff, None));
    }
    let diff = preview_hook_change(hub, agent_id, hook_id, hook)?;
    if !diff.has_changes {
        return Ok((diff, None));
    }
    let backup_id = backup_and_write(
        hub,
        &PathBuf::from(&diff.target_path),
        &diff.after,
        &format!("Hook '{}' on '{}'", hook_id, agent_id),
    )?;
    Ok((diff, Some(backup_id)))
}

fn apply_json_hook(
    before: &str,
    cap: &HooksCapability,
    hook_id: &str,
    hook: Option<&HookEntry>,
) -> Result<String> {
    let mut doc: Value = if before.trim().is_empty() {
        json!({})
    } else {
        json5::from_str(before)
            .map_err(|e| AppError::Invalid(format!("Invalid JSON hooks config: {e}")))?
    };
    let root_key = cap.root_key.as_deref().unwrap_or("hooks");
    if !doc.is_object() {
        doc = json!({});
    }
    let root_obj = doc.as_object_mut().unwrap();
    let hooks_obj = root_obj
        .entry(root_key.to_string())
        .or_insert_with(|| json!({}));
    if !hooks_obj.is_object() {
        *hooks_obj = json!({});
    }
    let hooks_map = hooks_obj.as_object_mut().unwrap();

    let managed_marker = format!("agent-hub:{hook_id}");
    let keys: Vec<String> = hooks_map.keys().cloned().collect();
    for ev in keys {
        if let Some(arr) = hooks_map.get_mut(&ev).and_then(Value::as_array_mut) {
            arr.retain(|item| {
                item.get("_managedBy").and_then(Value::as_str) != Some(managed_marker.as_str())
            });
            if arr.is_empty() {
                hooks_map.remove(&ev);
            }
        }
    }

    if let Some(h) = hook.filter(|h| h.enabled) {
        let mut entry = serde_json::Map::new();
        entry.insert("_managedBy".into(), json!(managed_marker));
        if !h.matcher.trim().is_empty() {
            entry.insert("matcher".into(), json!(h.matcher));
        }
        let mut cmd_obj = serde_json::Map::new();
        cmd_obj.insert("type".into(), json!("command"));
        cmd_obj.insert("command".into(), json!(h.command));
        if let Some(cw) = &h.command_windows {
            if !cw.trim().is_empty() {
                cmd_obj.insert("commandWindows".into(), json!(cw));
            }
        }
        if let Some(sm) = &h.status_message {
            if !sm.trim().is_empty() {
                cmd_obj.insert("statusMessage".into(), json!(sm));
            }
        }
        if let Some(t) = h.timeout_secs {
            cmd_obj.insert("timeout".into(), json!(t));
        }
        entry.insert("hooks".into(), json!([Value::Object(cmd_obj)]));
        let arr = hooks_map
            .entry(h.event.clone())
            .or_insert_with(|| json!([]));
        if let Some(list) = arr.as_array_mut() {
            list.push(Value::Object(entry));
        }
    }

    Ok(serde_json::to_string_pretty(&doc)? + "\n")
}

fn apply_yaml_hook(
    before: &str,
    cap: &HooksCapability,
    hook_id: &str,
    hook: Option<&HookEntry>,
) -> Result<String> {
    let mut seq: Vec<serde_yaml::Value> = if before.trim().is_empty() {
        Vec::new()
    } else {
        match serde_yaml::from_str::<serde_yaml::Value>(before)? {
            serde_yaml::Value::Sequence(s) => s,
            serde_yaml::Value::Null => Vec::new(),
            _ => return Err(AppError::Invalid("Expected YAML array for yaml-patch hooks".into())),
        }
    };
    let mf = cap.match_field.as_deref().unwrap_or("name");
    let mv = cap.match_value.as_deref().unwrap_or("@deepseek-ai/dsh-hooks");
    let entry_id = format!("hook-{hook_id}");
    seq.retain(|item| item.get("id").and_then(serde_yaml::Value::as_str) != Some(entry_id.as_str()));

    if let Some(h) = hook.filter(|h| h.enabled) {
        let mut cfg = serde_yaml::Mapping::new();
        cfg.insert("event".into(), serde_yaml::Value::String(h.event.clone()));
        if !h.matcher.trim().is_empty() {
            cfg.insert("matcher".into(), serde_yaml::Value::String(h.matcher.clone()));
        }
        cfg.insert("command".into(), serde_yaml::Value::String(h.command.clone()));
        if let Some(t) = h.timeout_secs {
            cfg.insert("timeoutSecs".into(), serde_yaml::Value::Number(t.into()));
        }
        let mut entry = serde_yaml::Mapping::new();
        entry.insert("id".into(), serde_yaml::Value::String(entry_id));
        entry.insert(
            serde_yaml::Value::String(mf.to_string()),
            serde_yaml::Value::String(mv.to_string()),
        );
        entry.insert("config".into(), serde_yaml::Value::Mapping(cfg));
        seq.push(serde_yaml::Value::Mapping(entry));
    }

    Ok(serde_yaml::to_string(&seq)?)
}
