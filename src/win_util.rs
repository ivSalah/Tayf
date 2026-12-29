use std::ffi::OsStr;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use windows::core::{Interface, HSTRING, PCSTR, PCWSTR};
use windows::Win32::Foundation::{
    FreeLibrary, LocalFree, BOOL, HLOCAL, HWND, LPARAM, POINT, RECT, S_FALSE, S_OK, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, HDC, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR,
    GUID_WICPixelFormat32bppRGBA, IWICBitmapFrameEncode, IWICBitmapSource, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapEncoderNoCache, WICBitmapInterpolationModeFant,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET,
};
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::{
    DesktopWallpaper, IDesktopWallpaper, SHQueryUserNotificationState, DWPOS_CENTER, DWPOS_FILL,
    DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH, DWPOS_TILE, QUNS_BUSY, QUNS_PRESENTATION_MODE,
    QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetWindow, GetWindowRect, IsIconic, IsWindowVisible, SendMessageTimeoutW,
    SystemParametersInfoW, GW_CHILD, GW_HWNDNEXT, SMTO_NORMAL, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE,
    SPI_GETCLIENTAREAANIMATION, SPI_GETDESKWALLPAPER, SPI_SETDESKWALLPAPER,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

use crate::config::AppConfig;

#[derive(Debug, Clone, Copy)]
pub struct MonitorRect {
    pub bounds: RECT,
    pub work: RECT,
    pub is_primary: bool,
}

impl MonitorRect {
    pub fn width(&self) -> i32 {
        (self.bounds.right - self.bounds.left).max(1)
    }
    pub fn height(&self) -> i32 {
        (self.bounds.bottom - self.bounds.top).max(1)
    }
    /// Non-fullscreen Height-1 bounds so Windows 11 Explorer NEVER hides the Taskbar!
    pub fn safe_overlay_bounds(&self) -> RECT {
        let top_bar = self.work.top > self.bounds.top;
        if top_bar {
            RECT {
                left: self.bounds.left,
                top: self.bounds.top + 1,
                right: self.bounds.right,
                bottom: self.bounds.bottom,
            }
        } else {
            RECT {
                left: self.bounds.left,
                top: self.bounds.top,
                right: self.bounds.right,
                bottom: (self.bounds.bottom - 1).max(self.bounds.top + 1),
            }
        }
    }
}

pub fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub fn init_dpi_and_com() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
}

/// RAII STA COM guard for worker threads: guarantees `CoUninitialize()` runs on thread exit so
/// COM apartments, hidden OLE windows, and handles never leak across repeated picker/transition cycles.
pub struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    pub fn new() -> Self {
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            Self {
                should_uninit: hr == S_OK || hr == S_FALSE,
            }
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

fn unique_tmp_suffix() -> String {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{}.{seq}.tmp", std::process::id())
}

pub fn current_working_set_mb() -> f64 {
    current_memory_mb().0
}

/// Returns `(working_set_mb, private_commit_mb)` for the current process.
pub fn current_memory_mb() -> (f64, f64) {
    unsafe {
        let mut pmc = PROCESS_MEMORY_COUNTERS_EX::default();
        let cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        if K32GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut pmc as *mut PROCESS_MEMORY_COUNTERS_EX as *mut PROCESS_MEMORY_COUNTERS,
            cb,
        )
        .as_bool()
        {
            const MB: f64 = 1024.0 * 1024.0;
            return (pmc.WorkingSetSize as f64 / MB, pmc.PrivateUsage as f64 / MB);
        }
    }
    (0.0, 0.0)
}

pub fn cursor_pos() -> POINT {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    pt
}

pub fn enum_monitors() -> Vec<MonitorRect> {
    unsafe extern "system" fn cb(hmon: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let list = &mut *(data.0 as *mut Vec<MonitorRect>);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            list.push(MonitorRect {
                bounds: mi.rcMonitor,
                work: mi.rcWork,
                is_primary: (mi.dwFlags & 1) != 0,
            });
        }
        BOOL(1)
    }

    let mut list = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(cb),
            LPARAM(&mut list as *mut _ as isize),
        );
    }
    list
}

pub fn monitor_at_cursor(monitors: &[MonitorRect]) -> MonitorRect {
    let pt = cursor_pos();
    for m in monitors {
        if pt.x >= m.bounds.left
            && pt.x < m.bounds.right
            && pt.y >= m.bounds.top
            && pt.y < m.bounds.bottom
        {
            return *m;
        }
    }
    monitors
        .iter()
        .copied()
        .find(|m| m.is_primary)
        .unwrap_or(MonitorRect {
            bounds: RECT { left: 0, top: 0, right: 1920, bottom: 1080 },
            work: RECT { left: 0, top: 0, right: 1920, bottom: 1032 },
            is_primary: true,
        })
}

/// Detects both exclusive Direct3D fullscreen apps AND modern borderless-windowed games/players.
pub fn is_fullscreen_app_active() -> bool {
    unsafe {
        if let Ok(state) = SHQueryUserNotificationState() {
            if state == QUNS_BUSY
                || state == QUNS_RUNNING_D3D_FULL_SCREEN
                || state == QUNS_PRESENTATION_MODE
            {
                return true;
            }
        }

        let fg = GetForegroundWindow();
        if fg.0.is_null() || !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
            return false;
        }
        let mut cls_buf = [0u16; 128];
        let len = GetClassNameW(fg, &mut cls_buf) as usize;
        let cls = String::from_utf16_lossy(&cls_buf[..len]);
        if matches!(
            cls.as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "Windows.UI.Core.CoreWindow"
        ) || cls.starts_with("Tayf") || cls.starts_with("WallFlow")
        {
            return false;
        }

        let mut wr = RECT::default();
        if GetWindowRect(fg, &mut wr).is_err() {
            return false;
        }
        let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return false;
        }
        let mr = mi.rcMonitor;
        // Borderless fullscreen window covers the entire monitor bounds (including taskbar area)
        wr.left <= mr.left + 2
            && wr.top <= mr.top + 2
            && wr.right >= mr.right - 2
            && wr.bottom >= mr.bottom - 2
    }
}

/// Returns `true` when the machine is running on battery power (`ACLineStatus == 0`).
/// Desktop PCs without a battery report `ACLineStatus == 1` (online) and return `false`.
pub fn is_on_battery_power() -> bool {
    #[repr(C)]
    #[derive(Default)]
    struct SystemPowerStatus {
        ac_line_status: u8,
        battery_flag: u8,
        battery_life_percent: u8,
        system_status_flag: u8,
        battery_life_time: u32,
        battery_full_life_time: u32,
    }
    extern "system" {
        fn GetSystemPowerStatus(lp_system_power_status: *mut SystemPowerStatus) -> i32;
    }
    let mut sps = SystemPowerStatus::default();
    unsafe {
        if GetSystemPowerStatus(&mut sps) != 0 {
            return sps.ac_line_status == 0;
        }
    }
    false
}

/// Pure policy check for Game/Battery mode pausing (testable without live power/fullscreen state).
pub fn evaluate_game_battery_pause(
    pause_fullscreen: bool,
    pause_battery: bool,
    fullscreen_active: bool,
    on_battery: bool,
) -> bool {
    (pause_fullscreen && fullscreen_active) || (pause_battery && on_battery)
}

/// Returns `true` when scheduled auto-switching should pause due to fullscreen app or battery power.
pub fn should_pause_automation(cfg: &AppConfig) -> bool {
    let fs = cfg.pause_when_fullscreen && is_fullscreen_app_active();
    let bat = cfg.pause_on_battery && is_on_battery_power();
    evaluate_game_battery_pause(cfg.pause_when_fullscreen, cfg.pause_on_battery, fs, bat)
}

/// Returns `true` when opt-in Game/Battery mode should quiet visual shader/card effects.
pub fn should_pause_effects(cfg: &AppConfig) -> bool {
    cfg.pause_effects_in_game_battery && should_pause_automation(cfg)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopWallpaperPosition {
    Center,
    Tile,
    Stretch,
    Fit,
    Fill,
    Span,
}

/// Queries Windows' active wallpaper positioning (`IDesktopWallpaper::GetPosition`) with registry fallback.
pub fn get_desktop_wallpaper_position() -> DesktopWallpaperPosition {
    let _com = ComGuard::new();
    unsafe {
        if let Ok(dw) = CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_ALL)
        {
            if let Ok(pos) = dw.GetPosition() {
                return match pos {
                    p if p == DWPOS_CENTER => DesktopWallpaperPosition::Center,
                    p if p == DWPOS_TILE => DesktopWallpaperPosition::Tile,
                    p if p == DWPOS_STRETCH => DesktopWallpaperPosition::Stretch,
                    p if p == DWPOS_FIT => DesktopWallpaperPosition::Fit,
                    p if p == DWPOS_SPAN => DesktopWallpaperPosition::Span,
                    p if p == DWPOS_FILL => DesktopWallpaperPosition::Fill,
                    _ => DesktopWallpaperPosition::Fill,
                };
            }
        }
    }
    DesktopWallpaperPosition::Fill
}

#[derive(Debug, Clone, Copy)]
pub enum DesktopHost {
    /// Windows 11 24H2 / 26H2 RaisedDesktop: Progman directly owns SHELLDLL_DefView + WorkerW(s).
    /// Parenting our overlay directly to Progman right after SHELLDLL_DefView keeps icons and
    /// transparent taskbars in front while keeping Explorer's fade WorkerW children hidden behind.
    ProgmanRaised { progman: HWND, defview: HWND },
    /// Classic Windows 10 / 11 23H2 layout: top-level WorkerW sibling behind DefView's WorkerW.
    ClassicWorkerW { workerw: HWND },
}

/// Finds the Windows 10/11 desktop wallpaper host layer (behind desktop icons and taskbar).
pub fn find_desktop_host() -> Option<DesktopHost> {
    unsafe extern "system" fn enum_defview(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let def = to_wide_null("SHELLDLL_DefView");
        if let Ok(dv) = FindWindowExW(hwnd, None, PCWSTR(def.as_ptr()), PCWSTR::null()) {
            if !dv.0.is_null() {
                let ww = to_wide_null("WorkerW");
                if let Ok(sibling) = FindWindowExW(None, hwnd, PCWSTR(ww.as_ptr()), PCWSTR::null()) {
                    if !sibling.0.is_null() {
                        *(lparam.0 as *mut HWND) = sibling;
                    }
                }
                return BOOL(0);
            }
        }
        BOOL(1)
    }

    unsafe {
        let prog_name = to_wide_null("Progman");
        let progman = FindWindowW(PCWSTR(prog_name.as_ptr()), PCWSTR::null()).ok()?;
        if progman.0.is_null() {
            return None;
        }
        let def_name = to_wide_null("SHELLDLL_DefView");

        for pass in 0..2 {
            // 1. Windows 11 24H2 / 26H2 RaisedDesktop: Progman directly owns SHELLDLL_DefView
            if let Ok(defview) = FindWindowExW(progman, None, PCWSTR(def_name.as_ptr()), PCWSTR::null()) {
                if !defview.0.is_null() {
                    let wws = progman_workerw_children(progman);
                    if !wws.is_empty() || pass == 1 {
                        return Some(DesktopHost::ProgmanRaised { progman, defview });
                    }
                }
            }

            // 2. Classic Windows 10/11 layout: top-level WorkerW sibling behind DefView host
            let mut host = HWND::default();
            let _ = EnumWindows(Some(enum_defview), LPARAM(&mut host as *mut HWND as isize));
            if !host.0.is_null() {
                return Some(DesktopHost::ClassicWorkerW { workerw: host });
            }

            if pass == 0 {
                let mut res: usize = 0;
                let _ = SendMessageTimeoutW(
                    progman,
                    0x052C,
                    WPARAM(0),
                    LPARAM(0),
                    SMTO_NORMAL,
                    1000,
                    Some(&mut res),
                );
            }
        }
    }
    None
}

/// Returns all direct `WorkerW` children of `progman` in current top-to-bottom Z-order.
pub fn progman_workerw_children(progman: HWND) -> Vec<HWND> {
    let mut out = Vec::new();
    let mut buf = [0u16; 64];
    unsafe {
        let mut child = GetWindow(progman, GW_CHILD).unwrap_or_default();
        while !child.0.is_null() {
            let len = GetClassNameW(child, &mut buf) as usize;
            if len == 7 && String::from_utf16_lossy(&buf[..len]) == "WorkerW" {
                out.push(child);
            }
            child = GetWindow(child, GW_HWNDNEXT).unwrap_or_default();
        }
    }
    out
}

/// Read-only query of Windows's client-area animation setting (controls Explorer's wallpaper crossfade).
pub fn client_area_animations_enabled() -> bool {
    let mut enabled: i32 = 1;
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut enabled as *mut i32 as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    enabled != 0
}

