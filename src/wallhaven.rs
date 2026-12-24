use serde::Deserialize;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct WallhavenEntry {
    pub id: String,
    pub resolution: String,
    pub thumb_url: String,
    pub full_url: String,
}

#[derive(Deserialize)]
struct SearchResp {
    data: Vec<WhRawItem>,
}

#[derive(Deserialize)]
struct WhRawItem {
    id: String,
    resolution: String,
    path: String,
    thumbs: WhThumbs,
}

#[derive(Deserialize)]
struct WhThumbs {
    large: Option<String>,
    original: Option<String>,
}

const MAX_THUMB_BYTES: u64 = 10 * 1024 * 1024;      // 10 MB hard cap for thumbnails
const MAX_PREVIEW_BYTES: u64 = 25 * 1024 * 1024;    // 25 MB hard cap for HD wheel previews
const MAX_WALLPAPER_BYTES: u64 = 40 * 1024 * 1024;  // 40 MB hard cap for full wallpapers

fn api_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(15))
            .timeout_write(Duration::from_secs(10))
            .redirects(0)
            .user_agent("WallFlow/3.0 (Windows)")
            .build()
    })
}

fn download_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(30))
            .timeout_write(Duration::from_secs(10))
            .redirects(0)
            .user_agent("WallFlow/3.0 (Windows)")
            .build()
    })
}

/// Strictly validates a Wallhaven wallpaper ID so untrusted JSON can NEVER traverse directories.
pub fn sanitize_wallhaven_id(id: &str) -> Result<&str, String> {
    let trimmed = id.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return Err("Invalid Wallhaven wallpaper ID length.".into());
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err("Invalid characters in Wallhaven wallpaper ID.".into());
    }
    Ok(trimmed)
}

/// Enforces HTTPS strictly on `wallhaven.cc` or `*.wallhaven.cc` with no userinfo/control chars.
pub fn validate_wallhaven_url(url: &str) -> Result<(), String> {
    if url.bytes().any(|b| b < 0x20 || b == 0x7F) {
        return Err("Invalid control character in Wallhaven URL.".into());
    }
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| "Rejected non-HTTPS Wallhaven URL.".to_string())?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err("Invalid Wallhaven URL authority.".into());
    }
    let host = authority.split(':').next().unwrap_or("").to_ascii_lowercase();
    if host != "wallhaven.cc" && !host.ends_with(".wallhaven.cc") {
        return Err(format!("Rejected untrusted download host: {host}"));
    }
    Ok(())
}

/// Validates leading magic bytes for supported image formats (JPEG, PNG, WebP, BMP).
pub fn validate_image_magic(header: &[u8]) -> bool {
    if header.len() >= 3 && header[0] == 0xFF && header[1] == 0xD8 && header[2] == 0xFF {
        return true; // JPEG
    }
    if header.len() >= 8 && &header[0..8] == b"\x89PNG\r\n\x1a\n" {
        return true; // PNG
    }
    if header.len() >= 12 && &header[0..4] == b"RIFF" && &header[8..12] == b"WEBP" {
        return true; // WebP
    }
    if header.len() >= 2 && &header[0..2] == b"BM" {
        return true; // BMP
    }
    false
}

fn format_ureq_error(err: ureq::Error) -> String {
    match err {
        ureq::Error::Status(401, _) => "Invalid Wallhaven API key (HTTP 401).".into(),
        ureq::Error::Status(429, _) => "Wallhaven rate limit reached (HTTP 429). Try again in a minute.".into(),
        ureq::Error::Status(code, _) => format!("Wallhaven returned HTTP {code}."),
        ureq::Error::Transport(t) => match t.kind() {
            ureq::ErrorKind::Dns => "Could not resolve wallhaven.cc. Check your internet connection.".into(),
            ureq::ErrorKind::ConnectionFailed => "Could not connect to wallhaven.cc.".into(),
            ureq::ErrorKind::Io => "Connection timed out or dropped while talking to Wallhaven.".into(),
            _ => format!("Network error: {t}"),
        },
    }
}

