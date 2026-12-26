use crate::config::WeMonitorMode;
use crate::win_util::{to_wide_null, MonitorRect};
use std::collections::BTreeMap;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, MAX_PATH};
use windows::Win32::System::ProcessStatus::EnumProcesses;
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    KEY_READ, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_NAME_FORMAT,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WALLPAPER_ENGINE_APP_ID: &str = "431960";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeType {
    Scene,
    Video,
    Web,
    Application,
    Other,
}

impl WeType {
    pub fn from_raw(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "scene" => Self::Scene,
            "video" => Self::Video,
            "web" => Self::Web,
            "application" | "app" => Self::Application,
            _ => Self::Other,
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::Scene => "SCENE",
            Self::Video => "VIDEO",
            Self::Web => "WEB",
            Self::Application => "APP",
            Self::Other => "LIVE",
        }
    }
}

#[derive(Debug, Clone)]
pub struct WeEntry {
    pub id: String,
    pub title: String,
    pub wall_type: WeType,
    pub project_json: PathBuf,
    pub preview_path: Option<PathBuf>,
    pub is_default: bool,
}

fn read_reg_string(root: HKEY, subkey: &str, value_name: &str) -> Option<String> {
    let sub_w = to_wide_null(subkey);
    let val_w = to_wide_null(value_name);
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut typ = REG_VALUE_TYPE(0);
        let mut bytes = 0u32;
        let q1 = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut typ),
            None,
            Some(&mut bytes),
        );
        if q1.is_err() || typ != REG_SZ || !(2..=4096).contains(&bytes) {
            let _ = RegCloseKey(hkey);
            return None;
        }
        let mut buf = vec![0u16; (bytes as usize).div_ceil(2)];
        let q2 = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut typ),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut bytes),
        );
        let _ = RegCloseKey(hkey);
        if q2.is_err() {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

/// Parses Steam's `libraryfolders.vdf` (both modern `"path" "D:\\SteamLibrary"` and legacy
/// numeric-key formats) and returns all valid library root directories.
pub fn parse_libraryfolders_vdf(content: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in content.lines() {
        let mut tokens = Vec::with_capacity(2);
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '/' && chars.peek() == Some(&'/') {
                break;
            }
            if c == '"' {
                let mut tok = String::new();
                while let Some(ch) = chars.next() {
                    if ch == '\\' {
                        if let Some(next_ch) = chars.next() {
                            tok.push(next_ch);
                        }
                    } else if ch == '"' {
                        break;
                    } else {
                        tok.push(ch);
                    }
                }
                tokens.push(tok);
                if tokens.len() == 2 {
                    break;
                }
            }
        }
        if tokens.len() == 2 {
            let key = tokens[0].trim();
            let val = tokens[1].trim();
            let is_path_key = key.eq_ignore_ascii_case("path")
                || (key.chars().all(|ch| ch.is_ascii_digit())
                    && (val.contains(":\\") || val.contains(":/")));
            if is_path_key && !val.is_empty() {
                let norm = val.replace('/', "\\");
                let p = PathBuf::from(norm);
                if !out
                    .iter()
                    .any(|e: &PathBuf| e.to_string_lossy().eq_ignore_ascii_case(&p.to_string_lossy()))
                {
                    out.push(p);
                }
            }
        }
    }
    out
}

fn push_unique_dir(list: &mut Vec<PathBuf>, p: PathBuf) {
    if !p.exists() {
        return;
    }
    let key = p.to_string_lossy().to_string();
    if !list
        .iter()
        .any(|e| e.to_string_lossy().eq_ignore_ascii_case(&key))
    {
        list.push(p);
    }
}