pub fn transcoded_wallpaper_path() -> PathBuf {
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    PathBuf::from(appdata)
        .join("Microsoft")
        .join("Windows")
        .join("Themes")
        .join("TranscodedWallpaper")
}

pub fn get_wallpaper_for_monitor(bounds: RECT) -> Option<PathBuf> {
    let _com = ComGuard::new();
    unsafe {
        if let Ok(dw) = CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_ALL) {
            if let Ok(count) = dw.GetMonitorDevicePathCount() {
                for i in 0..count {
                    if let Ok(id) = dw.GetMonitorDevicePathAt(i) {
                        let mut found_path: Option<PathBuf> = None;
                        if let Ok(r) = dw.GetMonitorRECT(PCWSTR(id.0)) {
                            if r.left == bounds.left && r.top == bounds.top {
                                if let Ok(wp) = dw.GetWallpaper(PCWSTR(id.0)) {
                                    if let Ok(s) = wp.to_string() {
                                        let p = PathBuf::from(s);
                                        if p.exists() {
                                            found_path = Some(p);
                                        }
                                    }
                                    CoTaskMemFree(Some(wp.0 as *const _));
                                }
                            }
                        }
                        CoTaskMemFree(Some(id.0 as *const _));
                        if found_path.is_some() {
                            return found_path;
                        }
                    }
                }
            }
        }
    }

    // Fallback to SPI_GETDESKWALLPAPER
    let mut buf = [0u16; 520];
    unsafe {
        if SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr() as *mut _),
            windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
        {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let p = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
            if p.exists() {
                return Some(p);
            }
        }
    }

    let trans = transcoded_wallpaper_path();
    if trans.exists() {
        Some(trans)
    } else {
        None
    }
}

pub fn set_windows_wallpaper(ready_path: &Path, single_monitor_bounds: Option<RECT>) -> bool {
    let _com = ComGuard::new();
    let path_str = ready_path.to_string_lossy();
    let hpath = HSTRING::from(path_str.as_ref());

    unsafe {
        if let Ok(dw) = CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_ALL) {
            if let Some(target) = single_monitor_bounds {
                if let Ok(count) = dw.GetMonitorDevicePathCount() {
                    for i in 0..count {
                        if let Ok(id) = dw.GetMonitorDevicePathAt(i) {
                            let matched = dw
                                .GetMonitorRECT(PCWSTR(id.0))
                                .ok()
                                .is_some_and(|r| {
                                    r.left == target.left
                                        && r.top == target.top
                                        && dw.SetWallpaper(PCWSTR(id.0), &hpath).is_ok()
                                });
                            CoTaskMemFree(Some(id.0 as *const _));
                            if matched {
                                return true;
                            }
                        }
                    }
                }
            }
            if dw.SetWallpaper(PCWSTR::null(), &hpath).is_ok() {
                return true;
            }
        }

        if single_monitor_bounds.is_none() {
            let wide = to_wide_null(&path_str);
            return SystemParametersInfoW(
                SPI_SETDESKWALLPAPER,
                0,
                Some(wide.as_ptr() as *mut _),
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            )
            .is_ok();
        }
    }
    false
}

// ---- Startup Registry Toggle ----

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const APP_VALUE: &str = "WallFlow";

pub fn is_startup_enabled() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        let sub = to_wide_null(RUN_SUBKEY);
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return false;
        }
        let val = to_wide_null(APP_VALUE);
        let mut size = 0u32;
        let ok = RegQueryValueExW(hkey, PCWSTR(val.as_ptr()), None, None, None, Some(&mut size)).is_ok()
            && size > 2;
        let _ = RegCloseKey(hkey);
        ok
    }
}

pub fn startup_command_for_exe(exe: &Path) -> String {
    format!("\"{}\" --silent", exe.to_string_lossy())
}

pub fn set_startup_enabled(enable: bool) {
    unsafe {
        let mut hkey = HKEY::default();
        let sub = to_wide_null(RUN_SUBKEY);
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), 0, KEY_WRITE, &mut hkey).is_err() {
            return;
        }
        let val = to_wide_null(APP_VALUE);
        if enable {
            if let Ok(exe) = std::env::current_exe() {
                let cmd = startup_command_for_exe(&exe);
                let wide = to_wide_null(&cmd);
                let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                let _ = RegSetValueExW(hkey, PCWSTR(val.as_ptr()), 0, REG_SZ, Some(bytes));
            }
        } else {
            let _ = RegDeleteValueW(hkey, PCWSTR(val.as_ptr()));
        }
        let _ = RegCloseKey(hkey);
    }
}

/// If the user already has a startup entry without `--silent`, automatically upgrade it
/// so WallFlow starts quietly in the tray at Windows boot.
pub fn upgrade_startup_registry_if_needed() {
    unsafe {
        let mut hkey = HKEY::default();
        let sub = to_wide_null(RUN_SUBKEY);
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub.as_ptr()),
            0,
            KEY_READ | KEY_WRITE,
            &mut hkey,
        )
        .is_err()
        {
            return;
        }
        let val = to_wide_null(APP_VALUE);
        let mut buf = [0u16; 1024];
        let mut byte_len = (buf.len() * 2) as u32;
        if RegQueryValueExW(
            hkey,
            PCWSTR(val.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut byte_len),
        )
        .is_ok()
            && byte_len >= 4
        {
            let u16_len = (byte_len as usize / 2).min(buf.len());
            let trimmed_len = buf[..u16_len]
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(u16_len);
            let existing = String::from_utf16_lossy(&buf[..trimmed_len]);
            if needs_silent_upgrade(&existing) {
                let upgraded = if let Ok(exe) = std::env::current_exe() {
                    startup_command_for_exe(&exe)
                } else {
                    format!("{} --silent", existing.trim())
                };
                let wide = to_wide_null(&upgraded);
                let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                let _ = RegSetValueExW(hkey, PCWSTR(val.as_ptr()), 0, REG_SZ, Some(bytes));
            }
        }
        let _ = RegCloseKey(hkey);
    }
}

pub fn needs_silent_upgrade(existing_cmd: &str) -> bool {
    let lower = existing_cmd.to_ascii_lowercase();
    !lower.trim().is_empty() && !lower.contains("--silent")
}

// ---- Fast WIC Image Decoding + Vibrant Accent Extraction + Disk Thumbnail Cache ----

pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub orig_width: u32,
    pub orig_height: u32,
    pub pixels: Vec<u8>, // 4 bytes per pixel RGBA8
}

/// Reusable per-thread WIC factory session (must be created and dropped inside a `ComGuard` scope).
/// Avoids calling `CoCreateInstance(&CLSID_WICImagingFactory)` on every decoded thumbnail.
pub struct WicDecoderSession {
    factory: IWICImagingFactory,
}

impl WicDecoderSession {
    pub fn new() -> Option<Self> {
        unsafe {
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            Some(Self { factory })
        }
    }

    pub fn decode_file(&self, path: &Path, max_width: u32) -> Option<RgbaImage> {
        unsafe {
            let wide = to_wide_null(&path.to_string_lossy());
            let decoder = self
                .factory
                .CreateDecoderFromFilename(
                    PCWSTR(wide.as_ptr()),
                    None,
                    windows::Win32::Foundation::GENERIC_READ,
                    WICDecodeMetadataCacheOnLoad,
                )
                .ok()?;
            let frame = decoder.GetFrame(0).ok()?;
            decode_wic_source(&self.factory, &frame.cast::<IWICBitmapSource>().ok()?, max_width)
        }
    }

    pub fn decode_bytes(&self, bytes: &[u8], max_width: u32) -> Option<RgbaImage> {
        decode_bytes_with_factory(&self.factory, bytes, max_width)
    }

    pub fn load_or_build_cached_thumb(&self, path: &Path, max_w: u32) -> Option<(RgbaImage, [f32; 4])> {
        load_or_build_cached_thumb_with_factory(Some(&self.factory), path, max_w)
    }
}

fn decode_bytes_with_factory(
    factory: &IWICImagingFactory,
    bytes: &[u8],
    max_width: u32,
) -> Option<RgbaImage> {
    unsafe {
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        decode_wic_source(factory, &frame.cast::<IWICBitmapSource>().ok()?, max_width)
    }
}

/// Encodes an RGBA8 image into compact JPEG bytes in memory via the existing WIC factory
/// (zero extra crates, zero temp files, ~20–30x smaller than raw RGBA on disk).
fn encode_rgba_to_jpeg_bytes(factory: &IWICImagingFactory, img: &RgbaImage) -> Option<Vec<u8>> {
    if img.width == 0 || img.height == 0 || img.pixels.len() < (img.width * img.height * 4) as usize {
        return None;
    }
    unsafe {
        let bmp = factory
            .CreateBitmapFromMemory(
                img.width,
                img.height,
                &GUID_WICPixelFormat32bppRGBA,
                img.width * 4,
                &img.pixels,
            )
            .ok()?;
        let conv = factory.CreateFormatConverter().ok()?;
        conv.Initialize(
            &bmp,
            &GUID_WICPixelFormat24bppBGR,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .ok()?;
        let istream = CreateStreamOnHGlobal(HGLOBAL(std::ptr::null_mut()), true).ok()?;
        let enc = factory
            .CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())
            .ok()?;
        enc.Initialize(&istream, WICBitmapEncoderNoCache).ok()?;
        let mut out_frame: Option<IWICBitmapFrameEncode> = None;
        enc.CreateNewFrame(&mut out_frame, std::ptr::null_mut()).ok()?;
        let out_frame = out_frame?;
        out_frame.Initialize(None).ok()?;
        out_frame.SetSize(img.width, img.height).ok()?;
        let mut fmt = GUID_WICPixelFormat24bppBGR;
        out_frame.SetPixelFormat(&mut fmt).ok()?;
        out_frame.WriteSource(&conv, std::ptr::null()).ok()?;
        out_frame.Commit().ok()?;
        enc.Commit().ok()?;

        let mut stat = STATSTG::default();
        istream.Stat(&mut stat, STATFLAG_NONAME).ok()?;
        let len = stat.cbSize as usize;
        if len == 0 || len > 16 * 1024 * 1024 {
            return None;
        }
        istream.Seek(0, STREAM_SEEK_SET, None).ok()?;
        let mut buf = vec![0u8; len];
        let mut read = 0u32;
        let hr = istream.Read(buf.as_mut_ptr() as *mut _, len as u32, Some(&mut read));
        if hr.is_err() || read == 0 {
            return None;
        }
        buf.truncate(read as usize);
        Some(buf)
    }
}

pub fn decode_image_file_wic(path: &Path, max_width: u32) -> Option<RgbaImage> {
    let _com = ComGuard::new();
    let session = WicDecoderSession::new()?;
    session.decode_file(path, max_width)
}

pub fn decode_image_bytes_wic(bytes: &[u8], max_width: u32) -> Option<RgbaImage> {
    let _com = ComGuard::new();
    let session = WicDecoderSession::new()?;
    session.decode_bytes(bytes, max_width)
}