pub fn search_wallhaven(
    query: &str,
    sorting: &str,
    categories: &str,
    purity: &str,
    api_key: &str,
    page: u32,
) -> Result<Vec<WallhavenEntry>, String> {
    let sort = match sorting {
        "hot" | "views" | "random" | "toplist" => sorting,
        _ => "toplist",
    };
    let cat = if categories.len() == 3 { categories } else { "111" };
    let pur_owned: String;
    let pur: &str = if purity.len() == 3 {
        if api_key.trim().is_empty() && purity.as_bytes()[2] == b'1' {
            // Wallhaven requires an API key for NSFW; strip the NSFW bit cleanly when no key is set.
            let prefix = &purity[0..2];
            pur_owned = if prefix == "00" {
                "100".to_string()
            } else {
                format!("{prefix}0")
            };
            &pur_owned
        } else {
            purity
        }
    } else {
        "100"
    };

    let mut req = api_agent()
        .get("https://wallhaven.cc/api/v1/search")
        .query("sorting", sort)
        .query("categories", cat)
        .query("purity", pur)
        .query("atleast", "1920x1080")
        .query("ratios", "16x9,16x10,21x9")
        .query("page", &page.to_string());

    if !query.trim().is_empty() {
        req = req.query("q", query.trim());
    }
    if !api_key.trim().is_empty() {
        req = req.query("apikey", api_key.trim());
    }

    let resp = req.call().map_err(format_ureq_error)?;
    let parsed: SearchResp = resp
        .into_json()
        .map_err(|e| format!("Could not read Wallhaven response: {e}"))?;

    let mut out = Vec::with_capacity(parsed.data.len());
    for item in parsed.data {
        let thumb_url = item
            .thumbs
            .original
            .or(item.thumbs.large)
            .unwrap_or_default();
        if sanitize_wallhaven_id(&item.id).is_ok()
            && validate_wallhaven_url(&thumb_url).is_ok()
            && validate_wallhaven_url(&item.path).is_ok()
        {
            out.push(WallhavenEntry {
                id: item.id,
                resolution: item.resolution,
                thumb_url,
                full_url: item.path,
            });
        }
    }
    Ok(out)
}

pub fn download_bytes(url: &str) -> Result<Vec<u8>, String> {
    download_bytes_capped(url, MAX_THUMB_BYTES, api_agent())
}

/// Downloads a full Wallhaven image for crisp HD wheel previews (strictly HTTPS on `*.wallhaven.cc`,
/// no redirects, valid image magic header, and capped at 25 MB).
pub fn download_preview_bytes(url: &str) -> Result<Vec<u8>, String> {
    download_bytes_capped(url, MAX_PREVIEW_BYTES, download_agent())
}

fn download_bytes_capped(url: &str, max_bytes: u64, agent: &ureq::Agent) -> Result<Vec<u8>, String> {
    validate_wallhaven_url(url)?;
    let resp = agent.get(url).call().map_err(format_ureq_error)?;
    if let Some(len) = resp
        .header("Content-Length")
        .and_then(|s| s.parse::<u64>().ok())
    {
        if len > max_bytes {
            return Err(format!("Image exceeds maximum allowed size ({len} bytes)."));
        }
    }
    let mut bytes = Vec::with_capacity(256 * 1024);
    resp.into_reader()
        .take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Download read failed: {e}"))?;
    if bytes.len() as u64 > max_bytes {
        return Err("Image exceeded maximum allowed preview size.".into());
    }
    if !validate_image_magic(&bytes) {
        return Err("Downloaded image is not a valid image.".into());
    }
    Ok(bytes)
}