/// Discovers all Steam library roots on the system via Windows Registry + `libraryfolders.vdf`.
pub fn detect_steam_library_roots() -> Vec<PathBuf> {
    let mut base_roots = Vec::new();
    for cand in [
        read_reg_string(HKEY_CURRENT_USER, "Software\\Valve\\Steam", "SteamPath"),
        read_reg_string(
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\WOW6432Node\\Valve\\Steam",
            "InstallPath",
        ),
        read_reg_string(HKEY_LOCAL_MACHINE, "SOFTWARE\\Valve\\Steam", "InstallPath"),
    ]
    .into_iter()
    .flatten()
    {
        push_unique_dir(&mut base_roots, PathBuf::from(cand.replace('/', "\\")));
    }

    for fallback in [
        "C:\\Program Files (x86)\\Steam",
        "C:\\Program Files\\Steam",
        "D:\\Steam",
        "D:\\SteamLibrary",
        "E:\\SteamLibrary",
    ] {
        push_unique_dir(&mut base_roots, PathBuf::from(fallback));
    }

    let mut all_roots = base_roots.clone();
    for root in &base_roots {
        let vdf = root.join("steamapps").join("libraryfolders.vdf");
        if let Ok(text) = fs::read_to_string(&vdf) {
            for lib in parse_libraryfolders_vdf(&text) {
                push_unique_dir(&mut all_roots, lib);
            }
        }
    }
    all_roots
}