unsafe fn decode_wic_source(
    factory: &IWICImagingFactory,
    source: &IWICBitmapSource,
    max_width: u32,
) -> Option<RgbaImage> {
    let mut w = 0u32;
    let mut h = 0u32;
    source.GetSize(&mut w, &mut h).ok()?;
    if w == 0 || h == 0 {
        return None;
    }
    let (orig_width, orig_height) = (w, h);

    let scaled_source: IWICBitmapSource = if max_width > 0 && w > max_width {
        let new_w = max_width;
        let new_h = ((h as u64 * new_w as u64) / w as u64).max(1) as u32;
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(source, new_w, new_h, WICBitmapInterpolationModeFant)
            .ok()?;
        w = new_w;
        h = new_h;
        scaler.cast().ok()?
    } else {
        source.clone()
    };

    let converter = factory.CreateFormatConverter().ok()?;
    converter
        .Initialize(
            &scaled_source,
            &GUID_WICPixelFormat32bppRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .ok()?;

    let stride = w * 4;
    let mut pixels = vec![0u8; (stride * h) as usize];
    converter.CopyPixels(std::ptr::null(), stride, &mut pixels).ok()?;
    // Composite any transparent pixels (e.g., Wallpaper Engine preview.gif / transparent PNGs)
    // cleanly onto dark obsidian (#14161B) so cards never show corrupted/black alpha fringes.
    for px in pixels.as_chunks_mut::<4>().0 {
        let a = px[3];
        if a < 255 {
            let af = u32::from(a);
            let inv = 255 - af;
            px[0] = ((u32::from(px[0]) * af + 20 * inv) / 255) as u8;
            px[1] = ((u32::from(px[1]) * af + 22 * inv) / 255) as u8;
            px[2] = ((u32::from(px[2]) * af + 27 * inv) / 255) as u8;
            px[3] = 255;
        }
    }
    Some(RgbaImage { width: w, height: h, orig_width, orig_height, pixels })
}

/// Returns the exact cached path that `prepare_wallpaper_for_windows` produces for `src`
/// (without encoding anything). Used by the Picker to match Windows' active `WallpaperCache` JPEG
/// back to the user's original PNG/WebP/large-JPG source file cleanly!
pub fn expected_prepared_wallpaper_path(src: &Path) -> PathBuf {
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let meta = match fs::metadata(src) {
        Ok(m) => m,
        Err(_) => return src.to_path_buf(),
    };
    if (ext == "jpg" || ext == "jpeg") && meta.len() < 6 * 1024 * 1024 {
        return src.to_path_buf();
    }
    let cache_dir = AppConfig::cache_dir().join("WallpaperCache");
    let hash = fnv1a_hash(&format!("{}|{}", src.to_string_lossy(), meta.len()));
    cache_dir.join(format!("{hash:016x}.jpg"))
}

/// Converts .webp or huge PNGs once into a fast cached JPEG so Windows applies wallpapers cleanly & rapidly.
pub fn prepare_wallpaper_for_windows(src: &Path) -> PathBuf {
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let meta = match fs::metadata(src) {
        Ok(m) => m,
        Err(_) => return src.to_path_buf(),
    };

    if (ext == "jpg" || ext == "jpeg") && meta.len() < 6 * 1024 * 1024 {
        return src.to_path_buf();
    }

    let cache_dir = AppConfig::cache_dir().join("WallpaperCache");
    let _ = fs::create_dir_all(&cache_dir);
    let hash = fnv1a_hash(&format!(
        "{}|{}",
        src.to_string_lossy(),
        meta.len()
    ));
    let out_path = cache_dir.join(format!("{hash:016x}.jpg"));
    if out_path.exists() {
        return out_path;
    }

    // Encode via WIC JPEG encoder
    let _com = ComGuard::new();
    unsafe {
        if let Ok(factory) =
            CoCreateInstance::<_, IWICImagingFactory>(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
        {
            let wide_in = to_wide_null(&src.to_string_lossy());
            if let Ok(decoder) = factory.CreateDecoderFromFilename(
                PCWSTR(wide_in.as_ptr()),
                None,
                windows::Win32::Foundation::GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            ) {
                if let Ok(frame) = decoder.GetFrame(0) {
                    let mut w = 0u32;
                    let mut h = 0u32;
                    if frame.GetSize(&mut w, &mut h).is_ok() && w > 0 && h > 0 {
                        let tmp = cache_dir.join(format!("{hash:016x}.{}", unique_tmp_suffix()));
                        let wide_out = to_wide_null(&tmp.to_string_lossy());
                        let ok = (|| -> windows::core::Result<()> {
                            let conv = factory.CreateFormatConverter()?;
                            conv.Initialize(
                                &frame,
                                &GUID_WICPixelFormat24bppBGR,
                                WICBitmapDitherTypeNone,
                                None,
                                0.0,
                                WICBitmapPaletteTypeCustom,
                            )?;
                            let stream = factory.CreateStream()?;
                            stream.InitializeFromFilename(
                                PCWSTR(wide_out.as_ptr()),
                                windows::Win32::Foundation::GENERIC_WRITE.0,
                            )?;
                            let enc = factory.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
                            enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
                            let mut out_frame: Option<IWICBitmapFrameEncode> = None;
                            enc.CreateNewFrame(&mut out_frame, std::ptr::null_mut())?;
                            let out_frame = out_frame.ok_or_else(windows::core::Error::from_win32)?;
                            out_frame.Initialize(None)?;
                            out_frame.SetSize(w, h)?;
                            let mut fmt = GUID_WICPixelFormat24bppBGR;
                            out_frame.SetPixelFormat(&mut fmt)?;
                            out_frame.WriteSource(&conv, std::ptr::null())?;
                            out_frame.Commit()?;
                            enc.Commit()?;
                            Ok(())
                        })();
                        if ok.is_ok() && fs::rename(&tmp, &out_path).is_ok() {
                            return out_path;
                        }
                        let _ = fs::remove_file(&tmp);
                    }
                }
            }
        }
    }

    src.to_path_buf()
}

pub const DEFAULT_ACCENT: [f32; 4] = [0.478, 0.635, 0.969, 1.0]; // #7AA2F7

pub fn window_dpi_scale(hwnd: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if (72..=480).contains(&dpi) {
        (dpi as f32 / 96.0).clamp(0.75, 3.0)
    } else {
        1.0
    }
}

pub fn extract_vibrant_accent(img: &RgbaImage) -> [f32; 4] {
    let (w, h) = (img.width as usize, img.height as usize);
    if w == 0 || h == 0 {
        return DEFAULT_ACCENT;
    }
    let step_x = (w / 12).max(1);
    let step_y = (h / 8).max(1);
    let mut best_score = 0.04f32; // Below threshold -> fall back cleanly to #7AA2F7
    let mut best: Option<[u8; 3]> = None;

    let mut y = step_y / 2;
    while y < h {
        let mut x = step_x / 2;
        while x < w {
            let i = (y * w + x) * 4;
            let r = img.pixels[i];
            let g = img.pixels[i + 1];
            let b = img.pixels[i + 2];
            let (rf, gf, bf) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
            let max = rf.max(gf).max(bf);
            let min = rf.min(gf).min(bf);
            let sat = if max > 0.001 { (max - min) / max } else { 0.0 };
            let lum = 0.299 * rf + 0.587 * gf + 0.114 * bf;
            let lum_w = (1.0 - (lum - 0.56).abs() * 1.4).max(0.15);
            let score = sat * sat * lum_w;
            if score > best_score {
                best_score = score;
                best = Some([r, g, b]);
            }
            x += step_x;
        }
        y += step_y;
    }

    let Some(best) = best else {
        return DEFAULT_ACCENT;
    };

    let max_c = best[0].max(best[1]).max(best[2]) as f32;
    let (mut rf, mut gf, mut bf) = (best[0] as f32, best[1] as f32, best[2] as f32);
    if max_c < 155.0 {
        let boost = 205.0 / max_c.max(30.0);
        rf = (rf * boost).clamp(100.0, 248.0);
        gf = (gf * boost).clamp(100.0, 248.0);
        bf = (bf * boost).clamp(100.0, 248.0);
    }
    [rf / 255.0, gf / 255.0, bf / 255.0, 1.0]
}

pub fn fnv1a_hash(s: &str) -> u64 {
    let mut h = 14695981039346656037u64;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

/// Group of byte-identical wallpaper images sharing identical size and content hash.
#[derive(Debug, Clone)]
pub struct DuplicateGroup {
    pub size_bytes: u64,
    pub files: Vec<PathBuf>,
}

fn hash_file_128(path: &Path) -> Option<(u64, u64)> {
    use std::io::Read;
    let mut f = fs::File::open(path).ok()?;
    let mut buf = [0u8; 64 * 1024];
    let mut h1: u64 = 14695981039346656037;
    let mut h2: u64 = 0x9E37_79B9_7F4A_7C15;
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            h1 ^= u64::from(b);
            h1 = h1.wrapping_mul(1099511628211);
            h2 = h2.wrapping_mul(0x517C_C1B7_2722_0A95).wrapping_add(u64::from(b) ^ 0xA5);
        }
    }
    Some((h1, h2))
}

fn files_identical_bytes(a: &Path, b: &Path) -> bool {
    use std::io::Read;
    let (Ok(mut fa), Ok(mut fb)) = (fs::File::open(a), fs::File::open(b)) else {
        return false;
    };
    let mut ba = [0u8; 32 * 1024];
    let mut bb = [0u8; 32 * 1024];
    loop {
        let (Ok(na), Ok(nb)) = (fa.read(&mut ba), fb.read(&mut bb)) else {
            return false;
        };
        if na != nb {
            return false;
        }
        if na == 0 {
            return true;
        }
        if ba[..na] != bb[..nb] {
            return false;
        }
    }
}

/// Scans `folder` recursively for byte-identical duplicate images (2-stage: size bucket -> 128-bit hash + byte verify).
/// Never deletes or modifies any file.
pub fn find_exact_duplicate_images(folder: &str) -> Vec<DuplicateGroup> {
    use std::collections::HashMap;
    let files = list_local_wallpapers(folder);
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for p in files {
        if let Ok(meta) = fs::metadata(&p) {
            if meta.is_file() && meta.len() > 0 {
                by_size.entry(meta.len()).or_default().push(p);
            }
        }
    }

    let mut groups = Vec::new();
    for (size, bucket) in by_size {
        if bucket.len() < 2 {
            continue;
        }
        let mut by_hash: HashMap<(u64, u64), Vec<PathBuf>> = HashMap::new();
        for p in bucket {
            if let Some(h) = hash_file_128(&p) {
                by_hash.entry(h).or_default().push(p);
            }
        }
        for (_, cand) in by_hash {
            if cand.len() < 2 {
                continue;
            }
            // Byte-verify against first file in each sub-cluster to guarantee zero hash-collision false positives
            let mut clusters: Vec<Vec<PathBuf>> = Vec::new();
            for p in cand {
                if let Some(cl) = clusters.iter_mut().find(|c| files_identical_bytes(&c[0], &p)) {
                    cl.push(p);
                } else {
                    clusters.push(vec![p]);
                }
            }
            for cl in clusters {
                if cl.len() >= 2 {
                    groups.push(DuplicateGroup {
                        size_bytes: size,
                        files: cl,
                    });
                }
            }
        }
    }
    groups.sort_by(|a, b| {
        let wa = a.size_bytes * (a.files.len() as u64 - 1);
        let wb = b.size_bytes * (b.files.len() as u64 - 1);
        wb.cmp(&wa)
    });
    groups
}

/// Safely moves a single file into the Windows Recycle Bin via `SHFileOperationW(FO_DELETE | FOF_ALLOWUNDO)`.
/// Never permanently deletes files.
pub fn move_file_to_recycle_bin(path: &Path) -> Result<(), String> {
    use windows::Win32::UI::Shell::{
        SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE,
        SHFILEOPSTRUCTW,
    };
    if !path.is_file() {
        return Err("File no longer exists.".into());
    }
    let abs = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let cleaned = abs.to_string_lossy();
    let cleaned = cleaned.strip_prefix(r"\\?\").unwrap_or(&cleaned);
    let mut wide: Vec<u16> = OsStr::new(cleaned).encode_wide().collect();
    wide.push(0);
    wide.push(0); // SHFILEOPSTRUCTW requires double-null-terminated path list

    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(wide.as_ptr()),
        fFlags: (FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_SILENT.0 | FOF_NOERRORUI.0) as u16,
        ..Default::default()
    };
    let rc = unsafe { SHFileOperationW(&mut op) };
    if rc == 0 && !op.fAnyOperationsAborted.as_bool() {
        Ok(())
    } else {
        Err(format!("Windows Recycle Bin operation failed (code {rc})."))
    }
}

/// Enumerates all supported images in `folder` recursively with no silent file cap
/// (depth-bounded to avoid symlink/junction loops).
pub fn list_local_wallpapers(folder: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    collect_images_recursive(Path::new(folder), &mut out, 0, 16);
    out.sort_by(|a, b| {
        a.file_name()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .cmp(&b.file_name().unwrap_or_default().to_ascii_lowercase())
    });
    out
}

fn collect_images_recursive(dir: &Path, out: &mut Vec<PathBuf>, depth: usize, max_depth: usize) {
    if depth > max_depth {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if ft.is_dir() && !ft.is_symlink() {
            collect_images_recursive(&path, out, depth + 1, max_depth);
        } else if ft.is_file() {
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                if matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "jpg" | "jpeg" | "png" | "bmp" | "webp" | "jfif"
                ) {
                    out.push(path);
                }
            }
        }
    }
}

const THUMB_MAGIC_V2: &[u8; 4] = b"WFT2";
const THUMB_MAGIC_V3: &[u8; 4] = b"WFT3";
const THUMB_CACHE_MAX_BYTES: u64 = 80 * 1024 * 1024;     // 80 MB hard cap for local ThumbCache
const WALLHAVEN_CACHE_MAX_BYTES: u64 = 80 * 1024 * 1024; // 80 MB hard cap for Wallhaven disk cache

static LAST_THUMB_PRUNE_EPOCH: AtomicU64 = AtomicU64::new(0);
static LAST_WH_PRUNE_EPOCH: AtomicU64 = AtomicU64::new(0);

