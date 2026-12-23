use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};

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
    let mut pur = if purity.len() == 3 { purity } else { "100" };
    if api_key.trim().is_empty() && pur == "111" {
        pur = "110";
    }

    let mut req = ureq::get("https://wallhaven.cc/api/v1/search")
        .set("User-Agent", "WallFlow/3.0 (Windows)")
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

    let resp = req.call().map_err(|e| format!("Wallhaven request failed: {e}"))?;
    let parsed: SearchResp = resp
        .into_json()
        .map_err(|e| format!("Invalid Wallhaven JSON: {e}"))?;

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
    let resp = ureq::get(url)
        .set("User-Agent", "WallFlow/3.0 (Windows)")
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;
    let mut bytes = Vec::with_capacity(256 * 1024);
    resp.into_reader()
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Read failed: {e}"))?;
    Ok(bytes)
}

pub fn download_to_folder(id: &str, full_url: &str, target_folder: &str) -> Result<PathBuf, String> {
    let dir = if target_folder.trim().is_empty() {
        let up = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\Users\\Public".into());
        PathBuf::from(up).join("Pictures").join("WallFlow")
    } else {
        PathBuf::from(target_folder)
    };
    let _ = fs::create_dir_all(&dir);

    let ext = Path::new(full_url)
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp"))
        .unwrap_or("jpg");

    let target = dir.join(format!("wallhaven-{id}.{ext}"));
    if target.exists() {
        return Ok(target);
    }

    let bytes = download_bytes(full_url)?;
    let tmp = dir.join(format!("wallhaven-{id}.{ext}.part"));
    fs::write(&tmp, &bytes).map_err(|e| format!("Write failed: {e}"))?;
    fs::rename(&tmp, &target).map_err(|e| format!("Rename failed: {e}"))?;
    Ok(target)
}
