use crate::config::{load_device_local, ProxySettings};
use crate::paths::HubPaths;
use crate::{AppError, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Built-in default update source (GitHub `owner/repo`, GitHub URL, or `latest.json` manifest URL).
/// Set this once the public release repository is created so all users auto-check out of the box.
pub const DEFAULT_UPDATE_SOURCE: &str = "Terrytan0707/Agent-Hub";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_notes: String,
    pub published_at: String,
    pub asset_name: String,
    pub download_url: String,
    pub asset_size: u64,
    pub sha256: Option<String>,
    pub release_page_url: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub bytes_per_second: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateEndpoint {
    GitHubRepo { owner: String, repo: String },
    ManifestUrl(String),
}

pub fn effective_update_source(configured: &str) -> String {
    let trimmed = configured.trim();
    if !trimmed.is_empty() {
        trimmed.to_string()
    } else {
        DEFAULT_UPDATE_SOURCE.to_string()
    }
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let s = raw.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+']).next()?.trim();
    if core.is_empty() {
        return None;
    }
    let parts: Vec<&str> = core.split('.').collect();
    match parts.len() {
        2 => {
            let maj = parts[0].parse().ok()?;
            let min = parts[1].parse().ok()?;
            Some((maj, min, 0))
        }
        3 => {
            let maj = parts[0].parse().ok()?;
            let min = parts[1].parse().ok()?;
            let pat = parts[2].parse().ok()?;
            Some((maj, min, pat))
        }
        _ => None,
    }
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(cur), Some(cand)) => cand > cur,
        _ => false,
    }
}

pub fn normalize_update_endpoint(raw: &str) -> Result<UpdateEndpoint> {
    let s = raw.trim();
    if s.is_empty() {
        return Err(AppError::Invalid("未配置更新仓库地址".into()));
    }
    if s.starts_with("https://") || s.starts_with("http://") {
        let lower = s.to_ascii_lowercase();
        if let Some(rest) = s
            .strip_prefix("https://github.com/")
            .or_else(|| s.strip_prefix("http://github.com/"))
        {
            let clean = rest
                .trim_end_matches('/')
                .trim_end_matches(".git");
            let parts: Vec<&str> = clean.split('/').filter(|p| !p.is_empty()).collect();
            if parts.len() == 2 && !lower.ends_with(".json") {
                return Ok(UpdateEndpoint::GitHubRepo {
                    owner: parts[0].to_string(),
                    repo: parts[1].to_string(),
                });
            }
        }
        return Ok(UpdateEndpoint::ManifestUrl(s.to_string()));
    }
    let clean = s.trim_matches('/').trim_end_matches(".git");
    let parts: Vec<&str> = clean.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() == 2
        && parts
            .iter()
            .all(|p| p.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')))
    {
        return Ok(UpdateEndpoint::GitHubRepo {
            owner: parts[0].to_string(),
            repo: parts[1].to_string(),
        });
    }
    Err(AppError::Invalid(
        "更新源格式无效，请输入 owner/repo、GitHub 仓库地址或 latest.json 地址".into(),
    ))
}

pub fn extract_sha256_from_text(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    for needle in ["sha-256", "sha256"] {
        let mut search_from = 0usize;
        while let Some(rel_idx) = lower[search_from..].find(needle) {
            let start = search_from + rel_idx + needle.len();
            let window_end = (start + 120).min(text.len());
            let slice = &text[start..window_end];
            // Scan for a contiguous 64-hex-character run bounded by non-hex characters
            let bytes = slice.as_bytes();
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i].is_ascii_hexdigit() {
                    let j_start = i;
                    while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
                        i += 1;
                    }
                    if i - j_start == 64 {
                        return Some(slice[j_start..i].to_ascii_lowercase());
                    }
                } else {
                    i += 1;
                }
            }
            search_from = start;
        }
    }
    None
}