/// Evicts oldest-modified files in `dir` until total disk usage is at or below `max_bytes`.
pub fn prune_dir_to_max_bytes(dir: &Path, max_bytes: u64) -> usize {
    let Ok(rd) = fs::read_dir(dir) else {
        return 0;
    };
    let mut files: Vec<(PathBuf, u64, std::time::SystemTime)> = Vec::new();
    let mut total: u64 = 0;
    for entry in rd.flatten() {
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                let len = meta.len();
                let mtime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
                total = total.saturating_add(len);
                files.push((entry.path(), len, mtime));
            }
        }
    }
    if total <= max_bytes {
        return 0;
    }
    // Sort oldest first; prune down to 85% of budget to avoid thrashing on every write.
    files.sort_by_key(|(_, _, mtime)| *mtime);
    let target = (max_bytes * 85) / 100;
    let mut removed = 0usize;
    for (p, len, _) in files {
        if total <= target {
            break;
        }
        if fs::remove_file(&p).is_ok() {
            total = total.saturating_sub(len);
            removed += 1;
        }
    }
    removed
}

fn maybe_spawn_cache_prune(dir: PathBuf, max_bytes: u64, stamp: &'static AtomicU64) {
    let now_s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let prev = stamp.load(Ordering::Relaxed);
    if now_s.saturating_sub(prev) < 60 {
        return;
    }
    if stamp
        .compare_exchange(prev, now_s, Ordering::AcqRel, Ordering::Relaxed)
        .is_ok()
    {
        std::thread::spawn(move || {
            let _ = prune_dir_to_max_bytes(&dir, max_bytes);
        });
    }
}

fn serialize_wft3(factory: &IWICImagingFactory, img: &RgbaImage, accent: [f32; 4]) -> Option<Vec<u8>> {
    let jpeg = encode_rgba_to_jpeg_bytes(factory, img)?;
    let mut raw = Vec::with_capacity(28 + jpeg.len());
    raw.extend_from_slice(THUMB_MAGIC_V3);
    raw.extend_from_slice(&img.orig_width.to_le_bytes());
    raw.extend_from_slice(&img.orig_height.to_le_bytes());
    for c in accent {
        raw.extend_from_slice(&c.to_le_bytes());
    }
    raw.extend_from_slice(&jpeg);
    Some(raw)
}

fn parse_wft3(factory: &IWICImagingFactory, bytes: &[u8]) -> Option<(RgbaImage, [f32; 4])> {
    if bytes.len() < 32 || &bytes[0..4] != THUMB_MAGIC_V3 {
        return None;
    }
    let orig_width = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
    let orig_height = u32::from_le_bytes(bytes[8..12].try_into().ok()?);
    let r = f32::from_le_bytes(bytes[12..16].try_into().ok()?);
    let g = f32::from_le_bytes(bytes[16..20].try_into().ok()?);
    let b = f32::from_le_bytes(bytes[20..24].try_into().ok()?);
    let a = f32::from_le_bytes(bytes[24..28].try_into().ok()?);
    let mut img = decode_bytes_with_factory(factory, &bytes[28..], 0)?;
    img.orig_width = orig_width;
    img.orig_height = orig_height;
    Some((img, [r, g, b, a]))
}

fn write_wft3_atomic(cache_dir: &Path, cache_file: &Path, key: u64, raw: &[u8]) {
    let _ = fs::create_dir_all(cache_dir);
    let tmp = cache_dir.join(format!("{key:016x}.{}", unique_tmp_suffix()));
    if fs::write(&tmp, raw).is_ok() {
        let _ = fs::rename(&tmp, cache_file);
    }
}

/// Compressed, size-limited disk thumbnail cache (`WFT3` JPEG + original dimensions + accent).
/// Automatically reads & compacts legacy uncompressed `WFT2` files into `WFT3` (~25x smaller).
pub fn load_or_build_cached_thumb(path: &Path, max_w: u32) -> Option<(RgbaImage, [f32; 4])> {
    load_or_build_cached_thumb_with_factory(None, path, max_w)
}

fn load_or_build_cached_thumb_with_factory(
    factory: Option<&IWICImagingFactory>,
    path: &Path,
    max_w: u32,
) -> Option<(RgbaImage, [f32; 4])> {
    let meta = fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let key = fnv1a_hash(&format!(
        "v2|{}|{}|{}|{}",
        path.to_string_lossy(),
        meta.len(),
        modified,
        max_w
    ));
    let cache_dir = AppConfig::cache_dir().join("ThumbCache");
    let cache_file = cache_dir.join(format!("{key:016x}.wft"));

    let (_owned_com, owned_session) = if factory.is_some() {
        (None, None)
    } else {
        (Some(ComGuard::new()), WicDecoderSession::new())
    };
    let wic_factory: &IWICImagingFactory = match factory {
        Some(f) => f,
        None => &owned_session.as_ref()?.factory,
    };

    if let Ok(bytes) = fs::read(&cache_file) {
        if let Some(hit) = parse_wft3(wic_factory, &bytes) {
            return Some(hit);
        }
        // Seamless migration from legacy uncompressed WFT2 -> compact WFT3 JPEG on disk
        if bytes.len() >= 36 && &bytes[0..4] == THUMB_MAGIC_V2 {
            let w = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
            let h = u32::from_le_bytes(bytes[8..12].try_into().ok()?);
            let orig_width = u32::from_le_bytes(bytes[12..16].try_into().ok()?);
            let orig_height = u32::from_le_bytes(bytes[16..20].try_into().ok()?);
            let r = f32::from_le_bytes(bytes[20..24].try_into().ok()?);
            let g = f32::from_le_bytes(bytes[24..28].try_into().ok()?);
            let b = f32::from_le_bytes(bytes[28..32].try_into().ok()?);
            let a = f32::from_le_bytes(bytes[32..36].try_into().ok()?);
            let expected = (w as usize)
                .checked_mul(h as usize)
                .and_then(|n| n.checked_mul(4));
            if w > 0
                && h > 0
                && w <= 4096
                && h <= 4096
                && expected.is_some_and(|exp| bytes.len() == 36usize.saturating_add(exp))
            {
                let img = RgbaImage {
                    width: w,
                    height: h,
                    orig_width,
                    orig_height,
                    pixels: bytes[36..].to_vec(),
                };
                let accent = [r, g, b, a];
                if let Some(compact) = serialize_wft3(wic_factory, &img, accent) {
                    write_wft3_atomic(&cache_dir, &cache_file, key, &compact);
                    maybe_spawn_cache_prune(cache_dir, THUMB_CACHE_MAX_BYTES, &LAST_THUMB_PRUNE_EPOCH);
                }
                return Some((img, accent));
            }
        }
    }

    let img = unsafe {
        let wide = to_wide_null(&path.to_string_lossy());
        let decoder = wic_factory
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                windows::Win32::Foundation::GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            )
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        decode_wic_source(wic_factory, &frame.cast::<IWICBitmapSource>().ok()?, max_w)?
    };
    let accent = extract_vibrant_accent(&img);

    if let Some(compact) = serialize_wft3(wic_factory, &img, accent) {
        write_wft3_atomic(&cache_dir, &cache_file, key, &compact);
        maybe_spawn_cache_prune(cache_dir, THUMB_CACHE_MAX_BYTES, &LAST_THUMB_PRUNE_EPOCH);
    }

    Some((img, accent))
}

/// Size-limited disk cache for Wallhaven thumbnails and HD previews (`%LOCALAPPDATA%\Tayf\WallhavenCache`).
/// Strictly sanitizes `cache_key` to ASCII alphanumeric / `-` / `_` so untrusted IDs can never escape.
pub fn load_wallhaven_disk_cache(cache_key: &str) -> Option<Vec<u8>> {
    load_wallhaven_disk_cache_in(&AppConfig::cache_dir().join("WallhavenCache"), cache_key)
}

pub fn save_wallhaven_disk_cache(cache_key: &str, bytes: &[u8]) {
    let dir = AppConfig::cache_dir().join("WallhavenCache");
    save_wallhaven_disk_cache_in(&dir, cache_key, bytes);
    maybe_spawn_cache_prune(dir, WALLHAVEN_CACHE_MAX_BYTES, &LAST_WH_PRUNE_EPOCH);
}

fn sanitize_cache_key(key: &str) -> Option<&str> {
    let k = key.trim();
    if k.is_empty() || k.len() > 64 {
        return None;
    }
    if k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        Some(k)
    } else {
        None
    }
}

fn load_wallhaven_disk_cache_in(dir: &Path, cache_key: &str) -> Option<Vec<u8>> {
    let safe = sanitize_cache_key(cache_key)?;
    let p = dir.join(format!("{safe}.img"));
    let bytes = fs::read(&p).ok()?;
    if bytes.len() >= 16 && crate::wallhaven::validate_image_magic(&bytes) {
        Some(bytes)
    } else {
        let _ = fs::remove_file(&p);
        None
    }
}

fn save_wallhaven_disk_cache_in(dir: &Path, cache_key: &str, bytes: &[u8]) {
    let Some(safe) = sanitize_cache_key(cache_key) else {
        return;
    };
    if bytes.len() < 16 || bytes.len() > 25 * 1024 * 1024 || !crate::wallhaven::validate_image_magic(bytes) {
        return;
    }
    let _ = fs::create_dir_all(dir);
    let target = dir.join(format!("{safe}.img"));
    let tmp = dir.join(format!("{safe}.{}", unique_tmp_suffix()));
    if fs::write(&tmp, bytes).is_ok() {
        let _ = fs::rename(&tmp, &target);
    }
}

// ---- Windows DPAPI Secret Encryption (Zero External Crates) ----

#[repr(C)]
struct CryptoBlob {
    cb_data: u32,
    pb_data: *mut u8,
}

type CryptProtectDataFn = unsafe extern "system" fn(
    p_data_in: *const CryptoBlob,
    sz_data_descr: *const u16,
    p_optional_entropy: *const CryptoBlob,
    pv_reserved: *mut std::ffi::c_void,
    p_prompt_struct: *const std::ffi::c_void,
    dw_flags: u32,
    p_data_out: *mut CryptoBlob,
) -> i32;

type CryptUnprotectDataFn = unsafe extern "system" fn(
    p_data_in: *const CryptoBlob,
    ppsz_data_descr: *mut *mut u16,
    p_optional_entropy: *const CryptoBlob,
    pv_reserved: *mut std::ffi::c_void,
    p_prompt_struct: *const std::ffi::c_void,
    dw_flags: u32,
    p_data_out: *mut CryptoBlob,
) -> i32;

const DPAPI_PREFIX: &str = "dpapi:";
const DPAPI_ENTROPY: &[u8] = b"WallFlow.ApiKey.v3";
const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

fn b64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

fn b64_decode(input: &str) -> Option<Vec<u8>> {
    let bytes = input.trim().as_bytes();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return None;
    }
    let val = |c: u8| -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for chunk in bytes.as_chunks::<4>().0 {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        let c_pad = chunk[2] == b'=';
        let d_pad = chunk[3] == b'=';
        let c = if c_pad { 0 } else { val(chunk[2])? };
        let d = if d_pad { 0 } else { val(chunk[3])? };
        let n = (a << 18) | (b << 12) | (c << 6) | d;
        out.push(((n >> 16) & 0xFF) as u8);
        if !c_pad {
            out.push(((n >> 8) & 0xFF) as u8);
        }
        if !d_pad {
            out.push((n & 0xFF) as u8);
        }
    }
    Some(out)
}

/// Encrypts a secret string for the current Windows user via DPAPI (`crypt32.dll`).
pub fn dpapi_encrypt_secret(plaintext: &str) -> Option<String> {
    if plaintext.is_empty() {
        return Some(String::new());
    }
    unsafe {
        let dll_w = to_wide_null("crypt32.dll");
        let hmod = LoadLibraryW(PCWSTR(dll_w.as_ptr())).ok()?;
        let proc = GetProcAddress(hmod, PCSTR(c"CryptProtectData".as_ptr() as *const u8));
        let Some(pfn) = proc else {
            let _ = FreeLibrary(hmod);
            return None;
        };
        let protect: CryptProtectDataFn = std::mem::transmute(pfn);
        let in_blob = CryptoBlob {
            cb_data: plaintext.len() as u32,
            pb_data: plaintext.as_ptr() as *mut u8,
        };
        let entropy = CryptoBlob {
            cb_data: DPAPI_ENTROPY.len() as u32,
            pb_data: DPAPI_ENTROPY.as_ptr() as *mut u8,
        };
        let mut out_blob = CryptoBlob {
            cb_data: 0,
            pb_data: std::ptr::null_mut(),
        };
        let ok = protect(
            &in_blob,
            std::ptr::null(),
            &entropy,
            std::ptr::null_mut(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        );
        let result = if ok != 0 && !out_blob.pb_data.is_null() && out_blob.cb_data > 0 {
            let slice = std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize);
            Some(format!("{DPAPI_PREFIX}{}", b64_encode(slice)))
        } else {
            None
        };
        if !out_blob.pb_data.is_null() {
            let _ = LocalFree(HLOCAL(out_blob.pb_data as *mut _));
        }
        let _ = FreeLibrary(hmod);
        result
    }
}

