use crate::config::WebDavSyncConfig;
use crate::paths::HubPaths;
use crate::sync::{
    collect_shared_bundle, hash_bundle, load_sync_state, plan_bidirectional_merge,
    remove_shared_file, save_sync_state, write_conflict_copy, write_shared_file, SyncManifest,
    SyncReport,
};
use crate::{AppError, Result};
use chrono::Utc;
use reqwest::{Method, StatusCode, Url};
use std::collections::BTreeMap;
use std::time::Duration;

const MANIFEST_FILE: &str = ".agent-hub-manifest.json";

pub fn build_url(base_url: &str, remote_path: &str, rel: &str) -> Result<String> {
    let mut url = Url::parse(base_url.trim())
        .map_err(|e| AppError::Invalid(format!("Invalid WebDAV URL: {e}")))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::Invalid("WebDAV URL must start with http:// or https://".into()));
    }
    {
        let mut segs = url
            .path_segments_mut()
            .map_err(|_| AppError::Invalid("WebDAV URL does not support path segments".into()))?;
        segs.pop_if_empty();
        for s in remote_path.trim_matches('/').split('/').filter(|s| !s.is_empty()) {
            segs.push(s);
        }
        for s in rel.trim_matches('/').split('/').filter(|s| !s.is_empty()) {
            segs.push(s);
        }
    }
    Ok(url.to_string())
}

fn client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| AppError::Http(e.to_string()))
}

fn auth_pair(_hub: &HubPaths, cfg: &WebDavSyncConfig) -> Result<Option<(String, String)>> {
    let user = cfg.username.trim();
    if user.is_empty() {
        return Ok(None);
    }
    Ok(Some((user.to_string(), cfg.password.clone())))
}

fn apply_auth(req: reqwest::RequestBuilder, auth: &Option<(String, String)>) -> reqwest::RequestBuilder {
    match auth {
        Some((u, p)) => req.basic_auth(u, Some(p)),
        None => req,
    }
}

async fn ensure_collections(
    c: &reqwest::Client,
    cfg: &WebDavSyncConfig,
    auth: &Option<(String, String)>,
    rel_dir: &str,
) -> Result<()> {
    let mkcol = Method::from_bytes(b"MKCOL").unwrap();
    let mut parts = Vec::new();
    for seg in cfg.remote_path.trim_matches('/').split('/').filter(|s| !s.is_empty()) {
        parts.push(seg.to_string());
    }
    for seg in rel_dir.trim_matches('/').split('/').filter(|s| !s.is_empty()) {
        parts.push(seg.to_string());
    }
    let mut acc = String::new();
    for seg in parts {
        if !acc.is_empty() {
            acc.push('/');
        }
        acc.push_str(&seg);
        let url = build_url(&cfg.base_url, "", &acc)?;
        let resp = apply_auth(c.request(mkcol.clone(), &url), auth)
            .send()
            .await
            .map_err(|e| AppError::Http(e.to_string()))?;
        let code = resp.status().as_u16();
        // 201 Created, 405 Already Exists, 301/409 accepted across servers.
        if !(resp.status().is_success() || code == 405 || code == 301 || code == 409) {
            return Err(AppError::Sync(format!("WebDAV MKCOL {url} failed: HTTP {code}")));
        }
    }
    Ok(())
}

/// Extracts `<href>` entries from a WebDAV PROPFIND XML response without heavy XML crates.
pub fn parse_propfind_hrefs(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(pos) = rest.to_ascii_lowercase().find("href>") {
        let open_end = pos + 5;
        let after = &rest[open_end..];
        let lower_after = after.to_ascii_lowercase();
        let Some(close_pos) = lower_after.find("</") else {
            break;
        };
        let href = after[..close_pos].trim();
        if !href.is_empty() {
            out.push(href.to_string());
        }
        rest = &after[close_pos + 2..];
    }
    out
}

pub async fn test_connection(hub: &HubPaths, cfg: &WebDavSyncConfig) -> Result<String> {
    let c = client()?;
    let auth = auth_pair(hub, cfg)?;
    let url = build_url(&cfg.base_url, &cfg.remote_path, "")?;
    let propfind = Method::from_bytes(b"PROPFIND").unwrap();
    let resp = apply_auth(c.request(propfind, &url).header("Depth", "0"), &auth)
        .send()
        .await
        .map_err(|e| AppError::Http(e.to_string()))?;
    let code = resp.status().as_u16();
    if resp.status().is_success() || code == 207 || code == 404 {
        Ok(format!("WebDAV endpoint reachable (HTTP {code})"))
    } else {
        Err(AppError::Sync(format!("WebDAV test failed: HTTP {code}")))
    }
}

async fn get_bytes(
    c: &reqwest::Client,
    cfg: &WebDavSyncConfig,
    auth: &Option<(String, String)>,
    rel: &str,
) -> Result<Option<Vec<u8>>> {
    let url = build_url(&cfg.base_url, &cfg.remote_path, rel)?;
    let resp = apply_auth(c.get(&url), auth)
        .send()
        .await
        .map_err(|e| AppError::Http(e.to_string()))?;
    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(AppError::Sync(format!("WebDAV GET {rel} failed: HTTP {}", resp.status())));
    }
    Ok(Some(
        resp.bytes()
            .await
            .map_err(|e| AppError::Http(e.to_string()))?
            .to_vec(),
    ))
}

