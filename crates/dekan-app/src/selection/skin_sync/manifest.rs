use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use dekan_platform::fs::atomic_write;
use reqwest::header::{ACCEPT, ETAG, IF_NONE_MATCH, USER_AGENT};
use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};

use super::{APP_USER_AGENT, SkinSyncConfig, SkinSyncError};

pub const MANIFEST_VERSION: u32 = 1;
pub const MANIFEST_COPY: &str = ".skin_manifest.json";
pub const SYNCED_FOLDERS: [&str; 3] = ["skins", "classic", "resources"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub commit: Option<String>,
    pub files: BTreeMap<String, (String, u64)>,
    pub etag: Option<String>,
    pub source: &'static str,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct CachedManifest {
    pub etag: Option<String>,
    pub manifest: serde_json::Value,
}

#[derive(Debug, Deserialize)]
struct TreeResponse {
    #[serde(default)]
    truncated: bool,
    #[serde(default)]
    tree: Vec<TreeItem>,
}

#[derive(Debug, Deserialize)]
struct TreeItem {
    #[serde(default)]
    path: String,
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    sha: String,
    #[serde(default)]
    size: u64,
}

fn is_valid_sha1_hex(sha: &str) -> bool {
    sha.len() == 40 && sha.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[must_use]
pub fn parse_manifest(data: &serde_json::Value, etag: Option<String>) -> Option<Manifest> {
    let obj = data.as_object()?;
    if obj.get("version").and_then(serde_json::Value::as_u64) != Some(u64::from(MANIFEST_VERSION)) {
        return None;
    }
    let entries = obj.get("files")?.as_array()?;
    let mut files = BTreeMap::new();
    let mut seen = HashSet::new();

    for entry in entries {
        let arr = entry.as_array()?;
        if arr.len() != 3 {
            return None;
        }
        let path = arr[0].as_str()?;
        let sha = arr[1].as_str()?;
        let size = arr[2].as_u64()?;
        if path.contains('\\') || path.contains(':') {
            return None;
        }
        let parts: Vec<&str> = path.split('/').collect();
        if !SYNCED_FOLDERS.contains(&parts[0]) {
            continue;
        }
        if parts.len() < 2
            || parts
                .iter()
                .any(|part| part.is_empty() || part.ends_with('.') || part.ends_with(' '))
        {
            return None;
        }
        let key = path.to_ascii_lowercase();
        if !seen.insert(key) || !is_valid_sha1_hex(sha) {
            return None;
        }
        files.insert(path.to_owned(), (sha.to_owned(), size));
    }

    if !files.keys().any(|p| p.starts_with("skins/")) {
        return None;
    }
    let commit = obj
        .get("commit")
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Some(Manifest {
        commit,
        files,
        etag,
        source: "manifest",
    })
}

fn read_manifest_copy(path: &Path, expected_etag: Option<&str>) -> Option<Manifest> {
    let expected = expected_etag?;
    let text = std::fs::read_to_string(path).ok()?;
    let cached: CachedManifest = serde_json::from_str(&text).ok()?;
    if cached.etag.as_deref() != Some(expected) {
        return None;
    }
    parse_manifest(&cached.manifest, Some(expected.to_owned()))
}

pub(super) async fn fetch_manifest(
    client: &reqwest::Client,
    config: &SkinSyncConfig,
    manifest_etag: Option<&str>,
    manifest_copy_path: &Path,
) -> Option<Manifest> {
    let mut req = client
        .get(&config.manifest_url)
        .header(USER_AGENT, APP_USER_AGENT);
    if let Some(etag) = manifest_etag
        && manifest_copy_path.is_file()
    {
        req = req.header(IF_NONE_MATCH, etag);
    }

    let first = req.send().await;
    let resp = match first {
        Ok(r) if r.status() == reqwest::StatusCode::NOT_MODIFIED => {
            if let Some(manifest) = read_manifest_copy(manifest_copy_path, manifest_etag) {
                info!("The skin manifest is unchanged");
                return Some(manifest);
            }
            match client
                .get(&config.manifest_url)
                .header(USER_AGENT, APP_USER_AGENT)
                .send()
                .await
            {
                Ok(r2) => Some(r2),
                Err(e) => {
                    warn!(error = %e, "Skin manifest unavailable");
                    None
                }
            }
        }
        Ok(r) => Some(r),
        Err(e) => {
            warn!(error = %e, "Skin manifest unavailable");
            None
        }
    };

    if let Some(resp) = resp {
        if resp.status().is_success() {
            let etag = resp
                .headers()
                .get(ETAG)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
            match resp.json::<serde_json::Value>().await {
                Ok(data) => {
                    if let Some(manifest) = parse_manifest(&data, etag.clone()) {
                        let cache = CachedManifest {
                            etag,
                            manifest: data,
                        };
                        if let Ok(json_bytes) = serde_json::to_vec(&cache)
                            && let Err(e) = atomic_write(manifest_copy_path, &json_bytes, false)
                        {
                            debug!(error = %e, "Could not keep a copy of the manifest");
                        }
                        info!(
                            files = manifest.files.len(),
                            commit = manifest
                                .commit
                                .as_deref()
                                .map(|c| &c[..c.len().min(8)])
                                .unwrap_or("?"),
                            "Skin manifest loaded"
                        );
                        return Some(manifest);
                    }
                    warn!("The skin manifest could not be read");
                }
                Err(e) => warn!(error = %e, "Skin manifest JSON could not be decoded"),
            }
        } else {
            warn!(status = resp.status().as_u16(), "Skin manifest unavailable");
        }
    }

    fetch_manifest_from_tree(client, config).await
}

async fn fetch_manifest_from_tree(
    client: &reqwest::Client,
    config: &SkinSyncConfig,
) -> Option<Manifest> {
    let resp = match client
        .get(&config.tree_url)
        .header(USER_AGENT, APP_USER_AGENT)
        .header(ACCEPT, "application/vnd.github.v3+json")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            warn!(error = %e, "Repository listing unavailable");
            return None;
        }
    };
    if !resp.status().is_success() {
        warn!(
            status = resp.status().as_u16(),
            "Repository listing unavailable"
        );
        return None;
    }
    let tree: TreeResponse = match resp.json().await {
        Ok(t) => t,
        Err(e) => {
            warn!(error = %e, "Repository listing could not be parsed");
            return None;
        }
    };
    if tree.truncated {
        warn!("The repository listing is truncated");
        return None;
    }

    let entries: Vec<serde_json::Value> = tree
        .tree
        .into_iter()
        .filter(|item| {
            item.kind == "blob"
                && item
                    .path
                    .split('/')
                    .next()
                    .is_some_and(|first| SYNCED_FOLDERS.contains(&first))
        })
        .map(|item| serde_json::json!([item.path, item.sha, item.size]))
        .collect();
    let synthesized = serde_json::json!({
        "version": MANIFEST_VERSION,
        "commit": serde_json::Value::Null,
        "files": entries,
    });
    let mut manifest = parse_manifest(&synthesized, None)?;
    manifest.source = "tree";
    info!(
        files = manifest.files.len(),
        "Repository listing (API) loaded"
    );
    Some(manifest)
}

pub(super) fn encode_repo_path(path: &str) -> String {
    path.split('/')
        .map(percent_encode_segment)
        .collect::<Vec<_>>()
        .join("/")
}

fn percent_encode_segment(seg: &str) -> String {
    let mut out = String::with_capacity(seg.len());
    for byte in seg.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push_str(&format!("{byte:02X}"));
        }
    }
    out
}

pub fn compute_blob_sha(path: &Path) -> Result<String, SkinSyncError> {
    use std::io::Read;
    let meta = std::fs::metadata(path)?;
    let mut file = std::fs::File::open(path)?;
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY);
    ctx.update(format!("blob {}\0", meta.len()).as_bytes());
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        ctx.update(&buf[..n]);
    }
    let digest = ctx.finish();
    Ok(digest.as_ref().iter().map(|b| format!("{b:02x}")).collect())
}