/// Decrypts a DPAPI-protected string produced by `dpapi_encrypt_secret`.
pub fn dpapi_decrypt_secret(encoded: &str) -> Option<String> {
    let b64 = encoded.strip_prefix(DPAPI_PREFIX)?;
    let cipher = b64_decode(b64)?;
    if cipher.is_empty() {
        return None;
    }
    unsafe {
        let dll_w = to_wide_null("crypt32.dll");
        let hmod = LoadLibraryW(PCWSTR(dll_w.as_ptr())).ok()?;
        let proc = GetProcAddress(hmod, PCSTR(c"CryptUnprotectData".as_ptr() as *const u8));
        let Some(pfn) = proc else {
            let _ = FreeLibrary(hmod);
            return None;
        };
        let unprotect: CryptUnprotectDataFn = std::mem::transmute(pfn);
        let in_blob = CryptoBlob {
            cb_data: cipher.len() as u32,
            pb_data: cipher.as_ptr() as *mut u8,
        };
        let entropy = CryptoBlob {
            cb_data: DPAPI_ENTROPY.len() as u32,
            pb_data: DPAPI_ENTROPY.as_ptr() as *mut u8,
        };
        let mut out_blob = CryptoBlob {
            cb_data: 0,
            pb_data: std::ptr::null_mut(),
        };
        let ok = unprotect(
            &in_blob,
            std::ptr::null_mut(),
            &entropy,
            std::ptr::null_mut(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        );
        let result = if ok != 0 && !out_blob.pb_data.is_null() {
            let slice = std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize);
            String::from_utf8(slice.to_vec()).ok()
        } else {
            None
        };
        if !out_blob.pb_data.is_null() {
            let _ = LocalFree(HLOCAL(out_blob.pb_data as *mut _));
        }
        let _ = FreeLibrary(hmod);
        result
    }
}

/// Verifies that `wallflow.exe` contains the embedded Win32 icon resource (ID 1)
/// matching the tray and window icon.
pub fn self_test_embedded_exe_icon() -> Result<(i32, i32), String> {
    use windows::Win32::Graphics::Gdi::{DeleteObject, GetObjectW, BITMAP};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, GetIconInfo, LoadImageW, HICON, ICONINFO, IMAGE_ICON, LR_DEFAULTCOLOR,
    };

    unsafe {
        let hinst = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW: {e}"))?;
        let h = LoadImageW(
            hinst,
            PCWSTR(std::ptr::without_provenance::<u16>(1)),
            IMAGE_ICON,
            32,
            32,
            LR_DEFAULTCOLOR,
        )
        .map_err(|e| format!("LoadImageW(ID=1): {e}"))?;
        if h.is_invalid() {
            return Err("LoadImageW returned invalid HICON".into());
        }
        let hicon = HICON(h.0);
        let mut ii = ICONINFO::default();
        let ok = GetIconInfo(hicon, &mut ii).is_ok();
        let mut bm = BITMAP::default();
        if ok && !ii.hbmColor.is_invalid() {
            let _ = GetObjectW(
                ii.hbmColor,
                std::mem::size_of::<BITMAP>() as i32,
                Some(&mut bm as *mut _ as *mut _),
            );
        }
        if !ii.hbmColor.is_invalid() {
            let _ = DeleteObject(ii.hbmColor);
        }
        if !ii.hbmMask.is_invalid() {
            let _ = DeleteObject(ii.hbmMask);
        }
        let _ = DestroyIcon(hicon);
        if bm.bmWidth != 32 || bm.bmHeight != 32 {
            return Err(format!("Unexpected embedded icon bitmap size {}x{}", bm.bmWidth, bm.bmHeight));
        }
        Ok((bm.bmWidth, bm.bmHeight))
    }
}

// ---- Accent sync (opt-in, restorable): Windows accent color <-> applied wallpaper ----

const DWM_KEY: &str = "Software\\Microsoft\\Windows\\DWM";
const ACCENT_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent";

fn reg_read_raw(sub: &str, name: &str) -> Option<(u32, Vec<u8>)> {
    use windows::Win32::System::Registry::REG_VALUE_TYPE;
    unsafe {
        let sub_w = to_wide_null(sub);
        let name_w = to_wide_null(name);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut size = 0u32;
        let mut ty = REG_VALUE_TYPE::default();
        let ok = RegQueryValueExW(hkey, PCWSTR(name_w.as_ptr()), None, Some(&mut ty), None, Some(&mut size))
            .is_ok();
        let result = if ok && size > 0 && size <= 4096 {
            let mut buf = vec![0u8; size as usize];
            if RegQueryValueExW(
                hkey,
                PCWSTR(name_w.as_ptr()),
                None,
                Some(&mut ty),
                Some(buf.as_mut_ptr()),
                Some(&mut size),
            )
            .is_ok()
            {
                buf.truncate(size as usize);
                Some((ty.0, buf))
            } else {
                None
            }
        } else {
            None
        };
        let _ = RegCloseKey(hkey);
        result
    }
}

fn reg_read_dword(sub: &str, name: &str) -> Option<u32> {
    let (ty, buf) = reg_read_raw(sub, name)?;
    if ty == windows::Win32::System::Registry::REG_DWORD.0 && buf.len() == 4 {
        Some(u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]))
    } else {
        None
    }
}

fn reg_read_binary(sub: &str, name: &str) -> Option<Vec<u8>> {
    let (ty, buf) = reg_read_raw(sub, name)?;
    (ty == windows::Win32::System::Registry::REG_BINARY.0).then_some(buf)
}

/// Writes (`Some`) or deletes (`None`) a value. `binary == false` means REG_DWORD.
fn reg_write_value(sub: &str, name: &str, data: Option<&[u8]>, binary: bool) {
    use windows::Win32::System::Registry::{REG_BINARY, REG_DWORD};
    unsafe {
        let sub_w = to_wide_null(sub);
        let name_w = to_wide_null(name);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()), 0, KEY_WRITE, &mut hkey).is_err() {
            return;
        }
        match data {
            Some(bytes) => {
                let ty = if binary { REG_BINARY } else { REG_DWORD };
                let _ = RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), 0, ty, Some(bytes));
            }
            None => {
                let _ = RegDeleteValueW(hkey, PCWSTR(name_w.as_ptr()));
            }
        }
        let _ = RegCloseKey(hkey);
    }
}

fn broadcast_immersive_color_change() {
    use windows::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE};
    let s = to_wide_null("ImmersiveColorSet");
    unsafe {
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(s.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            300,
            None,
        );
    }
}

pub fn read_windows_accent() -> crate::config::SavedWindowsAccent {
    crate::config::SavedWindowsAccent {
        dwm_accent_color: reg_read_dword(DWM_KEY, "AccentColor"),
        dwm_colorization_color: reg_read_dword(DWM_KEY, "ColorizationColor"),
        dwm_colorization_afterglow: reg_read_dword(DWM_KEY, "ColorizationAfterglow"),
        explorer_accent_color_menu: reg_read_dword(ACCENT_KEY, "AccentColorMenu"),
        explorer_start_color_menu: reg_read_dword(ACCENT_KEY, "StartColorMenu"),
        explorer_accent_palette: reg_read_binary(ACCENT_KEY, "AccentPalette"),
    }
}

/// Pure math: converts a 0..1 RGB accent into Windows' registry encodings.
/// Returns `(abgr_accent, abgr_start, argb_colorization, palette_32_bytes)`.
pub fn accent_registry_values(rgb: [f32; 4]) -> (u32, u32, u32, [u8; 32]) {
    let base = [
        (rgb[0].clamp(0.0, 1.0) * 255.0).round(),
        (rgb[1].clamp(0.0, 1.0) * 255.0).round(),
        (rgb[2].clamp(0.0, 1.0) * 255.0).round(),
    ];
    // 8 shades: 3 lighter, base, 3 darker, near-black. Each entry is R, G, B, 0x00.
    let shade = |f: f32| -> [u8; 3] {
        let mut out = [0u8; 3];
        for (i, c) in base.iter().enumerate() {
            let v = if f >= 0.0 { c + (255.0 - c) * f } else { c * (1.0 + f) };
            out[i] = v.round().clamp(0.0, 255.0) as u8;
        }
        out
    };
    let factors = [0.60_f32, 0.40, 0.20, 0.0, -0.25, -0.45, -0.65, -0.82];
    let mut palette = [0u8; 32];
    let mut shades = [[0u8; 3]; 8];
    for (i, f) in factors.iter().enumerate() {
        let s = shade(*f);
        shades[i] = s;
        palette[i * 4] = s[0];
        palette[i * 4 + 1] = s[1];
        palette[i * 4 + 2] = s[2];
        palette[i * 4 + 3] = 0x00;
    }
    let abgr = |s: [u8; 3]| 0xFF00_0000 | ((s[2] as u32) << 16) | ((s[1] as u32) << 8) | s[0] as u32;
    let b = shades[3];
    let argb = 0xC400_0000 | ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
    (abgr(b), abgr(shades[5]), argb, palette)
}

pub fn apply_windows_accent_rgb(rgb: [f32; 4]) {
    let (abgr, start, argb, palette) = accent_registry_values(rgb);
    reg_write_value(ACCENT_KEY, "AccentPalette", Some(&palette), true);
    reg_write_value(ACCENT_KEY, "AccentColorMenu", Some(&abgr.to_le_bytes()), false);
    reg_write_value(ACCENT_KEY, "StartColorMenu", Some(&start.to_le_bytes()), false);
    reg_write_value(DWM_KEY, "AccentColor", Some(&abgr.to_le_bytes()), false);
    reg_write_value(DWM_KEY, "ColorizationColor", Some(&argb.to_le_bytes()), false);
    reg_write_value(DWM_KEY, "ColorizationAfterglow", Some(&argb.to_le_bytes()), false);
    broadcast_immersive_color_change();
}

/// Writes back the exact saved values (deleting any that did not exist before).
pub fn restore_windows_accent(saved: &crate::config::SavedWindowsAccent) {
    let d = |v: Option<u32>| v.map(|x| x.to_le_bytes());
    reg_write_value(ACCENT_KEY, "AccentPalette", saved.explorer_accent_palette.as_deref(), true);
    reg_write_value(ACCENT_KEY, "AccentColorMenu", d(saved.explorer_accent_color_menu).as_ref().map(|b| &b[..]), false);
    reg_write_value(ACCENT_KEY, "StartColorMenu", d(saved.explorer_start_color_menu).as_ref().map(|b| &b[..]), false);
    reg_write_value(DWM_KEY, "AccentColor", d(saved.dwm_accent_color).as_ref().map(|b| &b[..]), false);
    reg_write_value(DWM_KEY, "ColorizationColor", d(saved.dwm_colorization_color).as_ref().map(|b| &b[..]), false);
    reg_write_value(
        DWM_KEY,
        "ColorizationAfterglow",
        d(saved.dwm_colorization_afterglow).as_ref().map(|b| &b[..]),
        false,
    );
    broadcast_immersive_color_change();
}

/// Called (off the UI thread) after a wallpaper transition finishes. No-op unless the user
/// enabled Accent sync. Snapshots the original Windows accent into config.json exactly once.
pub fn sync_windows_accent_if_enabled(accent: [f32; 4]) {
    let cfg = AppConfig::load();
    if !cfg.feature_accent_sync {
        return;
    }
    if cfg.saved_windows_accent.is_none() {
        let snap = read_windows_accent();
        AppConfig::update_on_disk(|disk| {
            if disk.saved_windows_accent.is_none() {
                disk.saved_windows_accent = Some(snap);
            }
        });
    }
    apply_windows_accent_rgb(accent);
}

/// Pure self-test of the accent encodings (never touches the live registry).
pub fn self_test_accent_color_conversion() -> Result<(), String> {
    // #7AA2F7 -> R=0x7A G=0xA2 B=0xF7
    let (abgr, start, argb, pal) = accent_registry_values([122.0 / 255.0, 162.0 / 255.0, 247.0 / 255.0, 1.0]);
    if abgr != 0xFFF7_A27A {
        return Err(format!("ABGR mismatch: {abgr:08X}"));
    }
    if argb != 0xC47A_A2F7 {
        return Err(format!("ARGB mismatch: {argb:08X}"));
    }
    if pal[12..16] != [0x7A, 0xA2, 0xF7, 0x00] {
        return Err(format!("Palette base entry mismatch: {:?}", &pal[12..16]));
    }
    // Lighter shades must be brighter, darker shades darker, alpha bytes zero.
    let lum = |i: usize| pal[i * 4] as u32 + pal[i * 4 + 1] as u32 + pal[i * 4 + 2] as u32;
    for i in 0..7 {
        if lum(i) < lum(i + 1) {
            return Err(format!("Palette not ordered light->dark at {i}"));
        }
        if pal[i * 4 + 3] != 0 {
            return Err("Palette alpha byte not zero".into());
        }
    }
    let s5 = [pal[20], pal[21], pal[22]];
    let expect_start = 0xFF00_0000 | ((s5[2] as u32) << 16) | ((s5[1] as u32) << 8) | s5[0] as u32;
    if start != expect_start {
        return Err("StartColorMenu does not match palette shade 5".into());
    }
    // Saved-accent JSON round trip (including absent values) must be exact.
    let saved = crate::config::SavedWindowsAccent {
        dwm_accent_color: Some(0xFFD7_7800),
        dwm_colorization_color: None,
        dwm_colorization_afterglow: Some(0xC400_78D7),
        explorer_accent_color_menu: Some(0xFFD7_7800),
        explorer_start_color_menu: None,
        explorer_accent_palette: Some(pal.to_vec()),
    };
    let json = serde_json::to_string(&saved).map_err(|e| e.to_string())?;
    let back: crate::config::SavedWindowsAccent = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    if back != saved {
        return Err("SavedWindowsAccent JSON round trip mismatch".into());
    }
    Ok(())
}

