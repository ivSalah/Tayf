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

fn api_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(15))
            .timeout_write(Duration::from_secs(10))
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
            .user_agent("WallFlow/3.0 (Windows)")
            .build()
    })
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
        if !thumb_url.is_empty() && !item.path.is_empty() {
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
    let resp = api_agent().get(url).call().map_err(format_ureq_error)?;
    let mut bytes = Vec::with_capacity(256 * 1024);
    resp.into_reader()
        .take(25 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Download read failed: {e}"))?;
    Ok(bytes)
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
    let dir = if target_folder.trim().is_empty() {
        let up = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\Users\\Public".into());
        PathBuf::from(up).join("Pictures").join("WallFlow")
    } else {
        PathBuf::from(target_folder)
    };
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create download folder: {e}"))?;

    let ext = Path::new(full_url)
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp"))
        .unwrap_or("jpg");

    let target = dir.join(format!("wallhaven-{id}.{ext}"));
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

    let tmp = dir.join(format!("wallhaven-{id}.{ext}.part"));
    let mut file = File::create(&tmp).map_err(|e| format!("Could not write file: {e}"))?;
    let mut reader = resp.into_reader();
    let mut buf = [0u8; 32 * 1024];
    let mut downloaded = 0u64;

    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if let Err(e) = file.write_all(&buf[..n]) {
                    let _ = fs::remove_file(&tmp);
                    return Err(format!("Disk write error: {e}"));
                }
                downloaded += n as u64;
                on_progress(downloaded, total);
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                return Err(format!("Download interrupted: {e}"));
            }
        }
    }
    let _ = file.sync_all();
    drop(file);

    fs::rename(&tmp, &target).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Could not finalize download: {e}")
    })?;
    Ok(target)
}