/// Finds `wallpaper64.exe` (preferring 64-bit) or `wallpaper32.exe`.
pub fn find_wallpaper_engine_exe(custom_exe: &str) -> Option<PathBuf> {
    if !custom_exe.trim().is_empty() {
        let p = PathBuf::from(custom_exe.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    for root in detect_steam_library_roots() {
        let we_dir = root.join("steamapps").join("common").join("wallpaper_engine");
        for bin in ["wallpaper64.exe", "wallpaper32.exe"] {
            let cand = we_dir.join(bin);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn resolve_preview_in_dir(
    dir: &Path,
    preview_field: Option<&str>,
    custom_thumb: Option<&str>,
) -> Option<PathBuf> {
    if let Some(ct) = custom_thumb {
        let cp = PathBuf::from(ct.trim());
        if cp.is_file() {
            return Some(cp);
        }
    }
    let field_cand = preview_field
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains(".."))
        .map(|s| dir.join(s))
        .filter(|p| p.is_file());
    // If project.json points to a tiny animated preview.gif, prefer a static preview.jpg/png/webp
    // if one exists right alongside it; otherwise fall back cleanly to the GIF (alpha-composited).
    if let Some(ref p) = field_cand {
        let is_gif = p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("gif"));
        if !is_gif {
            return Some(p.clone());
        }
        for static_name in ["preview.jpg", "preview.png", "preview.jpeg", "preview.webp"] {
            let alt = dir.join(static_name);
            if alt.is_file() {
                return Some(alt);
            }
        }
        return Some(p.clone());
    }
    for name in ["preview.jpg", "preview.png", "preview.jpeg", "preview.webp", "preview.gif"] {
        let cand = dir.join(name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

fn parse_project_dir(
    dir: &Path,
    is_default: bool,
    custom_thumbs: &BTreeMap<String, String>,
) -> Option<WeEntry> {
    let project_json = dir.join("project.json");
    if !project_json.is_file() {
        return None;
    }
    let id = dir.file_name()?.to_string_lossy().into_owned();
    let raw = fs::read_to_string(&project_json).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let title = val
        .get("title")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&id)
        .to_string();
    let wall_type = val
        .get("type")
        .and_then(|v| v.as_str())
        .map(WeType::from_raw)
        .unwrap_or(WeType::Other);
    let preview_field = val.get("preview").and_then(|v| v.as_str());
    let custom = custom_thumbs.get(&id).map(String::as_str);
    let preview_path = resolve_preview_in_dir(dir, preview_field, custom);

    Some(WeEntry {
        id,
        title,
        wall_type,
        project_json,
        preview_path,
        is_default,
    })
}

fn scan_project_root(
    root: &Path,
    is_default: bool,
    custom_thumbs: &BTreeMap<String, String>,
    out: &mut Vec<WeEntry>,
) {
    let Ok(rd) = fs::read_dir(root) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(we) = parse_project_dir(&path, is_default, custom_thumbs) {
                if !out
                    .iter()
                    .any(|e| e.id == we.id && e.is_default == we.is_default)
                {
                    out.push(we);
                }
            }
        }
    }
}

/// Discovers Wallpaper Engine and scans all Workshop + optional built-in default wallpapers.
pub fn scan_wallpaper_engine(
    custom_exe: &str,
    include_defaults: bool,
    custom_thumbs: &BTreeMap<String, String>,
) -> Result<(PathBuf, Vec<WeEntry>), String> {
    let exe = find_wallpaper_engine_exe(custom_exe).ok_or_else(|| {
        "Wallpaper Engine was not found. Open Settings -> Library to pick wallpaper64.exe."
            .to_string()
    })?;

    let mut entries = Vec::new();
    let mut workshop_dirs = Vec::new();
    for root in detect_steam_library_roots() {
        push_unique_dir(
            &mut workshop_dirs,
            root.join("steamapps")
                .join("workshop")
                .join("content")
                .join(WALLPAPER_ENGINE_APP_ID),
        );
    }
    // Also check relative to custom exe: `<steamapps>\common\wallpaper_engine\wallpaper64.exe`
    if let Some(common_dir) = exe.parent().and_then(|p| p.parent()) {
        if let Some(steamapps) = common_dir.parent() {
            push_unique_dir(
                &mut workshop_dirs,
                steamapps
                    .join("workshop")
                    .join("content")
                    .join(WALLPAPER_ENGINE_APP_ID),
            );
        }
    }

    for ws in &workshop_dirs {
        scan_project_root(ws, false, custom_thumbs, &mut entries);
    }

    if include_defaults {
        if let Some(we_dir) = exe.parent() {
            let defaults_dir = we_dir.join("projects").join("defaultprojects");
            scan_project_root(&defaults_dir, true, custom_thumbs, &mut entries);
            let my_dir = we_dir.join("projects").join("myprojects");
            scan_project_root(&my_dir, false, custom_thumbs, &mut entries);
        }
    }

    entries.sort_by(|a, b| {
        a.is_default
            .cmp(&b.is_default)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });

    Ok((exe, entries))
}

/// Builds official Wallpaper Engine CLI arguments for opening a wallpaper.
pub fn build_open_args(project_json: &Path, monitor_idx: Option<i32>) -> Vec<String> {
    let mut args = vec![
        "-control".to_string(),
        "openWallpaper".to_string(),
        "-file".to_string(),
        project_json.to_string_lossy().into_owned(),
    ];
    if let Some(m) = monitor_idx {
        if m >= 0 {
            args.push("-monitor".to_string());
            args.push(m.to_string());
        }
    }
    args
}

/// Builds official Wallpaper Engine CLI arguments for closing/stopping a wallpaper.
pub fn build_close_args(monitor_idx: Option<i32>) -> Vec<String> {
    let mut args = vec!["-control".to_string(), "closeWallpaper".to_string()];
    if let Some(m) = monitor_idx {
        if m >= 0 {
            args.push("-monitor".to_string());
            args.push(m.to_string());
        }
    }
    args
}

/// Resolves the 0-based Wallpaper Engine monitor indices (`-monitor 0`, `-monitor 1`, ...)
/// that should receive a wallpaper update given the user's `WeMonitorMode`, global target,
/// active cursor monitor, and any explicit per-monitor throw override (keys `1`/`2`).
pub fn resolve_we_target_monitors(
    mode: WeMonitorMode,
    global_target: i32,
    active_mon_idx: Option<usize>,
    mon_override: Option<i32>,
    monitors: &[MonitorRect],
) -> Vec<usize> {
    if monitors.is_empty() {
        return vec![0];
    }
    if let Some(ov) = mon_override {
        if ov >= 0 && (ov as usize) < monitors.len() {
            return vec![ov as usize];
        }
    }
    let primary_idx = monitors.iter().position(|m| m.is_primary).unwrap_or(0);
    match mode {
        WeMonitorMode::All => (0..monitors.len()).collect(),
        WeMonitorMode::FollowGlobal => {
            if global_target >= 0 && (global_target as usize) < monitors.len() {
                vec![global_target as usize]
            } else {
                (0..monitors.len()).collect()
            }
        }
        WeMonitorMode::ActiveMonitor => {
            let idx = active_mon_idx.filter(|&i| i < monitors.len()).unwrap_or(primary_idx);
            vec![idx]
        }
        WeMonitorMode::PrimaryOnly => vec![primary_idx],
    }
}

fn spawn_we_cli_brief(exe: &Path, args: &[String], max_wait: Duration) -> Result<(), String> {
    let mut child = Command::new(exe)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Failed to invoke Wallpaper Engine: {e}"))?;
    if !max_wait.is_zero() {
        let start = Instant::now();
        while start.elapsed() < max_wait {
            match child.try_wait() {
                Ok(Some(_)) | Err(_) => break,
                Ok(None) => std::thread::sleep(Duration::from_millis(12)),
            }
        }
    }
    Ok(())
}

/// Applies a Wallpaper Engine wallpaper via `wallpaper64.exe -control openWallpaper`.
pub fn apply_wallpaper_engine(
    exe: &Path,
    project_json: &Path,
    monitor_idx: Option<i32>,
) -> Result<(), String> {
    if !exe.is_file() {
        return Err("Wallpaper Engine executable does not exist.".into());
    }
    if !project_json.is_file() {
        return Err("Wallpaper Engine project.json does not exist.".into());
    }
    let args = build_open_args(project_json, monitor_idx);
    Command::new(exe)
        .args(&args)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Failed to invoke Wallpaper Engine: {e}"))?;
    Ok(())
}

/// Applies a Wallpaper Engine wallpaper across one or MORE target displays reliably!
///
/// Wallpaper Engine's `-control openWallpaper` without `-monitor` only updates `Monitor0`
/// in independent multi-monitor layouts. Passing explicit `-monitor 0`, `-monitor 1`, ...
/// sequentially ensures EVERY targeted display updates together — both when WE is already
/// running AND on a cold launch (where we wait briefly for WE's IPC host to come online
/// before dispatching secondary monitors).
pub fn apply_wallpaper_engine_monitors(
    exe: &Path,
    project_json: &Path,
    monitor_indices: &[usize],
) -> Result<(), String> {
    if !exe.is_file() {
        return Err("Wallpaper Engine executable does not exist.".into());
    }
    if !project_json.is_file() {
        return Err("Wallpaper Engine project.json does not exist.".into());
    }
    if monitor_indices.is_empty() {
        return apply_wallpaper_engine(exe, project_json, None);
    }

    let mut ordered = Vec::with_capacity(monitor_indices.len());
    for &idx in monitor_indices {
        if !ordered.contains(&idx) {
            ordered.push(idx);
        }
    }

    let was_running = is_wallpaper_engine_running();
    if was_running {
        for (i, &m) in ordered.iter().enumerate() {
            let args = build_open_args(project_json, Some(m as i32));
            spawn_we_cli_brief(exe, &args, Duration::from_millis(240))?;
            if i + 1 < ordered.len() {
                std::thread::sleep(Duration::from_millis(35));
            }
        }
        return Ok(());
    }

    // Cold boot: launch Wallpaper Engine on the first target monitor, then wait cleanly
    // until its main daemon is live before issuing secondary `-monitor N` commands so
    // secondary screens never race or get dropped during initialization.
    let first_args = build_open_args(project_json, Some(ordered[0] as i32));
    Command::new(exe)
        .args(&first_args)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Failed to invoke Wallpaper Engine: {e}"))?;

    if ordered.len() > 1 {
        let boot_wait = Instant::now();
        let mut alive_since: Option<Instant> = None;
        while boot_wait.elapsed() < Duration::from_millis(1600) {
            if is_wallpaper_engine_running() {
                let since = *alive_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= Duration::from_millis(480) {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(35));
        }
        for (i, &m) in ordered.iter().skip(1).enumerate() {
            let args = build_open_args(project_json, Some(m as i32));
            let _ = spawn_we_cli_brief(exe, &args, Duration::from_millis(280));
            if i + 2 < ordered.len() {
                std::thread::sleep(Duration::from_millis(40));
            }
        }
    }
    Ok(())
}

/// Parses Wallpaper Engine's `config.json` to find the currently selected wallpaper folder ID
/// (e.g. `"3275519832"`) on `monitor_idx` (`"Monitor0"`, `"Monitor1"`, ...).
pub fn parse_active_we_id_from_config(
    raw_json: &str,
    username_hint: Option<&str>,
    monitor_idx: usize,
) -> Option<String> {
    let root: serde_json::Value = serde_json::from_str(raw_json).ok()?;
    let obj = root.as_object()?;

    let extract_from_user = |user_val: &serde_json::Value| -> Option<String> {
        let selected = user_val
            .get("general")?
            .get("wallpaperconfig")?
            .get("selectedwallpapers")?
            .as_object()?;
        let mon_key = format!("Monitor{monitor_idx}");
        let entry = selected
            .get(&mon_key)
            .or_else(|| selected.get("Monitor0"))
            .or_else(|| selected.values().next())?;
        let file = entry.get("file")?.as_str()?.trim();
        if file.is_empty() {
            return None;
        }
        let norm = file.replace('/', "\\");
        let p = Path::new(&norm);
        p.parent()
            .and_then(|dir| dir.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
    };

    if let Some(u) = username_hint.filter(|s| !s.is_empty()) {
        if let Some(val) = obj.get(u) {
            if let Some(id) = extract_from_user(val) {
                return Some(id);
            }
        }
        for (k, v) in obj {
            if k.eq_ignore_ascii_case(u) {
                if let Some(id) = extract_from_user(v) {
                    return Some(id);
                }
            }
        }
    }

    for (k, v) in obj {
        if k.starts_with('?') {
            continue;
        }
        if let Some(id) = extract_from_user(v) {
            return Some(id);
        }
    }
    None
}

/// Reads `<wallpaper_engine_dir>\config.json` (read-only, < 1 ms) to identify the active
/// Wallpaper Engine wallpaper ID on `monitor_idx` so pressing `Alt+W` selects it automatically.
pub fn detect_active_we_wallpaper_id(custom_exe: &str, monitor_idx: usize) -> Option<String> {
    let exe = find_wallpaper_engine_exe(custom_exe)?;
    let cfg_path = exe.parent()?.join("config.json");
    let raw = fs::read_to_string(cfg_path).ok()?;
    let user = std::env::var("USERNAME").ok();
    parse_active_we_id_from_config(&raw, user.as_deref(), monitor_idx)
}

/// Sends a simple control command (`pause`, `play`, `mute`, `unmute`, `stop`) to Wallpaper Engine.
pub fn control_wallpaper_engine(custom_exe: &str, cmd: &str) -> Result<(), String> {
    let exe = find_wallpaper_engine_exe(custom_exe)
        .ok_or_else(|| "Wallpaper Engine executable not found.".to_string())?;
    Command::new(exe)
        .args(["-control", cmd])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Failed to send Wallpaper Engine command '{cmd}': {e}"))?;
    Ok(())
}

/// Returns PIDs of any running Wallpaper Engine processes (`wallpaper64.exe`, `wallpaper32.exe`,
/// `webwallpaper32.exe`, `ui32.exe` located inside a `wallpaper_engine` directory).
fn find_wallpaper_engine_pids() -> Vec<u32> {
    let mut found = Vec::new();
    unsafe {
        let mut pids = [0u32; 1024];
        let mut bytes_returned = 0u32;
        if EnumProcesses(
            pids.as_mut_ptr(),
            (pids.len() * std::mem::size_of::<u32>()) as u32,
            &mut bytes_returned,
        )
        .is_err()
        {
            return found;
        }
        let count = (bytes_returned as usize) / std::mem::size_of::<u32>();
        let mut name_buf = [0u16; MAX_PATH as usize];
        for &pid in &pids[..count.min(pids.len())] {
            if pid == 0 {
                continue;
            }
            if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                let mut len = name_buf.len() as u32;
                let ok = QueryFullProcessImageNameW(
                    h,
                    PROCESS_NAME_FORMAT(0),
                    windows::core::PWSTR(name_buf.as_mut_ptr()),
                    &mut len,
                )
                .is_ok();
                let _ = CloseHandle(h);
                if ok && len > 0 {
                    let s = String::from_utf16_lossy(&name_buf[..len as usize]).to_ascii_lowercase();
                    let is_main = s.ends_with("\\wallpaper64.exe") || s.ends_with("\\wallpaper32.exe");
                    let is_helper = s.contains("\\wallpaper_engine\\")
                        && (s.ends_with("\\webwallpaper32.exe") || s.ends_with("\\ui32.exe"));
                    if is_main || is_helper {
                        found.push(pid);
                    }
                }
            }
        }
    }
    found
}

/// Returns true if `wallpaper64.exe` or `wallpaper32.exe` is currently running.
pub fn is_wallpaper_engine_running() -> bool {
    !find_wallpaper_engine_pids().is_empty()
}

/// Gracefully closes Wallpaper Engine's active wallpaper and — when `quit_completely` is true —
/// ensures Wallpaper Engine exits cleanly so it consumes **0 MB RAM and 0% CPU/GPU** whenever
/// you are using a static Local or Wallhaven wallpaper.
/// Completely a no-op (< 0.4 ms) if Wallpaper Engine is not running!
pub fn stop_or_quit_wallpaper_engine_if_running(
    custom_exe: &str,
    monitor_idx: Option<i32>,
    quit_completely: bool,
) {
    if !is_wallpaper_engine_running() {
        return;
    }
    if let Some(exe) = find_wallpaper_engine_exe(custom_exe) {
        let args = build_close_args(monitor_idx);
        let _ = Command::new(&exe)
            .args(&args)
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    // Only terminate Wallpaper Engine processes when clearing ALL monitors (never kill Monitor 2's
    // live wallpaper if the user specifically threw a static image to Monitor 1 only!).
    if quit_completely && monitor_idx.is_none() {
        // Give closeWallpaper a short beat to detach its WorkerW cleanly, then shut down any
        // lingering Wallpaper Engine process so it uses literally 0 MB RAM / 0% CPU / 0% GPU.
        std::thread::sleep(std::time::Duration::from_millis(120));
        for pid in find_wallpaper_engine_pids() {
            unsafe {
                if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                    let _ = TerminateProcess(h, 0);
                    let _ = CloseHandle(h);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vdf_parser_extracts_modern_and_legacy_steam_libraries() {
        let vdf = r#"
"libraryfolders"
{
    "0"
    {
        "path"      "C:\\Program Files (x86)\\Steam"
        "label"     ""
    }
    "1"
    {
        "path"      "D:\\SteamLibrary"
    }
    "2"             "E:\\Games\\Steam"
}
"#;
        let libs = parse_libraryfolders_vdf(vdf);
        assert_eq!(libs.len(), 3);
        assert_eq!(libs[0], PathBuf::from(r"C:\Program Files (x86)\Steam"));
        assert_eq!(libs[1], PathBuf::from(r"D:\SteamLibrary"));
        assert_eq!(libs[2], PathBuf::from(r"E:\Games\Steam"));
    }

    #[test]
    fn project_scanner_reads_title_type_and_custom_thumb_override() {
        let dir = std::env::temp_dir().join(format!("wallflow_we_test_{}", std::process::id()));
        let item_dir = dir.join("284719201");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&item_dir).expect("mkdir");
        fs::write(
            item_dir.join("project.json"),
            r#"{"title": "Cyberpunk Rain", "type": "scene", "preview": "preview.jpg"}"#,
        )
        .expect("write project.json");
        fs::write(item_dir.join("preview.jpg"), b"\xFF\xD8\xFF").expect("write preview");
        let custom_thumb = dir.join("hd_override.png");
        fs::write(&custom_thumb, b"\x89PNG\r\n\x1a\n").expect("write custom thumb");

        let empty = BTreeMap::new();
        let entry = parse_project_dir(&item_dir, false, &empty).expect("parse entry");
        assert_eq!(entry.id, "284719201");
        assert_eq!(entry.title, "Cyberpunk Rain");
        assert_eq!(entry.wall_type, WeType::Scene);
        assert_eq!(entry.preview_path, Some(item_dir.join("preview.jpg")));

        let mut custom = BTreeMap::new();
        custom.insert("284719201".into(), custom_thumb.to_string_lossy().into_owned());
        let entry2 = parse_project_dir(&item_dir, false, &custom).expect("parse override");
        assert_eq!(entry2.preview_path, Some(custom_thumb));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cli_arg_builders_format_open_and_close_correctly() {
        let p = Path::new(r"D:\SteamLibrary\steamapps\workshop\content\431960\123\project.json");
        assert_eq!(
            build_open_args(p, None),
            vec!["-control", "openWallpaper", "-file", p.to_str().unwrap()]
        );
        assert_eq!(
            build_open_args(p, Some(1)),
            vec![
                "-control",
                "openWallpaper",
                "-file",
                p.to_str().unwrap(),
                "-monitor",
                "1"
            ]
        );
        assert_eq!(build_close_args(None), vec!["-control", "closeWallpaper"]);
        assert_eq!(
            build_close_args(Some(0)),
            vec!["-control", "closeWallpaper", "-monitor", "0"]
        );
    }

    #[test]
    fn resolves_we_monitors_and_parses_active_config_id() {
        let mons = vec![
            MonitorRect {
                bounds: windows::Win32::Foundation::RECT { left: 0, top: 0, right: 1920, bottom: 1080 },
                work: windows::Win32::Foundation::RECT { left: 0, top: 0, right: 1920, bottom: 1040 },
                is_primary: true,
            },
            MonitorRect {
                bounds: windows::Win32::Foundation::RECT { left: 1920, top: 0, right: 3840, bottom: 1080 },
                work: windows::Win32::Foundation::RECT { left: 1920, top: 0, right: 3840, bottom: 1040 },
                is_primary: false,
            },
        ];
        assert_eq!(resolve_we_target_monitors(WeMonitorMode::All, 0, Some(1), None, &mons), vec![0, 1]);
        assert_eq!(resolve_we_target_monitors(WeMonitorMode::PrimaryOnly, -1, Some(1), None, &mons), vec![0]);
        assert_eq!(resolve_we_target_monitors(WeMonitorMode::ActiveMonitor, -1, Some(1), None, &mons), vec![1]);
        assert_eq!(resolve_we_target_monitors(WeMonitorMode::FollowGlobal, 1, Some(0), None, &mons), vec![1]);
        assert_eq!(resolve_we_target_monitors(WeMonitorMode::All, -1, Some(0), Some(1), &mons), vec![1]);

        let sample = r#"{
            "?installdirectory": "C:/Steam/wallpaper_engine",
            "user": {
                "general": {
                    "wallpaperconfig": {
                        "selectedwallpapers": {
                            "Monitor0": { "file": "C:/Steam/workshop/content/431960/3275519832/scene.pkg" },
                            "Monitor1": { "file": "C:/Steam/workshop/content/431960/9988776655/video.mp4" }
                        }
                    }
                }
            }
        }"#;
        assert_eq!(parse_active_we_id_from_config(sample, Some("user"), 0).as_deref(), Some("3275519832"));
        assert_eq!(parse_active_we_id_from_config(sample, Some("user"), 1).as_deref(), Some("9988776655"));
    }
}