// ---- Procedural Whisper-Quiet UI Micro-Sounds (OFF by default, zero crates, 0 cost when off) ----

#[derive(Clone, Copy)]
pub enum UiSound {
    Tick,
    Apply,
}

pub fn build_wav_pcm16(sample_rate: u32, samples: &[i16]) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36 + data_bytes;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // Mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

fn synth_ui_sound(kind: UiSound) -> Vec<u8> {
    let sr = 22_050u32;
    let samples: Vec<i16> = match kind {
        UiSound::Tick => {
            // 14 ms soft damped tactile glass tick
            let n = (sr as f32 * 0.014) as usize;
            (0..n)
                .map(|i| {
                    let t = i as f32 / sr as f32;
                    let env = (-t * 280.0).exp() * (t / 0.0012).min(1.0);
                    let sig = (t * std::f32::consts::TAU * 1160.0).sin() * 0.72
                        + (t * std::f32::consts::TAU * 2320.0).sin() * 0.28;
                    (sig * env * 3600.0).clamp(-32767.0, 32767.0) as i16
                })
                .collect()
        }
        UiSound::Apply => {
            // 58 ms gentle harmonic air chime
            let n = (sr as f32 * 0.058) as usize;
            (0..n)
                .map(|i| {
                    let t = i as f32 / sr as f32;
                    let env = (-t * 68.0).exp() * (t / 0.004).min(1.0);
                    let sig = (t * std::f32::consts::TAU * 523.25).sin() * 0.62
                        + (t * std::f32::consts::TAU * 783.99).sin() * 0.38;
                    (sig * env * 4200.0).clamp(-32767.0, 32767.0) as i16
                })
                .collect()
        }
    };
    build_wav_pcm16(sr, &samples)
}

/// Plays a whisper-quiet procedural sound asynchronously via `winmm.dll` (no-op when disabled).
pub fn play_ui_sound(enabled: bool, kind: UiSound) {
    if !enabled {
        return;
    }
    use std::sync::OnceLock;
    type PlaySoundWFn = unsafe extern "system" fn(*const u8, isize, u32) -> i32;
    static PLAY_FN: OnceLock<Option<PlaySoundWFn>> = OnceLock::new();
    static WAV_TICK: OnceLock<Vec<u8>> = OnceLock::new();
    static WAV_APPLY: OnceLock<Vec<u8>> = OnceLock::new();

    let Some(play_fn) = *PLAY_FN.get_or_init(|| unsafe {
        let dll = to_wide_null("winmm.dll");
        let hmod = LoadLibraryW(PCWSTR(dll.as_ptr())).ok()?;
        let p = GetProcAddress(hmod, PCSTR(c"PlaySoundW".as_ptr() as *const u8))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, PlaySoundWFn>(p))
    }) else {
        return;
    };

    let buf = match kind {
        UiSound::Tick => WAV_TICK.get_or_init(|| synth_ui_sound(UiSound::Tick)),
        UiSound::Apply => WAV_APPLY.get_or_init(|| synth_ui_sound(UiSound::Apply)),
    };
    // SND_ASYNC (0x1) | SND_NODEFAULT (0x2) | SND_MEMORY (0x4)
    unsafe {
        let _ = play_fn(buf.as_ptr(), 0, 0x0001 | 0x0002 | 0x0004);
    }
}

// ---- Live Desktop Theme IPC (`theme_state.json` + `Local\WallFlow.WallpaperChanged`) ----

pub fn format_theme_palette_hex(accent: [f32; 4]) -> (String, [String; 5]) {
    let (_, _, _, pal) = accent_registry_values(accent);
    let hex_at = |i: usize| format!("#{:02X}{:02X}{:02X}", pal[i * 4], pal[i * 4 + 1], pal[i * 4 + 2]);
    let main_hex = hex_at(3);
    let palette = [hex_at(1), hex_at(3), hex_at(4), hex_at(6), hex_at(7)];
    (main_hex, palette)
}

// ---- Wallpaper Palette Extraction & Export (JSON + Windows Terminal Color Scheme) ----

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WallpaperPalette {
    pub source_wallpaper: String,
    pub scheme_name: String,
    pub is_dark: bool,
    pub background: String,
    pub foreground: String,
    pub cursor_color: String,
    pub selection_background: String,
    pub accent: String,
    pub swatches: [String; 5],
    pub ansi: [String; 16],
}

fn rgb_to_hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

fn mix_rgb_u8(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        ((a[0] as f32) * (1.0 - t) + (b[0] as f32) * t).round().clamp(0.0, 255.0) as u8,
        ((a[1] as f32) * (1.0 - t) + (b[1] as f32) * t).round().clamp(0.0, 255.0) as u8,
        ((a[2] as f32) * (1.0 - t) + (b[2] as f32) * t).round().clamp(0.0, 255.0) as u8,
    ]
}

fn rgb_dist_sq(a: [u8; 3], b: [u8; 3]) -> i32 {
    let dr = a[0] as i32 - b[0] as i32;
    let dg = a[1] as i32 - b[1] as i32;
    let db = a[2] as i32 - b[2] as i32;
    dr * dr + dg * dg + db * db
}

/// Extracts a cohesive 5-swatch palette and harmonized 16-color ANSI terminal scheme from a wallpaper.
pub fn extract_wallpaper_palette(img: &RgbaImage, source_path: &Path) -> WallpaperPalette {
    let accent_f = extract_vibrant_accent(img);
    let accent_rgb = [
        (accent_f[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (accent_f[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (accent_f[2].clamp(0.0, 1.0) * 255.0).round() as u8,
    ];

    let (w, h) = (img.width as usize, img.height as usize);
    let mut sum_r = 0u64;
    let mut sum_g = 0u64;
    let mut sum_b = 0u64;
    let mut count = 0u64;

    // 4-bit-per-channel color histogram (4096 buckets) to pull 5 visually distinct swatches.
    let mut buckets: std::collections::HashMap<u16, (u64, u64, u64, u32)> =
        std::collections::HashMap::new();

    if w > 0 && h > 0 && img.pixels.len() >= w * h * 4 {
        let sx = (w / 24).max(1);
        let sy = (h / 16).max(1);
        let mut y = sy / 2;
        while y < h {
            let mut x = sx / 2;
            while x < w {
                let i = (y * w + x) * 4;
                let r = img.pixels[i];
                let g = img.pixels[i + 1];
                let b = img.pixels[i + 2];
                sum_r += r as u64;
                sum_g += g as u64;
                sum_b += b as u64;
                count += 1;
                let key = (((r as u16) >> 4) << 8) | (((g as u16) >> 4) << 4) | ((b as u16) >> 4);
                let e = buckets.entry(key).or_insert((0, 0, 0, 0));
                e.0 += r as u64;
                e.1 += g as u64;
                e.2 += b as u64;
                e.3 += 1;
                x += sx;
            }
            y += sy;
        }
    }

    let avg_rgb = match (
        sum_r.checked_div(count),
        sum_g.checked_div(count),
        sum_b.checked_div(count),
    ) {
        (Some(r), Some(g), Some(b)) => [r as u8, g as u8, b as u8],
        _ => accent_rgb,
    };
    let avg_lum = (0.299 * avg_rgb[0] as f32 + 0.587 * avg_rgb[1] as f32 + 0.114 * avg_rgb[2] as f32)
        / 255.0;
    let is_dark = avg_lum < 0.72;

    // Score candidate clusters by frequency weighted by subtle saturation preference
    let mut ranked: Vec<(f32, [u8; 3])> = buckets
        .into_values()
        .map(|(sr, sg, sb, n)| {
            let rgb = [(sr / n as u64) as u8, (sg / n as u64) as u8, (sb / n as u64) as u8];
            let max_c = rgb[0].max(rgb[1]).max(rgb[2]) as f32;
            let min_c = rgb[0].min(rgb[1]).min(rgb[2]) as f32;
            let sat = if max_c > 1.0 { (max_c - min_c) / max_c } else { 0.0 };
            let score = (n as f32).sqrt() * (0.45 + sat * 1.65);
            (score, rgb)
        })
        .collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));

    let mut picked: Vec<[u8; 3]> = vec![accent_rgb];
    for min_dist in [68i32, 42, 24] {
        let thresh = min_dist * min_dist;
        for &(_, rgb) in &ranked {
            if picked.len() >= 5 {
                break;
            }
            if picked.iter().all(|&p| rgb_dist_sq(p, rgb) >= thresh) {
                picked.push(rgb);
            }
        }
    }
    let (_, fallback_shades) = format_theme_palette_hex(accent_f);
    let mut swatches = fallback_shades;
    for (i, rgb) in picked.into_iter().take(5).enumerate() {
        swatches[i] = rgb_to_hex(rgb);
    }

    // Harmonized dark terminal background tinted gently with the wallpaper's average/accent mood.
    let (bg_rgb, fg_rgb, sel_rgb) = if is_dark {
        let bg = mix_rgb_u8([13, 16, 23], avg_rgb, 0.14);
        let fg = mix_rgb_u8([232, 236, 244], accent_rgb, 0.06);
        let sel = mix_rgb_u8([36, 44, 62], accent_rgb, 0.34);
        (bg, fg, sel)
    } else {
        let bg = mix_rgb_u8([246, 248, 252], avg_rgb, 0.08);
        let fg = mix_rgb_u8([26, 31, 44], avg_rgb, 0.10);
        let sel = mix_rgb_u8([210, 222, 244], accent_rgb, 0.28);
        (bg, fg, sel)
    };

    // Base 16-color ANSI scheme gently harmonized toward wallpaper accent (keeps semantic readability)
    let base_ansi: [[u8; 3]; 16] = if is_dark {
        [
            mix_rgb_u8([24, 28, 38], bg_rgb, 0.45),     // black
            mix_rgb_u8([247, 118, 142], accent_rgb, 0.12), // red
            mix_rgb_u8([115, 218, 162], accent_rgb, 0.12), // green
            mix_rgb_u8([224, 175, 104], accent_rgb, 0.12), // yellow
            mix_rgb_u8([122, 162, 247], accent_rgb, 0.38), // blue
            mix_rgb_u8([187, 154, 247], accent_rgb, 0.22), // purple
            mix_rgb_u8([125, 207, 255], accent_rgb, 0.22), // cyan
            mix_rgb_u8([192, 202, 220], accent_rgb, 0.06), // white
            mix_rgb_u8([86, 95, 120], accent_rgb, 0.14),   // brightBlack
            mix_rgb_u8([255, 143, 166], accent_rgb, 0.12), // brightRed
            mix_rgb_u8([142, 232, 184], accent_rgb, 0.12), // brightGreen
            mix_rgb_u8([242, 200, 132], accent_rgb, 0.12), // brightYellow
            mix_rgb_u8([150, 186, 255], accent_rgb, 0.38), // brightBlue
            mix_rgb_u8([206, 176, 255], accent_rgb, 0.22), // brightPurple
            mix_rgb_u8([158, 224, 255], accent_rgb, 0.22), // brightCyan
            [244, 247, 252],                                // brightWhite
        ]
    } else {
        [
            [30, 36, 48],
            mix_rgb_u8([198, 48, 76], accent_rgb, 0.10),
            mix_rgb_u8([28, 138, 84], accent_rgb, 0.10),
            mix_rgb_u8([168, 114, 20], accent_rgb, 0.10),
            mix_rgb_u8([42, 94, 212], accent_rgb, 0.32),
            mix_rgb_u8([124, 68, 204], accent_rgb, 0.18),
            mix_rgb_u8([18, 128, 168], accent_rgb, 0.18),
            [110, 118, 136],
            [94, 102, 120],
            mix_rgb_u8([218, 66, 94], accent_rgb, 0.10),
            mix_rgb_u8([36, 160, 98], accent_rgb, 0.10),
            mix_rgb_u8([188, 130, 28], accent_rgb, 0.10),
            mix_rgb_u8([64, 116, 232], accent_rgb, 0.32),
            mix_rgb_u8([148, 92, 226], accent_rgb, 0.18),
            mix_rgb_u8([28, 152, 192], accent_rgb, 0.18),
            [22, 26, 36],
        ]
    };

    let ansi = std::array::from_fn(|i| rgb_to_hex(base_ansi[i]));

    WallpaperPalette {
        source_wallpaper: source_path.to_string_lossy().into_owned(),
        scheme_name: "Tayf Wallpaper".into(),
        is_dark,
        background: rgb_to_hex(bg_rgb),
        foreground: rgb_to_hex(fg_rgb),
        cursor_color: rgb_to_hex(accent_rgb),
        selection_background: rgb_to_hex(sel_rgb),
        accent: rgb_to_hex(accent_rgb),
        swatches,
        ansi,
    }
}

/// Decodes `path` at 256 px and extracts a `WallpaperPalette`.
pub fn extract_palette_from_file(path: &Path) -> Result<WallpaperPalette, String> {
    if !path.is_file() {
        return Err("Wallpaper file not found.".into());
    }
    let img = decode_image_file_wic(path, 256)
        .ok_or_else(|| "Could not decode wallpaper image.".to_string())?;
    Ok(extract_wallpaper_palette(&img, path))
}

/// Builds a standard Windows Terminal color scheme JSON object from `pal`.
pub fn palette_to_windows_terminal_scheme(pal: &WallpaperPalette) -> serde_json::Value {
    serde_json::json!({
        "name": pal.scheme_name,
        "background": pal.background,
        "foreground": pal.foreground,
        "cursorColor": pal.cursor_color,
        "selectionBackground": pal.selection_background,
        "black": pal.ansi[0],
        "red": pal.ansi[1],
        "green": pal.ansi[2],
        "yellow": pal.ansi[3],
        "blue": pal.ansi[4],
        "purple": pal.ansi[5],
        "cyan": pal.ansi[6],
        "white": pal.ansi[7],
        "brightBlack": pal.ansi[8],
        "brightRed": pal.ansi[9],
        "brightGreen": pal.ansi[10],
        "brightYellow": pal.ansi[11],
        "brightBlue": pal.ansi[12],
        "brightPurple": pal.ansi[13],
        "brightCyan": pal.ansi[14],
        "brightWhite": pal.ansi[15],
    })
}

/// Atomically exports `pal` (including its ready-to-paste `windows_terminal_scheme`) to a JSON file.
pub fn export_palette_json_to_path(pal: &WallpaperPalette, dest: &Path) -> Result<(), String> {
    let payload = serde_json::json!({
        "format": "tayf-palette-v1",
        "source_wallpaper": pal.source_wallpaper,
        "is_dark": pal.is_dark,
        "accent": pal.accent,
        "swatches": pal.swatches,
        "background": pal.background,
        "foreground": pal.foreground,
        "cursor_color": pal.cursor_color,
        "selection_background": pal.selection_background,
        "ansi": pal.ansi,
        "windows_terminal_scheme": palette_to_windows_terminal_scheme(pal),
    });
    let text = serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?;
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    let tmp = dest.with_extension(format!("json.{}", unique_tmp_suffix()));
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    if let Err(e) = fs::rename(&tmp, dest) {
        let _ = fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(())
}

/// Locates the user's Windows Terminal `settings.json` (Store, Preview, or unpackaged).
pub fn detect_windows_terminal_settings_path() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    let base = PathBuf::from(local);
    let candidates = [
        base.join("Packages")
            .join("Microsoft.WindowsTerminal_8wekyb3d8bbwe")
            .join("LocalState")
            .join("settings.json"),
        base.join("Packages")
            .join("Microsoft.WindowsTerminalPreview_8wekyb3d8bbwe")
            .join("LocalState")
            .join("settings.json"),
        base.join("Microsoft")
            .join("Windows Terminal")
            .join("settings.json"),
    ];
    candidates.into_iter().find(|p| p.is_file())
}

/// Strips UTF-8 BOM, `//` and `/* */` comments, and trailing commas from JSONC while preserving strings.
fn strip_jsonc_for_serde(raw: &str) -> String {
    let s = raw.trim_start_matches('\u{FEFF}');
    let bytes = s.as_bytes();
    let mut no_comments = String::with_capacity(s.len());
    let mut i = 0usize;
    let mut in_str = false;
    let mut escaped = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            let ch = s[i..].chars().next().unwrap();
            no_comments.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
            i += ch.len_utf8();
            continue;
        }
        if b == b'"' {
            in_str = true;
            no_comments.push('"');
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        let ch = s[i..].chars().next().unwrap();
        no_comments.push(ch);
        i += ch.len_utf8();
    }

    // Strip trailing commas before `}` or `]` outside strings.
    let nb = no_comments.as_bytes();
    let mut out = String::with_capacity(no_comments.len());
    let mut j = 0usize;
    let mut in_s = false;
    let mut esc = false;
    while j < nb.len() {
        let ch = no_comments[j..].chars().next().unwrap();
        if in_s {
            out.push(ch);
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_s = false;
            }
            j += ch.len_utf8();
            continue;
        }
        if ch == '"' {
            in_s = true;
            out.push('"');
            j += 1;
            continue;
        }
        if ch == ',' {
            let mut k = j + 1;
            while k < nb.len() && nb[k].is_ascii_whitespace() {
                k += 1;
            }
            if k < nb.len() && (nb[k] == b'}' || nb[k] == b']') {
                j += 1;
                continue;
            }
        }
        out.push(ch);
        j += ch.len_utf8();
    }
    out
}

