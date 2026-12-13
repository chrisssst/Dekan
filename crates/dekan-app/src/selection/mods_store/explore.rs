use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use dekan_core::mods::ModCategory;
use dekan_core::overlay::ExploreMod;
use dekan_core::selection::ChampionId;
use futures_util::future::join_all;

use super::{ImportRefusal, import_archive};

const THUMB_CACHE_LIMIT: usize = 240;
const THUMB_MAX_BYTES: usize = 96 * 1024;

static HTTP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
static THUMB_CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

fn http_client() -> Result<&'static reqwest::Client, String> {
    if let Some(c) = HTTP_CLIENT.get() {
        return Ok(c);
    }
    let built = reqwest::Client::builder()
        .user_agent(concat!("Dekan/", env!("CARGO_PKG_VERSION")))
        .pool_max_idle_per_host(8)
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| format!("http client: {e}"))?;
    Ok(HTTP_CLIENT.get_or_init(|| built))
}

fn thumb_cache() -> &'static Mutex<HashMap<String, String>> {
    THUMB_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn detect_image_mime(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else {
        "image/jpeg"
    }
}

fn encode_base64(bytes: &[u8]) -> String {
    const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(char::from(TBL[((n >> 18) & 63) as usize]));
        out.push(char::from(TBL[((n >> 12) & 63) as usize]));
        out.push(if chunk.len() > 1 {
            char::from(TBL[((n >> 6) & 63) as usize])
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            char::from(TBL[(n & 63) as usize])
        } else {
            '='
        });
    }
    out
}

async fn inline_thumb(client: &reqwest::Client, url: String) -> Option<String> {
    if let Ok(cache) = thumb_cache().lock()
        && let Some(hit) = cache.get(&url)
    {
        return Some(hit.clone());
    }
    let resp = client
        .get(&url)
        .timeout(Duration::from_secs(4))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    if bytes.is_empty() || bytes.len() > THUMB_MAX_BYTES {
        return None;
    }
    let uri = format!(
        "data:{};base64,{}",
        detect_image_mime(&bytes),
        encode_base64(&bytes)
    );
    if let Ok(mut cache) = thumb_cache().lock() {
        if cache.len() >= THUMB_CACHE_LIMIT {
            cache.clear();
        }
        cache.insert(url, uri.clone());
    }
    Some(uri)
}

const CAT_MAP: &[(&str, &str)] = &[
    ("champion_skin", "skins"),
    ("map_skin", "maps"),
    ("font", "fonts"),
    ("announcer", "announcers"),
    ("ui", "ui"),
    ("voiceover", "voiceover"),
    ("loading_screen", "loading_screen"),
    ("vfx", "vfx"),
    ("sfx", "sfx"),
    ("miscellaneous", "others"),
];

fn rf_to_dekan_category(rf: &str) -> &'static str {
    CAT_MAP
        .iter()
        .find_map(|&(r, b)| (r == rf).then_some(b))
        .unwrap_or("others")
}

fn dekan_to_rf_category(cat: &str) -> Option<&'static str> {
    CAT_MAP
        .iter()
        .find_map(|&(r, b)| (b == cat || r == cat).then_some(r))
}

fn pct_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else if b == b' ' {
            out.push_str("%20");
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub async fn fetch_runeforge(
    query: String,
    page: u32,
    category: Option<String>,
    sort: Option<String>,
    champion_id: Option<u32>,
) -> Result<(u64, Vec<ExploreMod>), String> {
    let mut url = format!("https://runeforge.dev/api/mods?page={page}&pageSize=12");
    let trimmed = query.trim();
    if !trimmed.is_empty() {
        let capped: String = trimmed.chars().take(100).collect();
        url.push_str("&search=");
        url.push_str(&pct_encode(&capped));
    }
    if let Some(cat) = category.as_deref().and_then(dekan_to_rf_category) {
        url.push_str("&categories[0]=");
        url.push_str(cat);
    }
    if let Some(cid) = champion_id.filter(|&id| id > 0) {
        let std_cid = if cid >= 60_000 { cid - 60_000 } else { cid };
        url.push_str(&format!("&champions[0]={std_cid}"));
    }
    if let Some(
        s @ ("trending" | "download_count" | "recently_updated" | "recently_published"
        | "like_count" | "relevance"),
    ) = sort.as_deref()
    {
        url.push_str("&sortBy=");
        url.push_str(s);
    }
    let client = http_client()?;
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("RuneForge unavailable: {}", e.without_url()))?;
    if !resp.status().is_success() {
        return Err(format!("RuneForge HTTP {}", resp.status().as_u16()));
    }
    let body: serde_json::Value = resp.json().await.map_err(|e| format!("json: {e}"))?;
    let total = body.get("total").and_then(|v| v.as_u64()).unwrap_or(0);
    let mut mods: Vec<ExploreMod> = body
        .get("mods")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(parse_runeforge_item).collect())
        .unwrap_or_default();
    let inlined = join_all(mods.iter().map(|m| {
        let u = m.thumbnail.clone();
        async move {
            match u {
                Some(url) => inline_thumb(client, url).await,
                None => None,
            }
        }
    }))
    .await;
    for (item, thumb) in mods.iter_mut().zip(inlined) {
        item.thumbnail = thumb;
    }
    Ok((total, mods))
}

