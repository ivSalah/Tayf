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
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::ProcessStatus::{
    K32EmptyWorkingSet, K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    PROCESS_MEMORY_COUNTERS_EX,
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

pub fn trim_working_set() {
    unsafe {
        let _ = K32EmptyWorkingSet(GetCurrentProcess());
    }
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
        ) || cls.starts_with("WallFlow")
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

pub fn decode_image_file_wic(path: &Path, max_width: u32) -> Option<RgbaImage> {
    let _com = ComGuard::new();
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let wide = to_wide_null(&path.to_string_lossy());
        let decoder = factory
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                windows::Win32::Foundation::GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            )
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        decode_wic_source(&factory, &frame.cast::<IWICBitmapSource>().ok()?, max_width)
    }
}

pub fn decode_image_bytes_wic(bytes: &[u8], max_width: u32) -> Option<RgbaImage> {
    let _com = ComGuard::new();
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        decode_wic_source(&factory, &frame.cast::<IWICBitmapSource>().ok()?, max_width)
    }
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
    Some(RgbaImage { width: w, height: h, orig_width, orig_height, pixels })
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

/// Generates a downsampled, 3-pass separable box-blurred copy (~160px wide) of a wallpaper
/// once on picker open so the GPU renders the blurred backdrop at zero per-frame blur cost.
pub fn blur_wallpaper_for_backdrop(img: &RgbaImage) -> RgbaImage {
    let sw = img.width as usize;
    let sh = img.height as usize;
    if sw == 0 || sh == 0 || img.pixels.len() < sw * sh * 4 {
        return RgbaImage {
            width: 1,
            height: 1,
            orig_width: 1,
            orig_height: 1,
            pixels: vec![11, 12, 15, 255],
        };
    }

    let dw = sw.clamp(16, 160);
    let dh = ((sh as f32 * dw as f32 / sw as f32).round() as usize).clamp(16, 120);

    // 1. Area-box downsample to dw x dh.
    let mut buf = vec![0u8; dw * dh * 4];
    for dy in 0..dh {
        let y0 = (dy * sh) / dh;
        let y1 = (((dy + 1) * sh) / dh).max(y0 + 1).min(sh);
        for dx in 0..dw {
            let x0 = (dx * sw) / dw;
            let x1 = (((dx + 1) * sw) / dw).max(x0 + 1).min(sw);
            let mut r = 0u32;
            let mut g = 0u32;
            let mut b = 0u32;
            let mut n = 0u32;
            for sy in y0..y1 {
                let row = sy * sw * 4;
                for sx in x0..x1 {
                    let i = row + sx * 4;
                    r += u32::from(img.pixels[i]);
                    g += u32::from(img.pixels[i + 1]);
                    b += u32::from(img.pixels[i + 2]);
                    n += 1;
                }
            }
            let di = (dy * dw + dx) * 4;
            let n = n.max(1);
            buf[di] = (r / n) as u8;
            buf[di + 1] = (g / n) as u8;
            buf[di + 2] = (b / n) as u8;
            buf[di + 3] = 255;
        }
    }

    // 2. Three-pass separable box blur (closely approximates a wide Gaussian blur).
    let mut tmp = vec![0u8; dw * dh * 4];
    let radius = 6i32;
    let diam = (radius * 2 + 1) as u32;
    for _ in 0..3 {
        // Horizontal pass: buf -> tmp
        for y in 0..dh {
            let row = y * dw * 4;
            let mut sr = 0u32;
            let mut sg = 0u32;
            let mut sb = 0u32;
            for k in -radius..=radius {
                let cx = k.clamp(0, dw as i32 - 1) as usize;
                let i = row + cx * 4;
                sr += u32::from(buf[i]);
                sg += u32::from(buf[i + 1]);
                sb += u32::from(buf[i + 2]);
            }
            for x in 0..dw {
                let di = row + x * 4;
                tmp[di] = (sr / diam) as u8;
                tmp[di + 1] = (sg / diam) as u8;
                tmp[di + 2] = (sb / diam) as u8;
                tmp[di + 3] = 255;

                let old_x = (x as i32 - radius).clamp(0, dw as i32 - 1) as usize;
                let new_x = (x as i32 + radius + 1).clamp(0, dw as i32 - 1) as usize;
                let oi = row + old_x * 4;
                let ni = row + new_x * 4;
                sr = sr + u32::from(buf[ni]) - u32::from(buf[oi]);
                sg = sg + u32::from(buf[ni + 1]) - u32::from(buf[oi + 1]);
                sb = sb + u32::from(buf[ni + 2]) - u32::from(buf[oi + 2]);
            }
        }
        // Vertical pass: tmp -> buf
        for x in 0..dw {
            let mut sr = 0u32;
            let mut sg = 0u32;
            let mut sb = 0u32;
            for k in -radius..=radius {
                let cy = k.clamp(0, dh as i32 - 1) as usize;
                let i = (cy * dw + x) * 4;
                sr += u32::from(tmp[i]);
                sg += u32::from(tmp[i + 1]);
                sb += u32::from(tmp[i + 2]);
            }
            for y in 0..dh {
                let di = (y * dw + x) * 4;
                buf[di] = (sr / diam) as u8;
                buf[di + 1] = (sg / diam) as u8;
                buf[di + 2] = (sb / diam) as u8;
                buf[di + 3] = 255;

                let old_y = (y as i32 - radius).clamp(0, dh as i32 - 1) as usize;
                let new_y = (y as i32 + radius + 1).clamp(0, dh as i32 - 1) as usize;
                let oi = (old_y * dw + x) * 4;
                let ni = (new_y * dw + x) * 4;
                sr = sr + u32::from(tmp[ni]) - u32::from(tmp[oi]);
                sg = sg + u32::from(tmp[ni + 1]) - u32::from(tmp[oi + 1]);
                sb = sb + u32::from(tmp[ni + 2]) - u32::from(tmp[oi + 2]);
            }
        }
    }

    RgbaImage {
        width: dw as u32,
        height: dh as u32,
        orig_width: img.orig_width,
        orig_height: img.orig_height,
        pixels: buf,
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

/// Binary disk thumbnail cache storing original dimensions, scaled RGBA thumbnail, and accent color.
pub fn load_or_build_cached_thumb(path: &Path, max_w: u32) -> Option<(RgbaImage, [f32; 4])> {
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

    if let Ok(bytes) = fs::read(&cache_file) {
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
                return Some((
                    RgbaImage {
                        width: w,
                        height: h,
                        orig_width,
                        orig_height,
                        pixels: bytes[36..].to_vec(),
                    },
                    [r, g, b, a],
                ));
            }
        }
    }

    let img = decode_image_file_wic(path, max_w)?;
    let accent = extract_vibrant_accent(&img);

    let _ = fs::create_dir_all(&cache_dir);
    let mut raw = Vec::with_capacity(36 + img.pixels.len());
    raw.extend_from_slice(THUMB_MAGIC_V2);
    raw.extend_from_slice(&img.width.to_le_bytes());
    raw.extend_from_slice(&img.height.to_le_bytes());
    raw.extend_from_slice(&img.orig_width.to_le_bytes());
    raw.extend_from_slice(&img.orig_height.to_le_bytes());
    for c in accent {
        raw.extend_from_slice(&c.to_le_bytes());
    }
    raw.extend_from_slice(&img.pixels);
    let tmp = cache_dir.join(format!("{key:016x}.{}", unique_tmp_suffix()));
    if fs::write(&tmp, raw).is_ok() {
        let _ = fs::rename(&tmp, &cache_file);
    }

    Some((img, accent))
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