/// Safely backs up `wt_settings_path` first, then upserts `pal`'s color scheme into `"schemes"`.
/// Never modifies or deletes other user schemes or profiles. Returns the backup file path.
pub fn install_windows_terminal_scheme(
    wt_settings_path: &Path,
    pal: &WallpaperPalette,
) -> Result<PathBuf, String> {
    if !wt_settings_path.is_file() {
        return Err("Windows Terminal settings.json not found.".into());
    }
    let orig_bytes = fs::read(wt_settings_path).map_err(|e| format!("Read failed: {e}"))?;
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let file_name = wt_settings_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("settings.json");
    let backup_path = wt_settings_path.with_file_name(format!("{file_name}.tayf.{ts}.bak"));
    fs::write(&backup_path, &orig_bytes).map_err(|e| format!("Backup failed: {e}"))?;

    let raw_str = String::from_utf8(orig_bytes)
        .map_err(|_| "Windows Terminal settings.json is not valid UTF-8.".to_string())?;
    let cleaned = strip_jsonc_for_serde(&raw_str);
    let mut root: serde_json::Value =
        serde_json::from_str(&cleaned).map_err(|e| format!("Invalid JSON in settings.json: {e}"))?;
    let obj = root
        .as_object_mut()
        .ok_or_else(|| "Windows Terminal settings.json root is not a JSON object.".to_string())?;

    let scheme_val = palette_to_windows_terminal_scheme(pal);
    let schemes = obj
        .entry("schemes")
        .or_insert_with(|| serde_json::Value::Array(Vec::new()));
    let arr = schemes
        .as_array_mut()
        .ok_or_else(|| "Windows Terminal \"schemes\" field is not an array.".to_string())?;

    if let Some(existing) = arr.iter_mut().find(|entry| {
        entry
            .get("name")
            .and_then(|n| n.as_str())
            .is_some_and(|n| n.eq_ignore_ascii_case(&pal.scheme_name))
    }) {
        *existing = scheme_val;
    } else {
        arr.push(scheme_val);
    }

    let formatted = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    let tmp = wt_settings_path.with_file_name(format!("{file_name}.{}", unique_tmp_suffix()));
    fs::write(&tmp, formatted).map_err(|e| format!("Write temp failed: {e}"))?;
    if let Err(e) = fs::rename(&tmp, wt_settings_path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Atomic replace failed (backup preserved): {e}"));
    }
    Ok(backup_path)
}

/// Atomically publishes the latest applied wallpaper + 5-color palette to `%LOCALAPPDATA%\WallFlow\theme_state.json`
/// and signals `Local\WallFlow.WallpaperChanged` so external widgets/terminals can re-theme in real time.
pub fn emit_live_theme_ipc(wallpaper_path: &Path, accent: [f32; 4]) {
    use windows::Win32::System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE};
    let (accent_hex, palette_hex) = format_theme_palette_hex(accent);
    let unix_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let payload = serde_json::json!({
        "wallpaper_path": wallpaper_path.to_string_lossy(),
        "accent_hex": accent_hex,
        "palette_hex": palette_hex,
        "applied_unix_ms": unix_ms,
    });
    let dir = AppConfig::cache_dir();
    let _ = fs::create_dir_all(&dir);
    let target = dir.join("theme_state.json");
    let tmp = dir.join(format!("theme_state.{}.tmp", unique_tmp_suffix()));
    if let Ok(text) = serde_json::to_string_pretty(&payload) {
        if fs::write(&tmp, text).is_ok() {
            let _ = fs::rename(&tmp, &target);
        }
    }
    for ev_str in ["Local\\Tayf.WallpaperChanged", "Local\\WallFlow.WallpaperChanged"] {
        let ev_name = to_wide_null(ev_str);
        unsafe {
            if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(ev_name.as_ptr())) {
                let _ = SetEvent(ev);
                let _ = windows::Win32::Foundation::CloseHandle(ev);
            }
        }
    }
}

// ---- Custom Global Hotkey Parser (e.g. "Alt+W", "Ctrl+Shift+Space", "Alt+F9") ----

/// Parses a human-readable hotkey string into `(win32_mod_flags, vk_code)`.
/// Mod flags match Win32 `MOD_ALT=1, MOD_CONTROL=2, MOD_SHIFT=4, MOD_WIN=8`.
pub fn parse_hotkey_spec(spec: &str) -> Option<(u32, u32)> {
    let mut mods = 0u32;
    let mut vk: Option<u32> = None;
    for raw in spec.split('+') {
        let tok = raw.trim().to_ascii_uppercase();
        if tok.is_empty() {
            continue;
        }
        match tok.as_str() {
            "ALT" => mods |= 0x0001,
            "CTRL" | "CONTROL" => mods |= 0x0002,
            "SHIFT" => mods |= 0x0004,
            "WIN" | "SUPER" | "META" => mods |= 0x0008,
            "SPACE" => vk = Some(0x20),
            "LEFT" => vk = Some(0x25),
            "UP" => vk = Some(0x26),
            "RIGHT" => vk = Some(0x27),
            "DOWN" => vk = Some(0x28),
            s if s.len() == 1 => {
                let b = s.as_bytes()[0];
                if b.is_ascii_uppercase() || b.is_ascii_digit() {
                    vk = Some(b as u32);
                } else {
                    return None;
                }
            }
            s if s.starts_with('F') => {
                let n: u32 = s[1..].parse().ok()?;
                if (1..=12).contains(&n) {
                    vk = Some(0x70 + (n - 1));
                } else {
                    return None;
                }
            }
            _ => return None,
        }
    }
    let key = vk?;
    if mods == 0 {
        return None;
    }
    Some((mods, key))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyStatus {
    Ok,
    InvalidSyntax,
    DuplicateBinding,
    ReservedSystem(&'static str),
    InUseByAnotherApp,
}

/// Checks whether `(mods, vk)` collides with critical Windows system or universal clipboard shortcuts.
pub fn is_reserved_windows_hotkey(mods: u32, vk: u32) -> Option<&'static str> {
    const MOD_ALT: u32 = 0x0001;
    const MOD_CTRL: u32 = 0x0002;
    const MOD_WIN: u32 = 0x0008;

    if mods == MOD_ALT && vk == 0x73 {
        return Some("Alt+F4 (Close window)");
    }
    if mods == MOD_ALT && vk == 0x20 {
        return Some("Alt+Space (Window menu)");
    }
    if mods == MOD_WIN && matches!(vk, 0x4C | 0x44 | 0x45 | 0x52 | 0x53 | 0x58) {
        return Some("Windows shell shortcut");
    }
    if mods == MOD_CTRL && matches!(vk, 0x41 | 0x43 | 0x46 | 0x53 | 0x56 | 0x58 | 0x5A) {
        return Some("Standard Ctrl+edit shortcut");
    }
    None
}

/// Pure, deterministic validation for a hotkey string against syntax, reserved system bindings,
/// and duplicate collisions with `other_spec`.
pub fn check_hotkey_validation(spec: &str, other_spec: &str) -> HotkeyStatus {
    let Some((mods, vk)) = parse_hotkey_spec(spec) else {
        return HotkeyStatus::InvalidSyntax;
    };
    if let Some(reason) = is_reserved_windows_hotkey(mods, vk) {
        return HotkeyStatus::ReservedSystem(reason);
    }
    if let Some((om, ovk)) = parse_hotkey_spec(other_spec) {
        if mods == om && vk == ovk {
            return HotkeyStatus::DuplicateBinding;
        }
    }
    HotkeyStatus::Ok
}

/// Probes Win32 `RegisterHotKey` ephemerally and immediately unregisters it to detect whether
/// another running application currently holds `spec`.
pub fn probe_os_hotkey_available(spec: &str) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT,
    };
    let Some((mods, vk)) = parse_hotkey_spec(spec) else {
        return false;
    };
    const PROBE_ID: i32 = 0x5446_5052;
    unsafe {
        if RegisterHotKey(
            None,
            PROBE_ID,
            HOT_KEY_MODIFIERS(mods) | MOD_NOREPEAT,
            vk,
        )
        .is_ok()
        {
            let _ = UnregisterHotKey(None, PROBE_ID);
            true
        } else {
            false
        }
    }
}