fn parse_runeforge_item(m: &serde_json::Value) -> Option<ExploreMod> {
    let id = m.get("id").and_then(|v| v.as_str()).unwrap_or("");
    let slug = m
        .get("slug")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(id);
    if slug.is_empty() {
        return None;
    }
    let name = m.get("name").and_then(|v| v.as_str())?.to_owned();
    let author = m
        .get("publisher")
        .and_then(|p| p.get("username"))
        .and_then(|v| v.as_str())
        .unwrap_or("Community")
        .to_owned();
    let category = m
        .get("category")
        .and_then(|v| v.as_str())
        .map(rf_to_dekan_category)
        .unwrap_or("others")
        .to_owned();
    let thumbnail = m.get("thumbnailKey").and_then(|v| v.as_str()).filter(|k| !k.is_empty()).map(|k| {
        format!("https://runeforge.dev/cdn-cgi/image/width=232,height=136,quality=72,format=jpeg,fit=cover/https://r2-images-prod.runeforge.dev/{k}")
    });
    let downloads = m.get("downloadCount").and_then(|v| v.as_u64()).unwrap_or(0);
    let champion_id = m
        .get("champions")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|c| c.get("id"))
        .and_then(|v| v.as_u64())
        .and_then(|n| u32::try_from(n).ok());
    Some(ExploreMod {
        slug: slug.to_owned(),
        name,
        author,
        category,
        thumbnail,
        downloads,
        champion_id,
    })
}

pub fn user_downloads_dir() -> Option<PathBuf> {
    let from_local = dekan_platform::user_profile::local_app_data()
        .ok()
        .and_then(|l| l.parent()?.parent().map(Path::to_path_buf));
    from_local
        .into_iter()
        .chain(
            ["USERPROFILE", "HOME"]
                .into_iter()
                .filter_map(|k| std::env::var_os(k).map(PathBuf::from)),
        )
        .map(|home| home.join("Downloads"))
        .find(|dl| dl.is_dir())
}

pub fn is_mod_archive(path: &Path) -> bool {
    path.is_file()
        && path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            e.eq_ignore_ascii_case("fantome")
                || e.eq_ignore_ascii_case("modpkg")
                || e.eq_ignore_ascii_case("zip")
        })
}

pub fn snapshot_downloads(dir: &Path) -> HashMap<PathBuf, SystemTime> {
    let mut map = HashMap::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if is_mod_archive(&p)
                && let Ok(meta) = entry.metadata()
                && let Ok(mtime) = meta.modified()
            {
                map.insert(p, mtime);
            }
        }
    }
    map
}

fn collect_celestial_archives(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if is_mod_archive(&p) {
            out.push(p);
        } else if p.is_dir() {
            collect_celestial_archives(&p, depth - 1, out);
        }
    }
}

pub fn import_celestial_local(own_root: &Path, champion: Option<ChampionId>) -> (usize, usize) {
    let mut roots = Vec::new();
    for env_key in ["APPDATA", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(env_key).map(PathBuf::from) {
            let legacy = base.join("Celestial Launcher").join("storage");
            if legacy.is_dir() {
                roots.push(legacy);
            }
            if let Ok(entries) = std::fs::read_dir(&base) {
                for e in entries.flatten() {
                    let p = e.path();
                    if p.is_dir()
                        && p.file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.to_ascii_lowercase().contains("celestial"))
                        && !roots.contains(&p)
                    {
                        roots.push(p);
                    }
                }
            }
        }
    }
    let mut archives = Vec::new();
    for root in roots {
        collect_celestial_archives(&root, 3, &mut archives);
    }
    let total = archives.len();
    let mut imported = 0usize;
    for path in archives {
        let res = import_archive(own_root, ModCategory::Skin, champion, &path).or_else(|e| {
            if e == ImportRefusal::NoChampion {
                import_archive(own_root, ModCategory::Other, None, &path)
            } else {
                Err(e)
            }
        });
        if res.is_ok() {
            imported += 1;
        }
    }
    (imported, total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_all_ten_runeforge_categories_bidirectionally() {
        for &(rf, dekan) in CAT_MAP {
            assert_eq!(rf_to_dekan_category(rf), dekan);
            assert_eq!(dekan_to_rf_category(dekan), Some(rf));
        }
        assert_eq!(dekan_to_rf_category("unknown"), None);
        assert_eq!(pct_encode("Zed & Yasuo!"), "Zed%20%26%20Yasuo%21");
        assert_eq!(pct_encode("abc-1_2.3~"), "abc-1_2.3~");
    }

    #[test]
    fn parses_runeforge_api_item_with_optimized_thumbnail() {
        let raw = serde_json::json!({
            "id": "m1",
            "slug": "galaxy-zed",
            "name": "Galaxy Zed",
            "category": "champion_skin",
            "downloadCount": 4200,
            "thumbnailKey": "mods/m1/thumb.png",
            "publisher": { "username": "Maker" },
            "champions": [{ "id": 238 }]
        });
        let parsed = parse_runeforge_item(&raw).expect("valid item");
        assert_eq!(parsed.slug, "galaxy-zed");
        assert_eq!(parsed.name, "Galaxy Zed");
        assert_eq!(parsed.author, "Maker");
        assert_eq!(parsed.category, "skins");
        assert_eq!(parsed.downloads, 4200);
        assert_eq!(parsed.champion_id, Some(238));
        assert!(
            parsed
                .thumbnail
                .as_deref()
                .unwrap_or("")
                .contains("/cdn-cgi/image/width=232,height=136,quality=72,format=jpeg")
        );
        assert_eq!(encode_base64(b"Dekan"), "RGVrYW4=");
        assert_eq!(encode_base64(b"a"), "YQ==");
        assert_eq!(detect_image_mime(&[0x89, b'P', b'N', b'G']), "image/png");
        assert_eq!(detect_image_mime(b"RIFFxxxxWEBP"), "image/webp");
        assert_eq!(detect_image_mime(&[0xFF, 0xD8, 0xFF]), "image/jpeg");
    }
}