/// Checks if a Wallhaven wallpaper with `id` was already downloaded to `target_folder`.
pub fn find_existing_download(id: &str, target_folder: &str) -> Option<PathBuf> {
    let safe_id = sanitize_wallhaven_id(id).ok()?;
    let dir = if target_folder.trim().is_empty() {
        let up = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\Users\\Public".into());
        PathBuf::from(up).join("Pictures").join("WallFlow")
    } else {
        PathBuf::from(target_folder)
    };
    for ext in ["jpg", "png", "jpeg", "webp"] {
        let candidate = dir.join(format!("wallhaven-{safe_id}.{ext}"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn download_to_folder_with_progress<F>(
    id: &str,
    full_url: &str,
    target_folder: &str,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(u64, Option<u64>),
{
    let safe_id = sanitize_wallhaven_id(id)?;
    validate_wallhaven_url(full_url)?;

    let dir = if target_folder.trim().is_empty() {
        let up = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\Users\\Public".into());
        PathBuf::from(up).join("Pictures").join("WallFlow")
    } else {
        PathBuf::from(target_folder)
    };
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create download folder: {e}"))?;

    let clean_url_path = full_url.split(['?', '#']).next().unwrap_or(full_url);
    let ext = Path::new(clean_url_path)
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp"))
        .unwrap_or("jpg");

    let target = dir.join(format!("wallhaven-{safe_id}.{ext}"));
    if target.exists() {
        if let Ok(m) = fs::metadata(&target) {
            on_progress(m.len(), Some(m.len()));
        }
        return Ok(target);
    }

    let resp = download_agent().get(full_url).call().map_err(format_ureq_error)?;
    let total = resp
        .header("Content-Length")
        .and_then(|s| s.parse::<u64>().ok());
    if let Some(t) = total {
        if t > MAX_WALLPAPER_BYTES {
            return Err("Wallpaper exceeds 40 MB download safety limit.".into());
        }
    }

    let tmp = dir.join(format!("wallhaven-{safe_id}.{ext}.{}.part", std::process::id()));
    let mut file = File::create(&tmp).map_err(|e| format!("Could not write file: {e}"))?;
    let mut reader = resp.into_reader();
    let mut buf = [0u8; 32 * 1024];
    let mut downloaded = 0u64;
    let mut header = [0u8; 16];
    let mut header_len = 0usize;

    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if downloaded.saturating_add(n as u64) > MAX_WALLPAPER_BYTES {
                    drop(file);
                    let _ = fs::remove_file(&tmp);
                    return Err("Wallpaper exceeded 40 MB download safety limit.".into());
                }
                if header_len < header.len() {
                    let take = (header.len() - header_len).min(n);
                    header[header_len..header_len + take].copy_from_slice(&buf[..take]);
                    header_len += take;
                }
                if let Err(e) = file.write_all(&buf[..n]) {
                    drop(file);
                    let _ = fs::remove_file(&tmp);
                    return Err(format!("Disk write error: {e}"));
                }
                downloaded += n as u64;
                on_progress(downloaded, total);
            }
            Err(e) => {
                drop(file);
                let _ = fs::remove_file(&tmp);
                return Err(format!("Download interrupted: {e}"));
            }
        }
    }
    let _ = file.sync_all();
    drop(file);

    if downloaded < 16 || !validate_image_magic(&header[..header_len]) {
        let _ = fs::remove_file(&tmp);
        return Err("Downloaded file is not a valid image (magic header rejected).".into());
    }

    fs::rename(&tmp, &target).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Could not finalize download: {e}")
    })?;
    Ok(target)
}

pub fn self_test_wallhaven_security() -> Result<(), String> {
    // Reject path traversal & illegal IDs
    for bad_id in ["", "../evil", "..\\evil", "a/b", "id.jpg", "abc def", "a".repeat(33).as_str()] {
        if sanitize_wallhaven_id(bad_id).is_ok() {
            return Err(format!("Failed to reject unsafe Wallhaven ID: {bad_id:?}"));
        }
    }
    if sanitize_wallhaven_id("6l7zpl").is_err() {
        return Err("Valid Wallhaven ID rejected".into());
    }

    // Reject non-HTTPS / foreign / userinfo URLs
    for bad_url in [
        "http://w.wallhaven.cc/full/6l/wallhaven-6l7zpl.jpg",
        "https://evil.com/wallhaven.cc/a.jpg",
        "https://notwallhaven.cc/a.jpg",
        "https://user@w.wallhaven.cc/a.jpg",
        "file:///C:/Windows/win.ini",
    ] {
        if validate_wallhaven_url(bad_url).is_ok() {
            return Err(format!("Failed to reject untrusted URL: {bad_url}"));
        }
    }
    for good_url in [
        "https://w.wallhaven.cc/full/6l/wallhaven-6l7zpl.jpg",
        "https://th.wallhaven.cc/orig/6l/6l7zpl.jpg",
        "https://wallhaven.cc/api/v1/search",
    ] {
        if validate_wallhaven_url(good_url).is_err() {
            return Err(format!("Valid Wallhaven URL rejected: {good_url}"));
        }
    }

    // Magic bytes validation
    if validate_image_magic(b"<html><body>Not an image</body></html>") {
        return Err("HTML payload wrongly accepted as valid image".into());
    }
    if !validate_image_magic(&[0xFF, 0xD8, 0xFF, 0xE0])
        || !validate_image_magic(b"\x89PNG\r\n\x1a\n\x00\x00")
        || !validate_image_magic(b"RIFF\x12\x34\x56\x78WEBP")
    {
        return Err("Valid image magic bytes rejected".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_existing_download_finds_safe_local_file_and_rejects_traversal() {
        let dir = std::env::temp_dir().join(format!("wallflow_wh_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let img = dir.join("wallhaven-abc123.png");
        fs::write(&img, b"\x89PNG\r\n\x1a\n").expect("write test png");

        let found = find_existing_download("abc123", &dir.to_string_lossy());
        assert_eq!(found, Some(img.clone()));
        assert_eq!(find_existing_download("../evil", &dir.to_string_lossy()), None);
        assert_eq!(find_existing_download("missing99", &dir.to_string_lossy()), None);

        let _ = fs::remove_dir_all(&dir);
    }
}
