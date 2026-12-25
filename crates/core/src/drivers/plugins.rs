use crate::config::load_device_local;
use crate::discovery::active_manifests;
use crate::drivers::{backup_and_write, read_text_or_empty};
use crate::paths::{copy_dir_recursive, expand_path, HubPaths};
use crate::registry::{get_manifest, PluginsCapability};
use crate::{AppError, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginEntry {
    pub id: String,
    pub name: String,
    pub agent_id: String,
    pub driver: String,
    pub path: String,
    pub enabled: bool,
}

fn resolve_plugins_path(hub: &HubPaths, agent_id: &str) -> Result<(PluginsCapability, PathBuf)> {
    let manifest = get_manifest(hub, agent_id)?;
    let cap = manifest
        .capabilities
        .plugins
        .ok_or_else(|| AppError::Unsupported(format!("Agent '{agent_id}' has no plugins capability")))?;
    let local = load_device_local(hub)?;
    let p = local
        .agents
        .get(agent_id)
        .and_then(|o| o.plugins_path.as_deref())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&cap.path);
    let target = expand_path(p);
    Ok((cap, target))
}

pub fn list_plugins(hub: &HubPaths) -> Result<Vec<PluginEntry>> {
    let active = active_manifests(hub)?;
    let mut out = Vec::new();
    for (manifest, _) in active {
        let Some(cap) = manifest.capabilities.plugins else {
            continue;
        };
        let Ok((_, target)) = resolve_plugins_path(hub, &manifest.id) else {
            continue;
        };
        match cap.driver.as_str() {
            "dir-list" => {
                if !target.is_dir() {
                    continue;
                }
                for entry in fs::read_dir(&target).into_iter().flatten().flatten() {
                    let p = entry.path();
                    if !p.is_dir() {
                        continue;
                    }
                    let raw_name = entry.file_name().to_string_lossy().to_string();
                    let disabled = raw_name.ends_with(".disabled");
                    let id = raw_name.trim_end_matches(".disabled").to_string();
                    out.push(PluginEntry {
                        id: id.clone(),
                        name: id,
                        agent_id: manifest.id.clone(),
                        driver: "dir-list".into(),
                        path: p.display().to_string(),
                        enabled: !disabled,
                    });
                }
            }
            "yaml-patch" => {
                let text = read_text_or_empty(&target)?;
                if text.trim().is_empty() {
                    continue;
                }
                let Ok(serde_yaml::Value::Sequence(seq)) = serde_yaml::from_str::<serde_yaml::Value>(&text) else {
                    continue;
                };
                let mf = cap.match_field.as_deref().unwrap_or("name");
                for item in seq {
                    let name = item.get(mf).and_then(serde_yaml::Value::as_str).unwrap_or("");
                    if name.is_empty() || cap.exclude_values.iter().any(|x| x == name) {
                        continue;
                    }
                    let id = item
                        .get("id")
                        .and_then(serde_yaml::Value::as_str)
                        .unwrap_or(name)
                        .to_string();
                    let disabled = item
                        .get("disabled")
                        .and_then(serde_yaml::Value::as_bool)
                        .unwrap_or(false);
                    out.push(PluginEntry {
                        id,
                        name: name.to_string(),
                        agent_id: manifest.id.clone(),
                        driver: "yaml-patch".into(),
                        path: target.display().to_string(),
                        enabled: !disabled,
                    });
                }
            }
            "json-list" => {
                let text = read_text_or_empty(&target)?;
                if text.trim().is_empty() {
                    continue;
                }
                let Ok(doc) = json5::from_str::<serde_json::Value>(&text) else {
                    continue;
                };
                let key = cap.root_key.as_deref().unwrap_or("plugins");
                if let Some(arr) = doc.get(key).and_then(serde_json::Value::as_array) {
                    for item in arr {
                        let name = item
                            .as_str()
                            .or_else(|| item.get("name").and_then(serde_json::Value::as_str))
                            .unwrap_or("")
                            .to_string();
                        if !name.is_empty() {
                            out.push(PluginEntry {
                                id: name.clone(),
                                name,
                                agent_id: manifest.id.clone(),
                                driver: "json-list".into(),
                                path: target.display().to_string(),
                                enabled: item
                                    .get("enabled")
                                    .and_then(serde_json::Value::as_bool)
                                    .unwrap_or(true),
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out.sort_by(|a, b| a.agent_id.cmp(&b.agent_id).then(a.id.cmp(&b.id)));
    Ok(out)
}

pub fn toggle_plugin(hub: &HubPaths, agent_id: &str, plugin_id: &str, enabled: bool) -> Result<()> {
    let (cap, target) = resolve_plugins_path(hub, agent_id)?;
    match cap.driver.as_str() {
        "dir-list" => {
            let active_dir = target.join(plugin_id);
            let disabled_dir = target.join(format!("{plugin_id}.disabled"));
            if enabled && disabled_dir.exists() {
                fs::rename(&disabled_dir, &active_dir).map_err(|e| AppError::io(&active_dir, e))?;
            } else if !enabled && active_dir.exists() {
                fs::rename(&active_dir, &disabled_dir).map_err(|e| AppError::io(&disabled_dir, e))?;
            }
            Ok(())
        }
        "yaml-patch" => {
            let before = read_text_or_empty(&target)?;
            let mut doc: serde_yaml::Value = serde_yaml::from_str(&before)?;
            let seq = doc
                .as_sequence_mut()
                .ok_or_else(|| AppError::Invalid("Expected YAML array".into()))?;
            let mf = cap.match_field.as_deref().unwrap_or("name");
            let found = seq.iter_mut().find(|item| {
                item.get("id").and_then(serde_yaml::Value::as_str) == Some(plugin_id)
                    || item.get(mf).and_then(serde_yaml::Value::as_str) == Some(plugin_id)
            });
            let Some(item) = found else {
                return Err(AppError::NotFound(format!("Plugin '{plugin_id}' not found in {}", target.display())));
            };
            if let Some(map) = item.as_mapping_mut() {
                if enabled {
                    map.remove("disabled");
                } else {
                    map.insert("disabled".into(), serde_yaml::Value::Bool(true));
                }
            }
            let after = serde_yaml::to_string(&doc)?;
            backup_and_write(hub, &target, &after, &format!("Toggle plugin '{plugin_id}'"))?;
            Ok(())
        }
        other => Err(AppError::Unsupported(format!("Toggle not supported for plugin driver '{other}'"))),
    }
}

pub fn install_plugin_from_dir(hub: &HubPaths, agent_id: &str, src_dir: &Path) -> Result<String> {
    if !src_dir.is_dir() {
        return Err(AppError::Invalid(format!("Plugin folder does not exist: {}", src_dir.display())));
    }
    let (cap, target) = resolve_plugins_path(hub, agent_id)?;
    if cap.driver != "dir-list" {
        return Err(AppError::Unsupported(format!(
            "Folder install requires 'dir-list' plugin driver (agent '{agent_id}' uses '{}')",
            cap.driver
        )));
    }
    let name = src_dir
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| AppError::Invalid("Invalid plugin folder name".into()))?
        .to_string();
    let dst = target.join(&name);
    if dst.exists() {
        fs::remove_dir_all(&dst).map_err(|e| AppError::io(&dst, e))?;
    }
    copy_dir_recursive(src_dir, &dst)?;
    Ok(dst.display().to_string())
}

pub fn uninstall_plugin(hub: &HubPaths, agent_id: &str, plugin_id: &str) -> Result<()> {
    let (cap, target) = resolve_plugins_path(hub, agent_id)?;
    match cap.driver.as_str() {
        "dir-list" => {
            for candidate in [target.join(plugin_id), target.join(format!("{plugin_id}.disabled"))] {
                if candidate.is_dir() {
                    fs::remove_dir_all(&candidate).map_err(|e| AppError::io(&candidate, e))?;
                }
            }
            Ok(())
        }
        "yaml-patch" => {
            let before = read_text_or_empty(&target)?;
            let mut seq: Vec<serde_yaml::Value> = serde_yaml::from_str(&before)?;
            let mf = cap.match_field.as_deref().unwrap_or("name");
            seq.retain(|item| {
                item.get("id").and_then(serde_yaml::Value::as_str) != Some(plugin_id)
                    && item.get(mf).and_then(serde_yaml::Value::as_str) != Some(plugin_id)
            });
            let after = serde_yaml::to_string(&seq)?;
            backup_and_write(hub, &target, &after, &format!("Uninstall plugin '{plugin_id}'"))?;
            Ok(())
        }
        other => Err(AppError::Unsupported(format!("Uninstall not supported for driver '{other}'"))),
    }
}
