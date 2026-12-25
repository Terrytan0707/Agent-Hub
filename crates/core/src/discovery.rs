use crate::config::{load_device_local, save_device_local, LocalAgentOverride};
use crate::paths::{default_home_dir, expand_path, HubPaths};
use crate::registry::{load_registry, AgentManifest};
use crate::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedAgent {
    pub manifest: AgentManifest,
    pub detected: bool,
    pub evidence: Vec<String>,
    /// True if enabled on this device (explicitly enabled, or auto-enabled when first detected & not archived).
    pub active: bool,
    pub archived: bool,
    pub auto_distribute_skills: bool,
    pub local_override: LocalAgentOverride,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnknownCandidate {
    pub id: String,
    pub dir: String,
    pub reasons: Vec<String>,
    pub suggested_manifest: AgentManifest,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectionReport {
    pub active: Vec<DetectedAgent>,
    pub available_templates: Vec<DetectedAgent>,
    pub uninstalled_ghosts: Vec<DetectedAgent>,
    pub unknown_candidates: Vec<UnknownCandidate>,
}

/// Resolves a binary on PATH using platform-native lookup without spawning noisy windows.
pub fn find_binary(name: &str) -> Option<PathBuf> {
    if std::env::var_os("AGENT_HUB_SKIP_PATH_SCAN").is_some() {
        return None;
    }
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let out = Command::new("where.exe")
            .arg(name)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        text.lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .map(PathBuf::from)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let out = Command::new("which").arg(name).output().ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        text.lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .map(PathBuf::from)
    }
}

pub fn check_manifest_presence(manifest: &AgentManifest) -> (bool, Vec<String>) {
    let mut evidence = Vec::new();
    for dir in &manifest.detect.dirs {
        let p = expand_path(dir);
        if p.is_dir() {
            evidence.push(format!("dir: {}", p.display()));
        }
    }
    for file in &manifest.detect.files {
        let p = expand_path(file);
        if p.is_file() {
            evidence.push(format!("file: {}", p.display()));
        }
    }
    // Skip expensive PATH subprocess lookup when a directory or config file already confirmed presence.
    if evidence.is_empty() {
        for bin in &manifest.detect.binaries {
            if let Some(found) = find_binary(bin) {
                evidence.push(format!("cli: {}", found.display()));
                break;
            }
        }
    }
    let detected = !evidence.is_empty();
    (detected, evidence)
}

/// Scans all manifests against the local machine, returning active agents, uninstalled ghosts,
/// hidden templates, and heuristic unknown candidates.
pub fn scan_agents(hub: &HubPaths) -> Result<DetectionReport> {
    let manifests = load_registry(hub)?;
    let mut local = load_device_local(hub)?;
    let mut active = Vec::new();
    let mut available_templates = Vec::new();
    let mut uninstalled_ghosts = Vec::new();
    let mut known_dirs: HashSet<PathBuf> = HashSet::new();

    for m in manifests {
        for d in &m.detect.dirs {
            known_dirs.insert(normalize_path(&expand_path(d)));
        }
        let (detected, evidence) = check_manifest_presence(&m);
        let entry = local.agents.get(&m.id).cloned();

        let (is_enabled, is_archived, auto_dist, override_cfg) = match entry {
            Some(ov) => (ov.enabled, ov.archived, ov.auto_distribute_skills, ov),
            None => {
                // First time seeing this agent: auto-enable only if physically detected.
                if detected {
                    let ov = LocalAgentOverride {
                        enabled: true,
                        archived: false,
                        auto_distribute_skills: true,
                        ..Default::default()
                    };
                    local.agents.insert(m.id.clone(), ov.clone());
                    (true, false, true, ov)
                } else {
                    (false, false, false, LocalAgentOverride::default())
                }
            }
        };

        let item = DetectedAgent {
            manifest: m,
            detected,
            evidence,
            active: is_enabled && !is_archived,
            archived: is_archived,
            auto_distribute_skills: auto_dist,
            local_override: override_cfg,
        };

        if item.active && item.detected {
            active.push(item);
        } else if item.active && !item.detected {
            // Previously enabled on this machine, now gone -> surface for one-click cleanup.
            uninstalled_ghosts.push(item);
        } else {
            available_templates.push(item);
        }
    }

    // Persist any newly auto-enabled detected agents.
    let _ = save_device_local(hub, &local);

    let unknown_candidates = scan_unknown_candidates(&known_dirs, &local.ignored_candidates);
    Ok(DetectionReport {
        active,
        available_templates,
        uninstalled_ghosts,
        unknown_candidates,
    })
}

fn normalize_path(p: &PathBuf) -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        PathBuf::from(p.display().to_string().to_ascii_lowercase())
    }
    #[cfg(not(target_os = "windows"))]
    {
        p.clone()
    }
}

