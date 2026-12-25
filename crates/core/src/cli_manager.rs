use crate::discovery::find_binary;
use crate::paths::HubPaths;
use crate::registry::load_registry;
use crate::{AppError, Result};
use serde::{Deserialize, Serialize};
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvKeyStatus {
    pub key: String,
    pub is_set: bool,
    pub preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliStatus {
    pub agent_id: String,
    pub display_name: String,
    pub binary: String,
    pub installed: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    pub install_cmd: Option<String>,
    pub update_cmd: Option<String>,
    pub env_keys: Vec<EnvKeyStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliActionResult {
    pub ok: bool,
    pub command: String,
    pub stdout: String,
    pub stderr: String,
    pub exit_code: Option<i32>,
}

/// Inspects all CLIs declared in the agent registry (zero hardcoded binary names).
pub fn list_cli_statuses(hub: &HubPaths) -> Result<Vec<CliStatus>> {
    let manifests = load_registry(hub)?;
    let mut out = Vec::new();
    for m in manifests {
        let Some(cli) = m.capabilities.cli else {
            continue;
        };
        let path = find_binary(&cli.binary);
        let installed = path.is_some();
        let version = if installed {
            probe_version(&cli.binary, &cli.version_args)
        } else {
            None
        };
        let env_keys = cli
            .env_keys
            .into_iter()
            .map(|k| match std::env::var(&k) {
                Ok(v) if !v.is_empty() => {
                    let len = v.chars().count();
                    let preview = if len <= 6 {
                        "*".repeat(len)
                    } else {
                        let tail: String = v.chars().skip(len - 4).collect();
                        format!("****{tail}")
                    };
                    EnvKeyStatus {
                        key: k,
                        is_set: true,
                        preview,
                    }
                }
                _ => EnvKeyStatus {
                    key: k,
                    is_set: false,
                    preview: String::new(),
                },
            })
            .collect();

        out.push(CliStatus {
            agent_id: m.id,
            display_name: m.display_name,
            binary: cli.binary,
            installed,
            path: path.map(|p| p.display().to_string()),
            version,
            install_cmd: cli.install_cmd,
            update_cmd: cli.update_cmd,
            env_keys,
        });
    }
    out.sort_by(|a, b| b.installed.cmp(&a.installed).then(a.agent_id.cmp(&b.agent_id)));
    Ok(out)
}

fn probe_version(binary: &str, args: &[String]) -> Option<String> {
    let args_to_use: Vec<&str> = if args.is_empty() {
        vec!["--version"]
    } else {
        args.iter().map(String::as_str).collect()
    };
    let mut cmd = Command::new(binary);
    cmd.args(&args_to_use);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let out = cmd.output().ok()?;
    let combined = if !out.stdout.is_empty() {
        String::from_utf8_lossy(&out.stdout).to_string()
    } else {
        String::from_utf8_lossy(&out.stderr).to_string()
    };
    combined
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(String::from)
}

/// Runs the manifest-declared install or update command for an agent CLI.
pub fn run_cli_action(hub: &HubPaths, agent_id: &str, action: &str) -> Result<CliActionResult> {
    let manifest = crate::registry::get_manifest(hub, agent_id)?;
    let cli = manifest
        .capabilities
        .cli
        .ok_or_else(|| AppError::Unsupported(format!("Agent '{agent_id}' has no CLI capability")))?;
    let cmd_str = match action {
        "install" => cli.install_cmd,
        "update" => cli.update_cmd,
        other => return Err(AppError::Invalid(format!("Unknown CLI action: {other}"))),
    }
    .ok_or_else(|| AppError::Unsupported(format!("Agent '{agent_id}' has no '{action}' command")))?;

    #[cfg(target_os = "windows")]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("cmd.exe");
        c.args(["/C", &cmd_str]).creation_flags(0x08000000);
        c
    };
    #[cfg(not(target_os = "windows"))]
    let mut cmd = {
        let mut c = Command::new("sh");
        c.args(["-c", &cmd_str]);
        c
    };

    let out = cmd
        .output()
        .map_err(|e| AppError::Command(format!("Failed to execute '{cmd_str}': {e}")))?;
    Ok(CliActionResult {
        ok: out.status.success(),
        command: cmd_str,
        stdout: String::from_utf8_lossy(&out.stdout).to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).to_string(),
        exit_code: out.status.code(),
    })
}
