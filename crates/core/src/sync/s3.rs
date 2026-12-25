use crate::config::S3SyncConfig;
use crate::paths::{sha256_bytes, HubPaths};
use crate::sync::{
    collect_shared_bundle, hash_bundle, load_sync_state, plan_bidirectional_merge,
    remove_shared_file, save_sync_state, write_conflict_copy, write_shared_file, SyncManifest,
    SyncReport,
};
use crate::{AppError, Result};
use chrono::Utc;
use hmac::{Hmac, Mac};
use reqwest::{Method, StatusCode};
use sha2::Sha256;
use std::time::Duration;

type HmacSha256 = Hmac<Sha256>;

const MANIFEST_KEY: &str = ".agent-hub-manifest.json";
/// Vendors whose S3-compatible APIs reject path-style URLs for new buckets.
const VIRTUAL_HOSTED_DOMAINS: &[&str] = &[".aliyuncs.com", ".myqcloud.com", ".myhuaweicloud.com"];

fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

pub fn build_bucket_url(cfg: &S3SyncConfig) -> (String, String) {
    let endpoint = cfg.endpoint.trim();
    let region = if cfg.region.trim().is_empty() {
        "us-east-1"
    } else {
        cfg.region.trim()
    };
    if endpoint.is_empty() || endpoint.contains("amazonaws.com") {
        let host = format!("{}.s3.{}.amazonaws.com", cfg.bucket.trim(), region);
        return (format!("https://{host}"), host);
    }
    let (scheme, raw_host) = if let Some(rest) = endpoint.strip_prefix("http://") {
        ("http", rest.trim_end_matches('/'))
    } else if let Some(rest) = endpoint.strip_prefix("https://") {
        ("https", rest.trim_end_matches('/'))
    } else {
        ("https", endpoint.trim_end_matches('/'))
    };
    let bare_host = raw_host.split(':').next().unwrap_or(raw_host).to_ascii_lowercase();
    let auto_vhost = VIRTUAL_HOSTED_DOMAINS.iter().any(|d| bare_host.ends_with(d));
    let use_path_style = match cfg.force_path_style {
        Some(v) => v,
        None => !auto_vhost,
    };
    if use_path_style {
        (format!("{scheme}://{raw_host}/{}", cfg.bucket.trim()), raw_host.to_string())
    } else {
        let prefix = format!("{}.", cfg.bucket.trim().to_ascii_lowercase());
        let host = if raw_host.to_ascii_lowercase().starts_with(&prefix) {
            raw_host.to_string()
        } else {
            format!("{}.{}", cfg.bucket.trim(), raw_host)
        };
        (format!("{scheme}://{host}"), host)
    }
}

fn uri_encode_path(path: &str) -> String {
    path.split('/')
        .map(|seg| {
            let mut out = String::new();
            for b in seg.bytes() {
                if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                    out.push(b as char);
                } else {
                    out.push_str(&format!("%{b:02X}"));
                }
            }
            out
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Computes AWS Signature Version 4 headers `(Authorization, x-amz-date, x-amz-content-sha256)`.
pub fn sign_sigv4(
    method: &str,
    host: &str,
    canonical_uri: &str,
    canonical_query: &str,
    payload: &[u8],
    region: &str,
    access_key: &str,
    secret_key: &str,
    amz_date: &str,
) -> (String, String) {
    let date_stamp = &amz_date[..8];
    let payload_hash = sha256_bytes(payload);
    let canonical_headers = format!(
        "host:{host}\nx-amz-content-sha256:{payload_hash}\nx-amz-date:{amz_date}\n"
    );
    let signed_headers = "host;x-amz-content-sha256;x-amz-date";
    let canonical_request = format!(
        "{method}\n{canonical_uri}\n{canonical_query}\n{canonical_headers}\n{signed_headers}\n{payload_hash}"
    );
    let credential_scope = format!("{date_stamp}/{region}/s3/aws4_request");
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{credential_scope}\n{}",
        sha256_bytes(canonical_request.as_bytes())
    );
    let k_date = hmac_sha256(format!("AWS4{secret_key}").as_bytes(), date_stamp.as_bytes());
    let k_region = hmac_sha256(&k_date, region.as_bytes());
    let k_service = hmac_sha256(&k_region, b"s3");
    let k_signing = hmac_sha256(&k_service, b"aws4_request");
    let signature = hex::encode(hmac_sha256(&k_signing, string_to_sign.as_bytes()));
    let auth = format!(
        "AWS4-HMAC-SHA256 Credential={access_key}/{credential_scope}, SignedHeaders={signed_headers}, Signature={signature}"
    );
    (auth, payload_hash)
}

fn object_key(prefix: &str, rel: &str) -> String {
    let p = prefix.trim().trim_matches('/');
    let r = rel.trim().trim_start_matches('/');
    if p.is_empty() {
        r.to_string()
    } else {
        format!("{p}/{r}")
    }
}

fn resolve_keys(cfg: &S3SyncConfig) -> Result<(String, String)> {
    let ak = cfg.access_key.trim();
    let sk = cfg.secret_key.trim();
    if ak.is_empty() {
        return Err(AppError::Invalid("S3 access key is required".into()));
    }
    if sk.is_empty() {
        return Err(AppError::Invalid("S3 secret key is required".into()));
    }
    Ok((ak.to_string(), sk.to_string()))
}

async fn s3_request(
    _hub: &HubPaths,
    cfg: &S3SyncConfig,
    method: Method,
    rel: &str,
    payload: Vec<u8>,
) -> Result<reqwest::Response> {
    if cfg.bucket.trim().is_empty() {
        return Err(AppError::Invalid("S3 bucket is required".into()));
    }
    let (ak, sk) = resolve_keys(cfg)?;
    let region = if cfg.region.trim().is_empty() {
        "us-east-1"
    } else {
        cfg.region.trim()
    };
    let (base_url, host) = build_bucket_url(cfg);
    let key = object_key(&cfg.prefix, rel);
    let encoded_key = uri_encode_path(&key);
    let use_path_prefix = base_url.ends_with(&format!("/{}", cfg.bucket.trim()));
    let canonical_uri = if use_path_prefix {
        format!("/{}/{}", uri_encode_path(cfg.bucket.trim()), encoded_key)
    } else {
        format!("/{encoded_key}")
    };
    let url = format!("{base_url}/{encoded_key}");
    let amz_date = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let (auth, payload_hash) = sign_sigv4(
        method.as_str(),
        &host,
        &canonical_uri,
        "",
        &payload,
        region,
        &ak,
        &sk,
        &amz_date,
    );

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| AppError::Http(e.to_string()))?;
    client
        .request(method, &url)
        .header("Host", &host)
        .header("x-amz-date", &amz_date)
        .header("x-amz-content-sha256", &payload_hash)
        .header("Authorization", &auth)
        .body(payload)
        .send()
        .await
        .map_err(|e| AppError::Http(e.to_string()))
}