// ---- Windows 11 DWM Opaque Titlebar & Border Sync ----

/// Synchronizes the native Windows 11 titlebar, caption fill, and border hairline on this
/// process's opaque Settings window (`Dark`, `OLED Dark`, or `Light`).
/// Returns `true` when the visible Settings `HWND` was found and updated.
pub fn apply_settings_window_dwm_theme(theme: crate::config::SettingsTheme) -> bool {
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

    struct FindCtx {
        pid: u32,
        found: HWND,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut FindCtx);
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == ctx.pid {
            let mut wr = RECT::default();
            if GetWindowRect(hwnd, &mut wr).is_ok() && (wr.right - wr.left) >= 400 {
                ctx.found = hwnd;
                return BOOL(0);
            }
        }
        BOOL(1)
    }

    let mut ctx = FindCtx {
        pid: std::process::id(),
        found: HWND::default(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut _ as isize));
        if ctx.found.0.is_null() {
            return false;
        }
        let hwnd = ctx.found;
        let tok = crate::theme::ThemeTokens::from_config(theme, crate::config::AccentPreset::SpectralIndigo);
        let is_dark = BOOL(if tok.is_light { 0 } else { 1 });
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &is_dark as *const _ as *const _,
            std::mem::size_of::<BOOL>() as u32,
        );
        let caption_col = tok.dwm_caption.to_win32_bgr();
        let border_col = tok.dwm_border.to_win32_bgr();
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR,
            &caption_col as *const _ as *const _,
            std::mem::size_of::<u32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border_col as *const _ as *const _,
            std::mem::size_of::<u32>() as u32,
        );
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_parser_accepts_valid_and_rejects_unmodified() {
        assert_eq!(parse_hotkey_spec("Alt+W"), Some((0x0001, b'W' as u32)));
        assert_eq!(
            parse_hotkey_spec("Ctrl+Shift+Space"),
            Some((0x0002 | 0x0004, 0x20))
        );
        assert_eq!(parse_hotkey_spec("Alt+F9"), Some((0x0001, 0x78)));
        assert_eq!(parse_hotkey_spec("Win+Alt+Right"), Some((0x0008 | 0x0001, 0x27)));
        assert_eq!(parse_hotkey_spec("W"), None);
        assert_eq!(parse_hotkey_spec("Alt+F13"), None);
        assert_eq!(parse_hotkey_spec(""), None);
    }

    #[test]
    fn wav_builder_emits_valid_pcm16_header() {
        let samples = [0i16, 1200, -1200, 300];
        let wav = build_wav_pcm16(22_050, &samples);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(wav.len(), 44 + samples.len() * 2);
    }

    #[test]
    fn theme_palette_hex_formats_five_rrggbb_entries() {
        let (main_hex, pal) = format_theme_palette_hex([0.478, 0.635, 0.969, 1.0]);
        assert_eq!(main_hex.len(), 7);
        assert!(main_hex.starts_with('#'));
        assert_eq!(pal.len(), 5);
        for c in &pal {
            assert_eq!(c.len(), 7);
            assert!(c.starts_with('#'));
            assert!(c[1..].chars().all(|ch| ch.is_ascii_hexdigit()));
        }
    }

    #[test]
    fn wft3_compressed_thumb_roundtrip_beats_raw_rgba_size() {
        let _com = ComGuard::new();
        let wic = WicDecoderSession::new().expect("WIC factory");
        let (w, h) = (320u32, 180u32);
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                pixels[i] = ((x * 255) / w) as u8;
                pixels[i + 1] = ((y * 255) / h) as u8;
                pixels[i + 2] = 160;
                pixels[i + 3] = 255;
            }
        }
        let img = RgbaImage {
            width: w,
            height: h,
            orig_width: 3840,
            orig_height: 2160,
            pixels,
        };
        let accent = [0.25, 0.55, 0.92, 1.0];
        let raw_rgba_len = img.pixels.len() + 36;
        let wft3 = serialize_wft3(&wic.factory, &img, accent).expect("serialize WFT3");
        assert!(
            wft3.len() * 8 < raw_rgba_len,
            "expected >=8x compression, got {} vs raw {}",
            wft3.len(),
            raw_rgba_len
        );
        let (decoded, dec_accent) = parse_wft3(&wic.factory, &wft3).expect("parse WFT3");
        assert_eq!(decoded.width, w);
        assert_eq!(decoded.height, h);
        assert_eq!(decoded.orig_width, 3840);
        assert_eq!(decoded.orig_height, 2160);
        assert_eq!(dec_accent, accent);
    }

    #[test]
    fn prune_dir_to_max_bytes_evicts_oldest_files_first() {
        let dir = std::env::temp_dir().join(format!("tayf_prune_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for i in 0..5 {
            fs::write(dir.join(format!("f{i}.wft")), vec![b'x'; 2000]).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        let removed = prune_dir_to_max_bytes(&dir, 5000);
        assert!(removed >= 2);
        let remaining_bytes: u64 = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter_map(|e| e.metadata().ok().map(|m| m.len()))
            .sum();
        assert!(remaining_bytes <= 5000);
        assert!(dir.join("f4.wft").exists(), "newest file should survive eviction");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wallhaven_disk_cache_roundtrip_and_sanitization() {
        let dir = std::env::temp_dir().join(format!("tayf_whcache_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let fake_jpg = b"\xFF\xD8\xFF\xE0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00";
        save_wallhaven_disk_cache_in(&dir, "t_6l7zpl", fake_jpg);
        assert_eq!(load_wallhaven_disk_cache_in(&dir, "t_6l7zpl").as_deref(), Some(&fake_jpg[..]));
        // Traversal and invalid magic must be rejected
        save_wallhaven_disk_cache_in(&dir, "../evil", fake_jpg);
        assert!(load_wallhaven_disk_cache_in(&dir, "../evil").is_none());
        save_wallhaven_disk_cache_in(&dir, "t_html", b"<html>not an image</html>");
        assert!(load_wallhaven_disk_cache_in(&dir, "t_html").is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn game_battery_pause_logic_respects_flags() {
        assert!(!evaluate_game_battery_pause(false, false, true, true));
        assert!(evaluate_game_battery_pause(true, false, true, false));
        assert!(!evaluate_game_battery_pause(true, false, false, true));
        assert!(evaluate_game_battery_pause(false, true, false, true));
        assert!(evaluate_game_battery_pause(true, true, true, true));
    }

    #[test]
    fn duplicate_finder_groups_exact_matches_and_ignores_same_size_different_content() {
        let dir = std::env::temp_dir().join(format!("tayf_dup_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let payload_a = vec![0xAAu8; 4096];
        let mut payload_b = vec![0xAAu8; 4096];
        payload_b[2048] = 0x55; // Same length, different byte!
        let payload_c = vec![0xCCu8; 2048];

        fs::write(dir.join("img1.jpg"), &payload_a).unwrap();
        fs::write(dir.join("img1_copy.jpg"), &payload_a).unwrap();
        fs::write(dir.join("img_same_size_diff.jpg"), &payload_b).unwrap();
        fs::write(dir.join("unique.png"), &payload_c).unwrap();

        let groups = find_exact_duplicate_images(&dir.to_string_lossy());
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].size_bytes, 4096);
        assert_eq!(groups[0].files.len(), 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wallpaper_palette_extracts_distinct_swatches_and_ansi() {
        let (w, h) = (64u32, 32u32);
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let (r, g, b) = match (x / 16) % 4 {
                    0 => (24, 42, 96),
                    1 => (48, 178, 210),
                    2 => (220, 92, 138),
                    _ => (240, 198, 92),
                };
                pixels[i] = r;
                pixels[i + 1] = g;
                pixels[i + 2] = b;
                pixels[i + 3] = 255;
            }
        }
        let img = RgbaImage {
            width: w,
            height: h,
            orig_width: 1920,
            orig_height: 1080,
            pixels,
        };
        let pal = extract_wallpaper_palette(&img, Path::new("C:\\Wallpapers\\aurora.png"));
        assert_eq!(pal.scheme_name, "Tayf Wallpaper");
        assert!(pal.accent.starts_with('#') && pal.accent.len() == 7);
        assert!(pal.background.starts_with('#') && pal.background.len() == 7);
        assert!(pal.foreground.starts_with('#') && pal.foreground.len() == 7);
        assert_eq!(pal.swatches.len(), 5);
        assert_eq!(pal.ansi.len(), 16);
        let unique_swatches: std::collections::HashSet<&String> = pal.swatches.iter().collect();
        assert!(
            unique_swatches.len() >= 3,
            "expected >=3 distinct swatches, got {:?}",
            pal.swatches
        );

        let dir = std::env::temp_dir().join(format!("tayf_pal_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let json_out = dir.join("palette.json");
        export_palette_json_to_path(&pal, &json_out).expect("export json");
        let parsed: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&json_out).unwrap()).unwrap();
        assert_eq!(parsed["format"], "tayf-palette-v1");
        assert_eq!(parsed["windows_terminal_scheme"]["name"], "Tayf Wallpaper");
        assert_eq!(parsed["windows_terminal_scheme"]["background"], pal.background);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_windows_terminal_scheme_backs_up_and_preserves_jsonc_settings() {
        let dir = std::env::temp_dir().join(format!("tayf_wt_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let wt_path = dir.join("settings.json");

        // Realistic JSONC Windows Terminal settings file with comments & trailing commas
        let original = r##"{
  // User comment kept in backup
  "$schema": "https://aka.ms/terminal-profiles-schema",
  "defaultProfile": "{1234}",
  "schemes": [
    {
      "name": "Campbell",
      "background": "#0C0C0C",
      "foreground": "#CCCCCC",
    },
  ],
}
"##;
        fs::write(&wt_path, original).unwrap();

        let img = RgbaImage {
            width: 8,
            height: 8,
            orig_width: 8,
            orig_height: 8,
            pixels: [30u8, 120, 230, 255].repeat(64),
        };
        let pal = extract_wallpaper_palette(&img, Path::new("C:\\Wallpapers\\ocean.jpg"));
        let backup = install_windows_terminal_scheme(&wt_path, &pal).expect("install WT scheme");

        // 1. Backup must exist and match original byte-for-byte
        assert!(backup.is_file(), "backup file must exist");
        assert_eq!(fs::read_to_string(&backup).unwrap(), original);

        // 2. Existing settings & Campbell scheme preserved; Tayf Wallpaper added
        let after: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&wt_path).unwrap()).unwrap();
        assert_eq!(after["defaultProfile"], "{1234}");
        let schemes = after["schemes"].as_array().unwrap();
        assert_eq!(schemes.len(), 2);
        assert_eq!(schemes[0]["name"], "Campbell");
        assert_eq!(schemes[1]["name"], "Tayf Wallpaper");
        assert_eq!(schemes[1]["background"], pal.background);

        // 3. Re-installing updates in place (no duplicate Tayf Wallpaper scheme)
        let _backup2 = install_windows_terminal_scheme(&wt_path, &pal).expect("re-install WT");
        let after2: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&wt_path).unwrap()).unwrap();
        assert_eq!(after2["schemes"].as_array().unwrap().len(), 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hotkey_conflict_detector_flags_duplicates_reserved_and_syntax() {
        assert_eq!(check_hotkey_validation("Alt+W", "Alt+Shift+W"), HotkeyStatus::Ok);
        assert_eq!(
            check_hotkey_validation("Alt+W", "alt + w"),
            HotkeyStatus::DuplicateBinding
        );
        assert_eq!(
            check_hotkey_validation("W", "Alt+Shift+W"),
            HotkeyStatus::InvalidSyntax
        );
        assert!(matches!(
            check_hotkey_validation("Alt+F4", "Alt+Shift+W"),
            HotkeyStatus::ReservedSystem(_)
        ));
        assert!(matches!(
            check_hotkey_validation("Win+L", "Alt+Shift+W"),
            HotkeyStatus::ReservedSystem(_)
        ));
        assert!(matches!(
            check_hotkey_validation("Ctrl+C", "Alt+Shift+W"),
            HotkeyStatus::ReservedSystem(_)
        ));
        assert!(matches!(
            check_hotkey_validation("Alt+Space", "Alt+Shift+W"),
            HotkeyStatus::ReservedSystem(_)
        ));
    }
}