async fn put_bytes(
    c: &reqwest::Client,
    cfg: &WebDavSyncConfig,
    auth: &Option<(String, String)>,
    rel: &str,
    data: &[u8],
) -> Result<()> {
    if let Some((parent, _)) = rel.rsplit_once('/') {
        ensure_collections(c, cfg, auth, parent).await?;
    } else {
        ensure_collections(c, cfg, auth, "").await?;
    }
    let url = build_url(&cfg.base_url, &cfg.remote_path, rel)?;
    let resp = apply_auth(c.put(&url).body(data.to_vec()), auth)
        .send()
        .await
        .map_err(|e| AppError::Http(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(AppError::Sync(format!("WebDAV PUT {rel} failed: HTTP {}", resp.status())));
    }
    Ok(())
}

async fn delete_remote(
    c: &reqwest::Client,
    cfg: &WebDavSyncConfig,
    auth: &Option<(String, String)>,
    rel: &str,
) -> Result<()> {
    let url = build_url(&cfg.base_url, &cfg.remote_path, rel)?;
    let resp = apply_auth(c.delete(&url), auth)
        .send()
        .await
        .map_err(|e| AppError::Http(e.to_string()))?;
    if !(resp.status().is_success() || resp.status() == StatusCode::NOT_FOUND) {
        return Err(AppError::Sync(format!("WebDAV DELETE {rel} failed: HTTP {}", resp.status())));
    }
    Ok(())
}

pub async fn sync_bidirectional(hub: &HubPaths, cfg: &WebDavSyncConfig) -> Result<SyncReport> {
    let c = client()?;
    let auth = auth_pair(hub, cfg)?;
    let scope = crate::sync::load_sync_scope(hub);
    let local = collect_shared_bundle(hub)?;
    let local_hashes = hash_bundle(&local);
    let mut state = load_sync_state(hub)?;

    let mut manifest: SyncManifest = match get_bytes(&c, cfg, &auth, MANIFEST_FILE).await? {
        Some(b) => serde_json::from_slice(&b)?,
        None => SyncManifest::default(),
    };
    let scoped_baseline = crate::sync::filter_hashes_by_scope(&state.baseline_hashes, &scope);
    let scoped_remote = crate::sync::filter_hashes_by_scope(&manifest.files, &scope);
    let plan = plan_bidirectional_merge(&scoped_baseline, &local_hashes, &scoped_remote);

    let mut pushed = 0usize;
    let mut pulled = 0usize;
    let mut deleted_local = 0usize;
    let mut deleted_remote = 0usize;
    let mut conflicts = Vec::new();

    for rel in &plan.pull {
        if let Some(bytes) = get_bytes(&c, cfg, &auth, rel).await? {
            write_shared_file(hub, rel, &bytes)?;
            pulled += 1;
        }
    }
    for rel in &plan.delete_local {
        remove_shared_file(hub, rel)?;
        deleted_local += 1;
    }
    for rel in &plan.push {
        if let Some(bytes) = local.get(rel) {
            put_bytes(&c, cfg, &auth, rel, bytes).await?;
            pushed += 1;
        }
    }
    for rel in &plan.delete_remote {
        delete_remote(&c, cfg, &auth, rel).await?;
        deleted_remote += 1;
    }
    for rel in &plan.conflicts {
        if let Some(r_bytes) = get_bytes(&c, cfg, &auth, rel).await? {
            let cpath = write_conflict_copy(hub, rel, &r_bytes)?;
            conflicts.push(cpath);
        }
        if let Some(l_bytes) = local.get(rel) {
            put_bytes(&c, cfg, &auth, rel, l_bytes).await?;
            pushed += 1;
        }
    }

    let final_scoped = hash_bundle(&collect_shared_bundle(hub)?);
    let final_hashes = crate::sync::merge_baseline_preserving_unscoped(&manifest.files, final_scoped.clone(), &scope);
    if pushed > 0 || deleted_remote > 0 || !conflicts.is_empty() || manifest.files != final_hashes {
        manifest.updated_at = Utc::now().to_rfc3339();
        manifest.files = final_hashes.clone();
        let mbytes = serde_json::to_vec_pretty(&manifest)?;
        put_bytes(&c, cfg, &auth, MANIFEST_FILE, &mbytes).await?;
    }

    let message = format!(
        "WebDAV sync complete: pushed {pushed}, pulled {pulled}, conflicts {}",
        conflicts.len()
    );
    state.baseline_hashes = final_hashes;
    state.last_sync_at = Some(Utc::now().to_rfc3339());
    state.last_result = Some(message.clone());
    save_sync_state(hub, &state)?;

    Ok(SyncReport {
        provider: "webdav".into(),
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

pub fn _keep_btree_ref(_: BTreeMap<String, String>) {}