pub async fn test_connection(hub: &HubPaths, cfg: &S3SyncConfig) -> Result<String> {
    let resp = s3_request(hub, cfg, Method::HEAD, MANIFEST_KEY, Vec::new()).await?;
    let code = resp.status().as_u16();
    if resp.status().is_success() || code == 404 {
        Ok(format!("S3 bucket reachable (HTTP {code})"))
    } else {
        Err(AppError::Sync(format!("S3 test failed: HTTP {code}")))
    }
}

pub async fn sync_bidirectional(hub: &HubPaths, cfg: &S3SyncConfig) -> Result<SyncReport> {
    let scope = crate::sync::load_sync_scope(hub);
    let local = collect_shared_bundle(hub)?;
    let local_hashes = hash_bundle(&local);
    let mut state = load_sync_state(hub)?;

    let m_resp = s3_request(hub, cfg, Method::GET, MANIFEST_KEY, Vec::new()).await?;
    let mut manifest: SyncManifest = if m_resp.status() == StatusCode::NOT_FOUND {
        SyncManifest::default()
    } else if m_resp.status().is_success() {
        let b = m_resp.bytes().await.map_err(|e| AppError::Http(e.to_string()))?;
        serde_json::from_slice(&b)?
    } else {
        return Err(AppError::Sync(format!("S3 GET manifest failed: HTTP {}", m_resp.status())));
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
        let r = s3_request(hub, cfg, Method::GET, rel, Vec::new()).await?;
        if r.status().is_success() {
            let b = r.bytes().await.map_err(|e| AppError::Http(e.to_string()))?;
            write_shared_file(hub, rel, &b)?;
            pulled += 1;
        }
    }
    for rel in &plan.delete_local {
        remove_shared_file(hub, rel)?;
        deleted_local += 1;
    }
    for rel in &plan.push {
        if let Some(bytes) = local.get(rel) {
            let r = s3_request(hub, cfg, Method::PUT, rel, bytes.clone()).await?;
            if !r.status().is_success() {
                return Err(AppError::Sync(format!("S3 PUT {rel} failed: HTTP {}", r.status())));
            }
            pushed += 1;
        }
    }
    for rel in &plan.delete_remote {
        let r = s3_request(hub, cfg, Method::DELETE, rel, Vec::new()).await?;
        if !(r.status().is_success() || r.status() == StatusCode::NOT_FOUND) {
            return Err(AppError::Sync(format!("S3 DELETE {rel} failed: HTTP {}", r.status())));
        }
        deleted_remote += 1;
    }
    for rel in &plan.conflicts {
        let r = s3_request(hub, cfg, Method::GET, rel, Vec::new()).await?;
        if r.status().is_success() {
            let b = r.bytes().await.map_err(|e| AppError::Http(e.to_string()))?;
            let cpath = write_conflict_copy(hub, rel, &b)?;
            conflicts.push(cpath);
        }
        if let Some(bytes) = local.get(rel) {
            let pr = s3_request(hub, cfg, Method::PUT, rel, bytes.clone()).await?;
            if pr.status().is_success() {
                pushed += 1;
            }
        }
    }

    let final_scoped = hash_bundle(&collect_shared_bundle(hub)?);
    let final_hashes = crate::sync::merge_baseline_preserving_unscoped(&manifest.files, final_scoped, &scope);
    if pushed > 0 || deleted_remote > 0 || !conflicts.is_empty() || manifest.files != final_hashes {
        manifest.updated_at = Utc::now().to_rfc3339();
        manifest.files = final_hashes.clone();
        let mbytes = serde_json::to_vec_pretty(&manifest)?;
        let r = s3_request(hub, cfg, Method::PUT, MANIFEST_KEY, mbytes).await?;
        if !r.status().is_success() {
            return Err(AppError::Sync(format!("S3 PUT manifest failed: HTTP {}", r.status())));
        }
    }

    let message = format!(
        "S3 sync complete: pushed {pushed}, pulled {pulled}, conflicts {}",
        conflicts.len()
    );
    state.baseline_hashes = final_hashes;
    state.last_sync_at = Some(Utc::now().to_rfc3339());
    state.last_result = Some(message.clone());
    save_sync_state(hub, &state)?;

    Ok(SyncReport {
        provider: "s3".into(),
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