/// Heuristic discovery for brand-new/unlisted AI agents in `~/` and `~/.config/`.
fn scan_unknown_candidates(
    known_dirs: &HashSet<PathBuf>,
    ignored: &[String],
) -> Vec<UnknownCandidate> {
    let mut candidates = Vec::new();
    let Ok(home) = default_home_dir() else {
        return candidates;
    };
    let ignored_set: HashSet<&str> = ignored.iter().map(String::as_str).collect();
    let mut roots = vec![home.clone()];
    let cfg_dir = home.join(".config");
    if cfg_dir.is_dir() {
        roots.push(cfg_dir);
    }

    let skip_names = [
        ".agent-hub",
        ".skillflow",
        ".agents",
        ".git",
        ".ssh",
        ".cache",
        ".cargo",
        ".rustup",
        ".npm",
        ".bun",
        ".local",
        ".dotnet",
        ".nuget",
        ".android",
        ".thumbnails",
        ".config",
    ];

    for root in roots {
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            // Only inspect dot-dirs in ~, or any dir inside ~/.config
            let is_home_root = root == home;
            if is_home_root && !name.starts_with('.') {
                continue;
            }
            if skip_names.contains(&name) {
                continue;
            }
            let norm = normalize_path(&path);
            if known_dirs.contains(&norm) {
                continue;
            }
            // Also skip if a known dir is a child/parent directly overlapping (e.g. ~/.gemini)
            if known_dirs.iter().any(|k| k.starts_with(&norm)) {
                continue;
            }

            let mut reasons = Vec::new();
            let mut skills_cap = None;
            let mut mcp_cap = None;
            let mut mem_cap = None;

            let skills_dir = path.join("skills");
            if skills_dir.is_dir() && has_skill_md(&skills_dir) {
                reasons.push("Contains skills/*/SKILL.md".into());
                skills_cap = Some(crate::registry::SkillsCapability {
                    scan_dirs: vec![skills_dir.display().to_string()],
                    push_dir: skills_dir.display().to_string(),
                });
            }
            for f in ["AGENTS.md", "CLAUDE.md", "GEMINI.md"] {
                let p = path.join(f);
                if p.is_file() {
                    reasons.push(format!("Contains {f}"));
                    mem_cap = Some(crate::registry::MemoryCapability {
                        main_file: p.display().to_string(),
                        rules_dir: path.join("rules").display().to_string(),
                    });
                    break;
                }
            }
            for f in ["mcp.json", "mcp_config.json", "mcp-config.json"] {
                let p = path.join(f);
                if p.is_file() {
                    reasons.push(format!("Contains {f}"));
                    mcp_cap = Some(crate::registry::McpCapability {
                        driver: "json-map".into(),
                        path: p.display().to_string(),
                        root_key: Some("mcpServers".into()),
                        schema_preset: Some("standard".into()),
                        ..Default::default()
                    });
                    break;
                }
            }

            if reasons.is_empty() {
                continue;
            }
            let slug: String = name
                .trim_start_matches('.')
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
                .collect();
            let id = slug.trim_matches('-').to_string();
            if id.is_empty() || ignored_set.contains(id.as_str()) {
                continue;
            }

            let manifest = AgentManifest {
                id: id.clone(),
                display_name: name.trim_start_matches('.').to_string(),
                vendor: "Discovered".into(),
                description: format!("Auto-discovered from {}", path.display()),
                homepage: String::new(),
                detect: crate::registry::DetectRules {
                    dirs: vec![path.display().to_string()],
                    ..Default::default()
                },
                capabilities: crate::registry::AgentCapabilities {
                    skills: skills_cap,
                    mcp: mcp_cap,
                    memory: mem_cap,
                    ..Default::default()
                },
                is_custom: true,
            };
            candidates.push(UnknownCandidate {
                id,
                dir: path.display().to_string(),
                reasons,
                suggested_manifest: manifest,
            });
        }
    }
    candidates
}

fn has_skill_md(skills_dir: &PathBuf) -> bool {
    let Ok(entries) = fs::read_dir(skills_dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() && p.join("SKILL.md").is_file() {
            return true;
        }
    }
    false
}

/// Returns active & enabled agent manifests in <1ms from persisted device_local.json,
/// falling back to a full scan only when no agents have been recorded yet.
pub fn active_manifests(hub: &HubPaths) -> Result<Vec<(AgentManifest, LocalAgentOverride)>> {
    let local = load_device_local(hub)?;
    if local.agents.is_empty() {
        let report = scan_agents(hub)?;
        return Ok(report
            .active
            .into_iter()
            .map(|a| (a.manifest, a.local_override))
            .collect());
    }
    let manifests = load_registry(hub)?;
    let mut out = Vec::new();
    for m in manifests {
        if let Some(ov) = local.agents.get(&m.id) {
            if ov.enabled && !ov.archived {
                out.push((m, ov.clone()));
            }
        }
    }
    Ok(out)
}