pub fn parse_github_release_json(
    current_version: &str,
    source: &str,
    val: &Value,
) -> Result<UpdateCheckResult> {
    let tag = val
        .get("tag_name")
        .or_else(|| val.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if tag.is_empty() {
        return Err(AppError::Invalid("Release 缺少版本号标签".into()));
    }
    let latest_version = tag.trim_start_matches(['v', 'V']).to_string();
    let release_notes = val
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let published_at = val
        .get("published_at")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let release_page_url = val
        .get("html_url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let assets = val
        .get("assets")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let exe_assets: Vec<&Value> = assets
        .iter()
        .filter(|a| {
            a.get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| n.to_ascii_lowercase().ends_with(".exe"))
        })
        .collect();

    let chosen = exe_assets
        .iter()
        .find(|a| {
            let n = a
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            n.contains("setup") || n.contains("x64")
        })
        .or_else(|| exe_assets.first())
        .copied();

    let (asset_name, download_url, asset_size) = if let Some(a) = chosen {
        (
            a.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
            a.get("browser_download_url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            a.get("size").and_then(Value::as_u64).unwrap_or(0),
        )
    } else {
        (String::new(), String::new(), 0)
    };

    let sha256 = extract_sha256_from_text(&release_notes);
    let has_update = is_newer_version(current_version, &latest_version) && !download_url.is_empty();

    Ok(UpdateCheckResult {
        current_version: current_version.to_string(),
        latest_version,
        has_update,
        release_notes,
        published_at,
        asset_name,
        download_url,
        asset_size,
        sha256,
        release_page_url,
        source: source.to_string(),
    })
}

pub fn parse_manifest_json(
    current_version: &str,
    source: &str,
    val: &Value,
) -> Result<UpdateCheckResult> {
    let raw_ver = val
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if raw_ver.is_empty() {
        return Err(AppError::Invalid("更新清单缺少 version 字段".into()));
    }
    let latest_version = raw_ver.trim_start_matches(['v', 'V']).to_string();
    let release_notes = val
        .get("releaseNotes")
        .or_else(|| val.get("notes"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let published_at = val
        .get("publishedAt")
        .or_else(|| val.get("releaseDate"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let download_url = val
        .get("downloadUrl")
        .or_else(|| val.get("url"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let asset_name = val
        .get("assetName")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
        .unwrap_or_else(|| {
            download_url
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .map(String::from)
                .unwrap_or_else(|| format!("Agent-Hub-Setup-{latest_version}.exe"))
        });
    let asset_size = val.get("size").and_then(Value::as_u64).unwrap_or(0);
    let sha256 = val
        .get("sha256")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()));
    let release_page_url = val
        .get("releasePageUrl")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let has_update = is_newer_version(current_version, &latest_version) && !download_url.is_empty();

    Ok(UpdateCheckResult {
        current_version: current_version.to_string(),
        latest_version,
        has_update,
        release_notes,
        published_at,
        asset_name,
        download_url,
        asset_size,
        sha256,
        release_page_url,
        source: source.to_string(),
    })
}

fn build_http_client(proxy: &ProxySettings, timeout_secs: u64) -> Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .user_agent(format!("Agent-Hub/{APP_VERSION}"))
        .timeout(Duration::from_secs(timeout_secs));
    match proxy.mode.as_str() {
        "none" => builder = builder.no_proxy(),
        "manual" => {
            let p_url = proxy.url.trim();
            if !p_url.is_empty() {
                let p = reqwest::Proxy::all(p_url)
                    .map_err(|e| AppError::Invalid(format!("代理地址无效: {e}")))?;
                builder = builder.proxy(p);
            }
        }
        _ => {}
    }
    builder.build().map_err(|e| AppError::Http(e.to_string()))
}

pub async fn check_for_update(
    hub: &HubPaths,
    source_override: Option<&str>,
) -> Result<UpdateCheckResult> {
    let local = load_device_local(hub).unwrap_or_default();
    let raw_source = match source_override {
        Some(s) if !s.trim().is_empty() => s.trim().to_string(),
        _ => effective_update_source(&local.update_source),
    };
    let endpoint = normalize_update_endpoint(&raw_source)?;
    let client = build_http_client(&local.proxy, 15)?;

    match endpoint {
        UpdateEndpoint::GitHubRepo { owner, repo } => {
            let api_url = format!("https://api.github.com/repos/{owner}/{repo}/releases/latest");
            let resp = client
                .get(&api_url)
                .header("Accept", "application/vnd.github+json")
                .send()
                .await
                .map_err(|e| AppError::Http(format!("检查更新失败: {e}")))?;
            if !resp.status().is_success() {
                return Err(AppError::Http(format!(
                    "检查更新失败：HTTP {}",
                    resp.status().as_u16()
                )));
            }
            let val: Value = resp
                .json()
                .await
                .map_err(|e| AppError::Http(format!("解析更新信息失败: {e}")))?;
            parse_github_release_json(APP_VERSION, &format!("{owner}/{repo}"), &val)
        }
        UpdateEndpoint::ManifestUrl(url) => {
            let resp = client
                .get(&url)
                .send()
                .await
                .map_err(|e| AppError::Http(format!("检查更新失败: {e}")))?;
            if !resp.status().is_success() {
                return Err(AppError::Http(format!(
                    "检查更新失败：HTTP {}",
                    resp.status().as_u16()
                )));
            }
            let val: Value = resp
                .json()
                .await
                .map_err(|e| AppError::Http(format!("解析更新清单失败: {e}")))?;
            parse_manifest_json(APP_VERSION, &url, &val)
        }
    }
}

fn sanitize_asset_filename(name: &str, version: &str) -> String {
    let base = Path::new(name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .trim();
    let cleaned: String = base
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    if cleaned.to_ascii_lowercase().ends_with(".exe") && cleaned.len() > 4 {
        cleaned
    } else {
        let ver_clean: String = version
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            .collect();
        format!("Agent-Hub-Setup-{}.exe", if ver_clean.is_empty() { "latest" } else { &ver_clean })
    }
}

pub async fn download_update<F>(
    hub: &HubPaths,
    info: &UpdateCheckResult,
    cancel: Arc<AtomicBool>,
    on_progress: F,
) -> Result<PathBuf>
where
    F: Fn(UpdateProgress) + Send + 'static,
{
    let url = info.download_url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(AppError::Invalid("下载地址无效".into()));
    }
    let local = load_device_local(hub).unwrap_or_default();
    let client = build_http_client(&local.proxy, 600)?;

    std::fs::create_dir_all(&hub.updates_dir).map_err(|e| AppError::io(&hub.updates_dir, e))?;
    let safe_name = sanitize_asset_filename(&info.asset_name, &info.latest_version);
    let final_path = hub.updates_dir.join(&safe_name);
    let part_path = hub.updates_dir.join(format!("{safe_name}.part"));

    let mut resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| AppError::Http(format!("下载安装包失败: {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::Http(format!(
            "下载安装包失败：HTTP {}",
            resp.status().as_u16()
        )));
    }

    let total_bytes = if info.asset_size > 0 {
        info.asset_size
    } else {
        resp.content_length().unwrap_or(0)
    };

    let mut file = std::fs::File::create(&part_path).map_err(|e| AppError::io(&part_path, e))?;
    let mut hasher = Sha256::new();
    let mut downloaded = 0u64;
    let mut header = [0u8; 2];
    let mut header_len = 0usize;
    let start = Instant::now();
    let mut last_emit = Instant::now();

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| AppError::Http(format!("下载中断: {e}")))?
    {
        if cancel.load(Ordering::Acquire) {
            drop(file);
            let _ = std::fs::remove_file(&part_path);
            return Err(AppError::Command("已取消下载".into()));
        }
        if header_len < 2 {
            let take = (2 - header_len).min(chunk.len());
            header[header_len..header_len + take].copy_from_slice(&chunk[..take]);
            header_len += take;
        }
        file.write_all(&chunk).map_err(|e| AppError::io(&part_path, e))?;
        hasher.update(&chunk);
        downloaded += chunk.len() as u64;

        if last_emit.elapsed() >= Duration::from_millis(150) {
            last_emit = Instant::now();
            let elapsed = start.elapsed().as_secs_f64().max(0.001);
            let percent = if total_bytes > 0 {
                (downloaded as f64 * 100.0 / total_bytes as f64).min(100.0)
            } else {
                0.0
            };
            on_progress(UpdateProgress {
                downloaded_bytes: downloaded,
                total_bytes,
                percent,
                bytes_per_second: downloaded as f64 / elapsed,
            });
        }
    }

    file.flush().map_err(|e| AppError::io(&part_path, e))?;
    file.sync_all().map_err(|e| AppError::io(&part_path, e))?;
    drop(file);

    if downloaded == 0 || header_len < 2 || header != [0x4D, 0x5A] {
        let _ = std::fs::remove_file(&part_path);
        return Err(AppError::Invalid("下载的文件不是有效的 Windows 安装包".into()));
    }
    if info.asset_size > 0 && downloaded != info.asset_size {
        let _ = std::fs::remove_file(&part_path);
        return Err(AppError::Invalid("安装包大小校验失败，已取消安装".into()));
    }
    let actual_hash = hex::encode(hasher.finalize());
    if let Some(expected) = &info.sha256 {
        if !actual_hash.eq_ignore_ascii_case(expected.trim()) {
            let _ = std::fs::remove_file(&part_path);
            return Err(AppError::Invalid("安装包 SHA-256 校验失败，已取消安装".into()));
        }
    }

    if final_path.exists() {
        let _ = std::fs::remove_file(&final_path);
    }
    std::fs::rename(&part_path, &final_path).map_err(|e| AppError::io(&final_path, e))?;

    let elapsed = start.elapsed().as_secs_f64().max(0.001);
    on_progress(UpdateProgress {
        downloaded_bytes: downloaded,
        total_bytes: if total_bytes > 0 { total_bytes } else { downloaded },
        percent: 100.0,
        bytes_per_second: downloaded as f64 / elapsed,
    });

    Ok(final_path)
}
