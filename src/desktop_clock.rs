use crate::config::{
    AppConfig, AppLanguage, ClockAlign, ClockColorMode, ClockLanguage, ClockMonitorMode,
    ClockPreset, DesktopClockConfig,
};
use crate::win_util::{
    enum_monitors, find_desktop_host, init_dpi_and_com, to_wide_null, ComGuard, DesktopHost,
    MonitorRect,
};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, BOOL, COLORREF, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT,
    POINT, RECT, SIZE, SYSTEMTIME, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1RenderTarget, ID2D1SolidColorBrush,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat,
    IDWriteTextLayout, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_EXTRA_BOLD, DWRITE_FONT_WEIGHT_LIGHT, DWRITE_FONT_WEIGHT_MEDIUM,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_READING_DIRECTION_LEFT_TO_RIGHT, DWRITE_READING_DIRECTION_RIGHT_TO_LEFT,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, MonitorFromPoint,
    SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForMultipleObjects, EVENT_MODIFY_STATE,
    INFINITE,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows, FindWindowExW,
    FindWindowW, GetMessageW, GetWindow, GetWindowLongPtrW, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, IsWindow, IsWindowVisible, KillTimer, LoadCursorW, PostMessageW,
    PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetCursor, SetTimer,
    SetWindowLongPtrW, SetWindowLongW, SetWindowPos, ShowWindow, TranslateMessage,
    UpdateLayeredWindow, GWLP_USERDATA, GWL_EXSTYLE, GW_HWNDPREV, HTCAPTION, HTTRANSPARENT,
    HWND_TOP, IDC_ARROW, IDC_SIZEALL, MSG, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSENDCHANGING,
    SWP_NOSIZE, SWP_NOZORDER, SW_SHOWNOACTIVATE, ULW_ALPHA, WINDOWPOS, WINDOW_EX_STYLE, WM_APP,
    WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENTERSIZEMOVE, WM_EXITSIZEMOVE,
    WM_NCDESTROY, WM_NCHITTEST, WM_POWERBROADCAST, WM_SETCURSOR, WM_SETTINGCHANGE, WM_TIMECHANGE,
    WM_TIMER, WM_WINDOWPOSCHANGED, WM_WINDOWPOSCHANGING, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};

const CLOCK_MUTEX_NAME: &str = "Local\\Tayf_DesktopClock_Mutex_v1";
const CLOCK_EVT_RELOAD: &str = "Local\\Tayf_Clock_Reload_v1";
const CLOCK_EVT_SHUTDOWN: &str = "Local\\Tayf_Clock_Shutdown_v1";
const WALLPAPER_CHANGED_EVT: &str = "Local\\Tayf.WallpaperChanged";

const CTRL_CLASS_NAME: &str = "TayfDesktopClockController";
const OVERLAY_CLASS_NAME: &str = "TayfDesktopClockOverlay";

const WM_CLOCK_RELOAD: u32 = WM_APP + 10;
const WM_CLOCK_SHUTDOWN: u32 = WM_APP + 11;
const WM_CLOCK_THEME_CHANGED: u32 = WM_APP + 12;
const WM_CLOCK_REFRESH: u32 = WM_APP + 13;

const CLOCK_TIMER_ID: usize = 101;
const WATCH_TIMER_ID: usize = 102;
const WATCH_INTERVAL_MS: u32 = 3000;

static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);

// ---- Public Process Control API ----

fn signal_named_event(name: &str) -> bool {
    let wide = to_wide_null(name);
    unsafe {
        if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(wide.as_ptr())) {
            let ok = SetEvent(ev).is_ok();
            let _ = CloseHandle(ev);
            return ok;
        }
    }
    false
}

/// Starts, reloads, or cleanly shuts down the isolated `--clock` process so that
/// disabling the desktop clock consumes 0 MB RAM and 0% CPU.
pub fn sync_clock_process(enabled: bool) {
    if !enabled {
        shutdown_clock_process();
        return;
    }
    if signal_named_event(CLOCK_EVT_RELOAD) {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe).arg("--clock").spawn();
    }
}

/// Signals the isolated `--clock` process to exit cleanly.
pub fn shutdown_clock_process() {
    let _ = signal_named_event(CLOCK_EVT_SHUTDOWN);
}

// ---- Pure Color, Formatting, Timing, Layout & Monitor Helpers ----

fn parse_hex_rgb(hex: &str) -> Option<[f32; 3]> {
    let s = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
    match s.len() {
        6 => {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            Some([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0])
        }
        3 => {
            let r = u8::from_str_radix(&s[0..1], 16).ok()?;
            let g = u8::from_str_radix(&s[1..2], 16).ok()?;
            let b = u8::from_str_radix(&s[2..3], 16).ok()?;
            Some([
                ((r << 4) | r) as f32 / 255.0,
                ((g << 4) | g) as f32 / 255.0,
                ((b << 4) | b) as f32 / 255.0,
            ])
        }
        _ => None,
    }
}

fn boost_accent_legibility(rgb: [f32; 3]) -> [f32; 3] {
    let max_c = rgb[0].max(rgb[1]).max(rgb[2]);
    if max_c < 0.01 {
        return [0.478, 0.635, 0.969];
    }
    if max_c < 0.66 {
        let factor = 0.78 / max_c;
        [
            (rgb[0] * factor).clamp(0.24, 1.0),
            (rgb[1] * factor).clamp(0.24, 1.0),
            (rgb[2] * factor).clamp(0.24, 1.0),
        ]
    } else {
        rgb
    }
}

fn load_live_accent_rgb(cfg: &AppConfig) -> [f32; 3] {
    let path = AppConfig::cache_dir().join("theme_state.json");
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
            if let Some(hex) = val.get("accent_hex").and_then(|v| v.as_str()) {
                if let Some(rgb) = parse_hex_rgb(hex) {
                    return boost_accent_legibility(rgb);
                }
            }
        }
    }
    let ([r, g, b], _) = cfg.accent_preset.rgb_pair();
    boost_accent_legibility([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0])
}

#[derive(Clone, Copy)]
struct ClockPalette {
    primary: D2D1_COLOR_F,
    secondary: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    shadow_bloom: D2D1_COLOR_F,
    shadow_halo: D2D1_COLOR_F,
    shadow_tight: D2D1_COLOR_F,
    pill_bg: D2D1_COLOR_F,
    pill_border: D2D1_COLOR_F,
    pill_sheen: D2D1_COLOR_F,
    shadow_strength: f32,
}

fn d2d_rgba(rgb: [f32; 3], a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: rgb[0].clamp(0.0, 1.0),
        g: rgb[1].clamp(0.0, 1.0),
        b: rgb[2].clamp(0.0, 1.0),
        a: a.clamp(0.0, 1.0),
    }
}

fn lerp_rgb(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn resolve_palette(cfg: &DesktopClockConfig, live_accent: [f32; 3]) -> ClockPalette {
    let opacity = cfg.opacity.clamp(0.15, 1.0);
    let shadow_strength = cfg.shadow_strength.clamp(0.0, 1.0);
    let accent = boost_accent_legibility(live_accent);

    let (primary_rgb, secondary_rgb) = match cfg.color_mode {
        ClockColorMode::AdaptiveAccent => {
            let pri = [0.973, 0.980, 1.0]; // #F8FAFF
            let sec = lerp_rgb(pri, accent, 0.14);
            (pri, sec)
        }
        ClockColorMode::PureWhite => ([1.0, 1.0, 1.0], [0.93, 0.95, 0.98]),
        ClockColorMode::WarmIvory => ([0.969, 0.937, 0.886], [0.922, 0.875, 0.796]),
        ClockColorMode::Custom => {
            let pri = parse_hex_rgb(&cfg.custom_color_hex).unwrap_or([1.0, 1.0, 1.0]);
            (pri, pri)
        }
    };

    let pill_tint = lerp_rgb([0.055, 0.070, 0.105], accent, 0.08);

    ClockPalette {
        primary: d2d_rgba(primary_rgb, opacity),
        secondary: d2d_rgba(secondary_rgb, (opacity * 0.88).clamp(0.12, 1.0)),
        accent: d2d_rgba(accent, opacity),
        shadow_bloom: d2d_rgba([0.0, 0.0, 0.0], (0.24 * shadow_strength * opacity).min(0.55)),
        shadow_halo: d2d_rgba([0.0, 0.0, 0.0], (0.11 * shadow_strength * opacity).min(0.30)),
        shadow_tight: d2d_rgba([0.0, 0.0, 0.0], (0.44 * shadow_strength * opacity).min(0.72)),
        pill_bg: d2d_rgba(pill_tint, (0.46 * opacity).clamp(0.14, 0.72)),
        pill_border: d2d_rgba(accent, (0.58 * opacity).clamp(0.18, 0.85)),
        pill_sheen: d2d_rgba([1.0, 1.0, 1.0], (0.24 * opacity).clamp(0.06, 0.35)),
        shadow_strength,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ClockStrings {
    weekday_upper: String,
    weekday_title: String,
    date_full: String,
    date_compact: String,
    time_digits: String,
    time_period: Option<&'static str>,
    is_arabic: bool,
}

impl ClockStrings {
    fn render_key(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}",
            self.weekday_upper,
            self.date_full,
            self.time_digits,
            self.time_period.unwrap_or(""),
            self.is_arabic
        )
    }
}

fn format_clock_strings(
    st: &SYSTEMTIME,
    cfg: &DesktopClockConfig,
    app_lang: AppLanguage,
) -> ClockStrings {
    let lang = cfg.clock_lang.resolve(app_lang);
    let is_arabic = lang.is_arabic();

    let (weekday_upper, weekday_title) = if is_arabic {
        let w = match st.wDayOfWeek {
            0 => "الأحد",
            1 => "الإثنين",
            2 => "الثلاثاء",
            3 => "الأربعاء",
            4 => "الخميس",
            5 => "الجمعة",
            _ => "السبت",
        };
        (w.to_string(), w.to_string())
    } else {
        match st.wDayOfWeek {
            0 => ("SUNDAY".into(), "Sunday".into()),
            1 => ("MONDAY".into(), "Monday".into()),
            2 => ("TUESDAY".into(), "Tuesday".into()),
            3 => ("WEDNESDAY".into(), "Wednesday".into()),
            4 => ("THURSDAY".into(), "Thursday".into()),
            5 => ("FRIDAY".into(), "Friday".into()),
            _ => ("SATURDAY".into(), "Saturday".into()),
        }
    };

    let (month_full, month_short) = if is_arabic {
        let m = match st.wMonth {
            1 => "يناير",
            2 => "فبراير",
            3 => "مارس",
            4 => "أبريل",
            5 => "مايو",
            6 => "يونيو",
            7 => "يوليو",
            8 => "أغسطس",
            9 => "سبتمبر",
            10 => "أكتوبر",
            11 => "نوفمبر",
            _ => "ديسمبر",
        };
        (m, m)
    } else {
        match st.wMonth {
            1 => ("JANUARY", "Jan"),
            2 => ("FEBRUARY", "Feb"),
            3 => ("MARCH", "Mar"),
            4 => ("APRIL", "Apr"),
            5 => ("MAY", "May"),
            6 => ("JUNE", "Jun"),
            7 => ("JULY", "Jul"),
            8 => ("AUGUST", "Aug"),
            9 => ("SEPTEMBER", "Sep"),
            10 => ("OCTOBER", "Oct"),
            11 => ("NOVEMBER", "Nov"),
            _ => ("DECEMBER", "Dec"),
        }
    };

    let date_full = format!("{} {} {}", st.wDay, month_full, st.wYear);
    let date_compact = if is_arabic {
        format!("{}، {} {}", weekday_title, st.wDay, month_short)
    } else {
        format!("{}, {} {}", weekday_title, st.wDay, month_short)
    };

    let (hour_disp, time_period) = if cfg.time_24h {
        (st.wHour, None)
    } else {
        let (h12, is_pm) = match st.wHour {
            0 => (12, false),
            1..=11 => (st.wHour, false),
            12 => (12, true),
            _ => (st.wHour - 12, true),
        };
        let suffix = if is_arabic {
            if is_pm { "م" } else { "ص" }
        } else if is_pm {
            "PM"
        } else {
            "AM"
        };
        (h12, Some(suffix))
    };

    let time_digits = if cfg.show_seconds {
        format!("{:02}:{:02}:{:02}", hour_disp, st.wMinute, st.wSecond)
    } else {
        format!("{:02}:{:02}", hour_disp, st.wMinute)
    };

    ClockStrings {
        weekday_upper,
        weekday_title,
        date_full,
        date_compact,
        time_digits,
        time_period,
        is_arabic,
    }
}

/// Computes an exact one-shot timer duration in milliseconds targeting 15 ms past the
/// next minute boundary (or next second boundary when `show_seconds` is enabled).
fn next_tick_delay_ms(st: &SYSTEMTIME, show_seconds: bool) -> u32 {
    let ms = u32::from(st.wMilliseconds).min(999);
    if show_seconds {
        let rem = 1000u32.saturating_sub(ms);
        (rem + 15).clamp(50, 1100)
    } else {
        let sec = u32::from(st.wSecond).min(60);
        let rem_secs = 60u32.saturating_sub(sec);
        let rem_ms = rem_secs.saturating_mul(1000).saturating_sub(ms);
        (rem_ms + 15).clamp(50, 61_000)
    }
}

fn monitor_key(m: &MonitorRect) -> String {
    format!("{},{}", m.bounds.left, m.bounds.top)
}

fn select_target_monitors(
    monitors: &[MonitorRect],
    mode: ClockMonitorMode,
    monitor_index: usize,
) -> Vec<MonitorRect> {
    if monitors.is_empty() {
        return Vec::new();
    }
    match mode {
        ClockMonitorMode::All => monitors.to_vec(),
        ClockMonitorMode::Primary => {
            let primary = monitors
                .iter()
                .copied()
                .find(|m| m.is_primary)
                .unwrap_or(monitors[0]);
            vec![primary]
        }
        ClockMonitorMode::Specific => {
            let idx = monitor_index.min(monitors.len() - 1);
            vec![monitors[idx]]
        }
    }
}

fn resolve_monitor_offset(cfg: &DesktopClockConfig, mon_key: &str) -> (i32, i32) {
    if !cfg.sync_positions {
        if let Some(&[ox, oy]) = cfg.per_monitor_offsets.get(mon_key) {
            return (ox, oy);
        }
    }
    (cfg.offset_x, cfg.offset_y)
}

fn clamp_dip_offset(mon: &MonitorRect, ox: i32, oy: i32, dpi_scale: f32) -> (i32, i32) {
    let dpi = dpi_scale.max(0.5);
    let max_x = ((mon.width() as f32 / dpi) * 0.48).round() as i32;
    let max_y = ((mon.height() as f32 / dpi) * 0.48).round() as i32;
    (ox.clamp(-max_x, max_x), oy.clamp(-max_y, max_y))
}

fn compute_overlay_origin(
    mon: &MonitorRect,
    win_w: i32,
    win_h: i32,
    offset_x_dip: i32,
    offset_y_dip: i32,
    dpi_scale: f32,
) -> POINT {
    let (ox, oy) = clamp_dip_offset(mon, offset_x_dip, offset_y_dip, dpi_scale);
    let mon_cx = mon.bounds.left as f32 + mon.width() as f32 * 0.5;
    let mon_cy = mon.bounds.top as f32 + mon.height() as f32 * 0.5;
    let clock_cx = mon_cx + ox as f32 * dpi_scale;
    let clock_cy = mon_cy + oy as f32 * dpi_scale;
    POINT {
        x: (clock_cx - win_w as f32 * 0.5).round() as i32,
        y: (clock_cy - win_h as f32 * 0.5).round() as i32,
    }
}

fn compute_offset_from_origin(
    mon: &MonitorRect,
    win_x: i32,
    win_y: i32,
    win_w: i32,
    win_h: i32,
    dpi_scale: f32,
) -> (i32, i32) {
    let dpi = dpi_scale.max(0.5);
    let mon_cx = mon.bounds.left as f32 + mon.width() as f32 * 0.5;
    let mon_cy = mon.bounds.top as f32 + mon.height() as f32 * 0.5;
    let clock_cx = win_x as f32 + win_w as f32 * 0.5;
    let clock_cy = win_y as f32 + win_h as f32 * 0.5;
    let ox = ((clock_cx - mon_cx) / dpi).round() as i32;
    let oy = ((clock_cy - mon_cy) / dpi).round() as i32;
    clamp_dip_offset(mon, ox, oy, dpi)
}

#[derive(Debug, Clone, Copy)]
struct PresetMetrics {
    weekday_dip: f32,
    date_dip: f32,
    time_dip: f32,
    period_dip: f32,
    tracking_primary: f32,
    tracking_secondary: f32,
    pad_x: f32,
    pad_y: f32,
    corner_radius: f32,
}

fn preset_metrics(preset: ClockPreset, is_arabic: bool) -> PresetMetrics {
    match preset {
        ClockPreset::MondClassic => PresetMetrics {
            weekday_dip: if is_arabic { 54.0 } else { 60.0 },
            date_dip: 16.0,
            time_dip: 18.5,
            period_dip: 15.5,
            tracking_primary: if is_arabic { 0.0 } else { 14.0 },
            tracking_secondary: if is_arabic { 0.0 } else { 3.2 },
            pad_x: 0.0,
            pad_y: 0.0,
            corner_radius: 0.0,
        },
        ClockPreset::Editorial => PresetMetrics {
            weekday_dip: 15.0,
            date_dip: 15.0,
            time_dip: 76.0,
            period_dip: 23.0,
            tracking_primary: 0.0,
            tracking_secondary: if is_arabic { 0.0 } else { 2.6 },
            pad_x: 0.0,
            pad_y: 0.0,
            corner_radius: 0.0,
        },
        ClockPreset::GlassPill => PresetMetrics {
            weekday_dip: 13.5,
            date_dip: 13.5,
            time_dip: 48.0,
            period_dip: 17.0,
            tracking_primary: if is_arabic { 0.0 } else { 3.4 },
            tracking_secondary: if is_arabic { 0.0 } else { 1.4 },
            pad_x: 34.0,
            pad_y: 20.0,
            corner_radius: 22.0,
        },
        ClockPreset::StackedBold => PresetMetrics {
            weekday_dip: 15.0,
            date_dip: 15.0,
            time_dip: 68.0,
            period_dip: 22.0,
            tracking_primary: if is_arabic { 0.0 } else { 2.8 },
            tracking_secondary: if is_arabic { 0.0 } else { 2.0 },
            pad_x: 0.0,
            pad_y: 0.0,
            corner_radius: 0.0,
        },
        ClockPreset::MinimalLine => PresetMetrics {
            weekday_dip: 16.5,
            date_dip: 16.5,
            time_dip: 26.0,
            period_dip: 15.0,
            tracking_primary: 0.0,
            tracking_secondary: 0.0,
            pad_x: 0.0,
            pad_y: 0.0,
            corner_radius: 0.0,
        },
    }
}

// ---- Direct2D + DirectWrite Per-Pixel Alpha Renderer (`ULW_ALPHA`) ----

struct RenderedDib {
    mem_dc: HDC,
    hbmp: HBITMAP,
    old_obj: HGDIOBJ,
    bits_ptr: *const u8,
    width: i32,
    height: i32,
}

impl RenderedDib {
    fn bgra_pixels(&self) -> &[u8] {
        if self.bits_ptr.is_null() || self.width <= 0 || self.height <= 0 {
            return &[];
        }
        let len = (self.width as usize) * (self.height as usize) * 4;
        unsafe { std::slice::from_raw_parts(self.bits_ptr, len) }
    }
}

impl Drop for RenderedDib {
    fn drop(&mut self) {
        unsafe {
            if !self.mem_dc.is_invalid() {
                if !self.old_obj.is_invalid() {
                    let _ = SelectObject(self.mem_dc, self.old_obj);
                }
                if !self.hbmp.is_invalid() {
                    let _ = DeleteObject(self.hbmp);
                }
                let _ = DeleteDC(self.mem_dc);
            } else if !self.hbmp.is_invalid() {
                let _ = DeleteObject(self.hbmp);
            }
        }
    }
}

struct SingleBlock {
    layout: IDWriteTextLayout,
    width: f32,
    height: f32,
}

struct TrackedGlyph {
    layout: IDWriteTextLayout,
    x_offset: f32,
    is_visible: bool,
}

struct TrackedBlock {
    glyphs: Vec<TrackedGlyph>,
    width: f32,
    height: f32,
}

struct TimeCell {
    layout: IDWriteTextLayout,
    x_offset: f32,
    y_offset: f32,
    is_colon: bool,
}

struct TabularTimeBlock {
    cells: Vec<TimeCell>,
    period: Option<(IDWriteTextLayout, f32, f32)>,
    width: f32,
    height: f32,
}

enum SceneRow {
    Single {
        block: SingleBlock,
        use_accent: bool,
        use_secondary: bool,
    },
    Tracked {
        block: TrackedBlock,
        accent_first: bool,
        use_secondary: bool,
    },
    TabularTime {
        block: TabularTimeBlock,
        accent_colon: bool,
        use_secondary: bool,
    },
    AccentBar {
        width: f32,
        height: f32,
    },
    MinimalInline {
        time: Option<TabularTimeBlock>,
        meta: Option<SingleBlock>,
        dot_radius: f32,
        dot_gap: f32,
        is_arabic: bool,
    },
}

impl SceneRow {
    fn width(&self) -> f32 {
        match self {
            Self::Single { block, .. } => block.width,
            Self::Tracked { block, .. } => block.width,
            Self::TabularTime { block, .. } => block.width,
            Self::AccentBar { width, .. } => *width,
            Self::MinimalInline {
                time,
                meta,
                dot_radius,
                dot_gap,
                ..
            } => match (time, meta) {
                (Some(t), Some(m)) => t.width + m.width + dot_gap * 2.0 + dot_radius * 2.0,
                (Some(t), None) => t.width,
                (None, Some(m)) => m.width,
                (None, None) => 0.0,
            },
        }
    }

    fn height(&self) -> f32 {
        match self {
            Self::Single { block, .. } => block.height,
            Self::Tracked { block, .. } => block.height,
            Self::TabularTime { block, .. } => block.height,
            Self::AccentBar { height, .. } => *height,
            Self::MinimalInline { time, meta, .. } => {
                let th = time.as_ref().map_or(0.0, |t| t.height);
                let mh = meta.as_ref().map_or(0.0, |m| m.height);
                th.max(mh)
            }
        }
    }
}

struct ClockScene {
    rows: Vec<(SceneRow, f32)>, // (row, gap_after_px)
    content_w: f32,
    content_h: f32,
    margin_x: f32,
    margin_y: f32,
    pad_x: f32,
    pad_y: f32,
    corner_radius: f32,
    is_glass_pill: bool,
    canvas_w: i32,
    canvas_h: i32,
    px_scale: f32,
    dpi_scale: f32,
}

struct ClockRenderer {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    dc_rt: ID2D1DCRenderTarget,
}

impl ClockRenderer {
    fn new() -> Result<Self, String> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                .map_err(|e| format!("D2D1CreateFactory: {e}"))?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("DWriteCreateFactory: {e}"))?;
            let dc_rt = Self::create_dc_target(&d2d)?;
            Ok(Self { d2d, dwrite, dc_rt })
        }
    }

    unsafe fn create_dc_target(d2d: &ID2D1Factory) -> Result<ID2D1DCRenderTarget, String> {
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        d2d.CreateDCRenderTarget(&props)
            .map_err(|e| format!("CreateDCRenderTarget: {e}"))
    }

    fn is_font_installed(&self, family: &str) -> bool {
        if family.trim().is_empty() {
            return false;
        }
        unsafe {
            let mut coll: Option<IDWriteFontCollection> = None;
            if self
                .dwrite
                .GetSystemFontCollection(&mut coll, false)
                .is_err()
            {
                return false;
            }
            let Some(coll) = coll else {
                return false;
            };
            let wide = to_wide_null(family);
            let mut idx = 0u32;
            let mut exists = BOOL(0);
            coll.FindFamilyName(PCWSTR(wide.as_ptr()), &mut idx, &mut exists)
                .is_ok()
                && exists.as_bool()
        }
    }

    fn resolve_font(&self, requested: &str, candidates: &[&str], is_arabic: bool) -> String {
        let trimmed = requested.trim();
        let is_auto = trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto");
        if !is_auto {
            // Anurati is Latin-only stylized display; for Arabic keep cursive legibility crisp.
            if !(is_arabic && trimmed.eq_ignore_ascii_case("anurati"))
                && self.is_font_installed(trimmed)
            {
                return trimmed.to_string();
            }
        }
        for &cand in candidates {
            if self.is_font_installed(cand) {
                return cand.to_string();
            }
        }
        "Segoe UI".to_string()
    }

    fn create_format(
        &self,
        family: &str,
        weight: DWRITE_FONT_WEIGHT,
        size_px: f32,
        is_arabic: bool,
    ) -> Result<IDWriteTextFormat, String> {
        let fam_w = to_wide_null(family);
        let loc_w = to_wide_null(if is_arabic { "ar-SA" } else { "en-US" });
        unsafe {
            let fmt = self
                .dwrite
                .CreateTextFormat(
                    PCWSTR(fam_w.as_ptr()),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size_px.max(6.0),
                    PCWSTR(loc_w.as_ptr()),
                )
                .map_err(|e| format!("CreateTextFormat({family}): {e}"))?;
            let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            let _ = fmt.SetReadingDirection(if is_arabic {
                DWRITE_READING_DIRECTION_RIGHT_TO_LEFT
            } else {
                DWRITE_READING_DIRECTION_LEFT_TO_RIGHT
            });
            let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            Ok(fmt)
        }
    }

    fn measure_single(&self, fmt: &IDWriteTextFormat, text: &str) -> Result<SingleBlock, String> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let layout = self
                .dwrite
                .CreateTextLayout(&wide, fmt, 4096.0, 1024.0)
                .map_err(|e| format!("CreateTextLayout: {e}"))?;
            let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let mut m = DWRITE_TEXT_METRICS::default();
            layout
                .GetMetrics(&mut m)
                .map_err(|e| format!("GetMetrics: {e}"))?;
            let width = m.width.max(1.0);
            let height = m.height.max(1.0);
            let _ = layout.SetMaxWidth(width + 4.0);
            let _ = layout.SetMaxHeight(height + 4.0);
            Ok(SingleBlock {
                layout,
                width,
                height,
            })
        }
    }

    /// Per-character tracked layout for Latin/ASCII text ONLY (never call on Arabic cursive text!).
    fn measure_tracked(
        &self,
        fmt: &IDWriteTextFormat,
        text: &str,
        tracking_px: f32,
    ) -> Result<TrackedBlock, String> {
        let chars: Vec<char> = text.chars().collect();
        if chars.is_empty() {
            return Err("empty tracked text".into());
        }
        let mut glyphs = Vec::with_capacity(chars.len());
        let mut x = 0.0f32;
        let mut max_h = 1.0f32;
        let mut buf = [0u16; 2];

        unsafe {
            for (idx, &ch) in chars.iter().enumerate() {
                let slice = ch.encode_utf16(&mut buf);
                let layout = self
                    .dwrite
                    .CreateTextLayout(slice, fmt, 1024.0, 1024.0)
                    .map_err(|e| format!("CreateTextLayout(char): {e}"))?;
                let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let mut m = DWRITE_TEXT_METRICS::default();
                layout
                    .GetMetrics(&mut m)
                    .map_err(|e| format!("GetMetrics(char): {e}"))?;
                let advance = if ch.is_whitespace() {
                    m.widthIncludingTrailingWhitespace.max(m.height * 0.28)
                } else {
                    m.width.max(1.0)
                };
                let _ = layout.SetMaxWidth(advance + 4.0);
                let _ = layout.SetMaxHeight(m.height.max(1.0) + 4.0);
                max_h = max_h.max(m.height);
                glyphs.push(TrackedGlyph {
                    layout,
                    x_offset: x,
                    is_visible: !ch.is_whitespace(),
                });
                x += advance;
                if idx + 1 < chars.len() {
                    x += tracking_px;
                }
            }
        }

        Ok(TrackedBlock {
            glyphs,
            width: x.max(1.0),
            height: max_h,
        })
    }

    /// Fixed-width tabular numeral renderer: measures the widest glyph across `'0'..='9'` so
    /// time strings never jitter horizontally while ticking.
    fn measure_tabular_time(
        &self,
        fmt_digits: &IDWriteTextFormat,
        fmt_period: &IDWriteTextFormat,
        digits: &str,
        period: Option<&str>,
        px_scale: f32,
    ) -> Result<TabularTimeBlock, String> {
        let mut digit_cell_w = 1.0f32;
        let mut digits_h = 1.0f32;
        let mut buf = [0u16; 2];

        unsafe {
            for d in '0'..='9' {
                let slice = d.encode_utf16(&mut buf);
                let layout = self
                    .dwrite
                    .CreateTextLayout(slice, fmt_digits, 512.0, 512.0)
                    .map_err(|e| format!("CreateTextLayout(digit): {e}"))?;
                let mut m = DWRITE_TEXT_METRICS::default();
                layout
                    .GetMetrics(&mut m)
                    .map_err(|e| format!("GetMetrics(digit): {e}"))?;
                digit_cell_w = digit_cell_w.max(m.width);
                digits_h = digits_h.max(m.height);
            }
        }

        let cell_pad = (0.04 * digit_cell_w).max(0.5 * px_scale);
        let cell_stride = digit_cell_w + cell_pad;
        let mut cells = Vec::with_capacity(digits.len());
        let mut x = 0.0f32;

        unsafe {
            for ch in digits.chars() {
                let slice = ch.encode_utf16(&mut buf);
                let layout = self
                    .dwrite
                    .CreateTextLayout(slice, fmt_digits, 512.0, 512.0)
                    .map_err(|e| format!("CreateTextLayout(time_ch): {e}"))?;
                let mut m = DWRITE_TEXT_METRICS::default();
                layout
                    .GetMetrics(&mut m)
                    .map_err(|e| format!("GetMetrics(time_ch): {e}"))?;
                let gw = m.width.max(1.0);
                let gh = m.height.max(1.0);
                let _ = layout.SetMaxWidth(gw + 4.0);
                let _ = layout.SetMaxHeight(gh + 4.0);
                digits_h = digits_h.max(gh);

                if ch.is_ascii_digit() {
                    let gx = x + (cell_stride - gw) * 0.5;
                    cells.push(TimeCell {
                        layout,
                        x_offset: gx,
                        y_offset: 0.0,
                        is_colon: false,
                    });
                    x += cell_stride;
                } else if ch == ':' {
                    let colon_slot = (gw + 4.0 * px_scale).max(digit_cell_w * 0.34);
                    let gx = x + (colon_slot - gw) * 0.5;
                    let gy = -0.055 * digits_h;
                    cells.push(TimeCell {
                        layout,
                        x_offset: gx,
                        y_offset: gy,
                        is_colon: true,
                    });
                    x += colon_slot;
                } else {
                    let gx = x;
                    cells.push(TimeCell {
                        layout,
                        x_offset: gx,
                        y_offset: 0.0,
                        is_colon: false,
                    });
                    x += m.widthIncludingTrailingWhitespace.max(gw);
                }
            }
        }

        let mut period_item = None;
        if let Some(p_text) = period {
            let p_block = self.measure_single(fmt_period, p_text)?;
            let gap = (digits_h * 0.14).clamp(5.0 * px_scale, 16.0 * px_scale);
            let py = (digits_h - p_block.height) * 0.72;
            let px = x + gap;
            x = px + p_block.width;
            period_item = Some((p_block.layout, px, py));
        }

        Ok(TabularTimeBlock {
            cells,
            period: period_item,
            width: x.max(1.0),
            height: digits_h,
        })
    }

    fn build_scene(
        &self,
        cfg: &DesktopClockConfig,
        strings: &ClockStrings,
        dpi_scale: f32,
    ) -> Result<ClockScene, String> {
        let user_scale = cfg.scale.clamp(0.5, 2.5);
        let s = user_scale * dpi_scale;
        let tracking_mul = cfg.letter_spacing.clamp(0.2, 2.5);
        let pm = preset_metrics(cfg.preset, strings.is_arabic);

        let show_weekday = cfg.show_weekday;
        let show_date = cfg.show_date;
        // Guarantee at least one visible row if the user unchecks all three toggles.
        let show_time = cfg.show_time || (!show_weekday && !show_date);

        let mut rows: Vec<(SceneRow, f32)> = Vec::new();

        match cfg.preset {
            ClockPreset::MondClassic => {
                let day_font = if strings.is_arabic {
                    self.resolve_font(
                        &cfg.font_family,
                        &["Segoe UI Variable Display", "Segoe UI", "Tahoma"],
                        true,
                    )
                } else {
                    self.resolve_font(
                        &cfg.font_family,
                        &["Anurati", "Segoe UI Light", "Bahnschrift", "Segoe UI"],
                        false,
                    )
                };
                let sub_font = self.resolve_font(
                    "Auto",
                    &["Quicksand", "Segoe UI Variable Text", "Segoe UI"],
                    strings.is_arabic,
                );

                if show_weekday {
                    let day_weight = if strings.is_arabic {
                        DWRITE_FONT_WEIGHT_SEMI_BOLD
                    } else if day_font.eq_ignore_ascii_case("Anurati") {
                        DWRITE_FONT_WEIGHT_NORMAL
                    } else {
                        DWRITE_FONT_WEIGHT_LIGHT
                    };
                    let fmt_day = self.create_format(
                        &day_font,
                        day_weight,
                        pm.weekday_dip * s,
                        strings.is_arabic,
                    )?;
                    if strings.is_arabic {
                        let block = self.measure_single(&fmt_day, &strings.weekday_upper)?;
                        rows.push((
                            SceneRow::Single {
                                block,
                                use_accent: false,
                                use_secondary: false,
                            },
                            if cfg.accent_first_letter { 7.0 * s } else { 8.0 * s },
                        ));
                        if cfg.accent_first_letter {
                            rows.push((
                                SceneRow::AccentBar {
                                    width: 44.0 * s,
                                    height: (2.5 * s).max(2.0),
                                },
                                8.0 * s,
                            ));
                        }
                    } else {
                        let track = pm.tracking_primary * tracking_mul * s;
                        let block = self.measure_tracked(&fmt_day, &strings.weekday_upper, track)?;
                        rows.push((
                            SceneRow::Tracked {
                                block,
                                accent_first: cfg.accent_first_letter,
                                use_secondary: false,
                            },
                            8.0 * s,
                        ));
                    }
                }

                if show_date {
                    let fmt_date = self.create_format(
                        &sub_font,
                        DWRITE_FONT_WEIGHT_SEMI_BOLD,
                        pm.date_dip * s,
                        strings.is_arabic,
                    )?;
                    if strings.is_arabic {
                        let block = self.measure_single(&fmt_date, &strings.date_full)?;
                        rows.push((
                            SceneRow::Single {
                                block,
                                use_accent: false,
                                use_secondary: true,
                            },
                            7.0 * s,
                        ));
                    } else {
                        let track = pm.tracking_secondary * tracking_mul * s;
                        let block = self.measure_tracked(&fmt_date, &strings.date_full, track)?;
                        rows.push((
                            SceneRow::Tracked {
                                block,
                                accent_first: false,
                                use_secondary: true,
                            },
                            7.0 * s,
                        ));
                    }
                }

                if show_time {
                    let fmt_time = self.create_format(
                        &sub_font,
                        DWRITE_FONT_WEIGHT_SEMI_BOLD,
                        pm.time_dip * s,
                        false,
                    )?;
                    let fmt_period = self.create_format(
                        &sub_font,
                        DWRITE_FONT_WEIGHT_MEDIUM,
                        pm.period_dip * s,
                        strings.is_arabic,
                    )?;
                    let block = self.measure_tabular_time(
                        &fmt_time,
                        &fmt_period,
                        &strings.time_digits,
                        strings.time_period,
                        s,
                    )?;
                    rows.push((
                        SceneRow::TabularTime {
                            block,
                            accent_colon: false,
                            use_secondary: false,
                        },
                        0.0,
                    ));
                }
            }

            ClockPreset::Editorial => {
                let hero_font = self.resolve_font(
                    &cfg.font_family,
                    &[
                        "Segoe UI Light",
                        "Segoe UI Variable Display",
                        "Bahnschrift",
                        "Segoe UI",
                    ],
                    false,
                );
                let meta_font = self.resolve_font(
                    "Auto",
                    &["Segoe UI Variable Text", "Segoe UI"],
                    strings.is_arabic,
                );

                if show_time {
                    let fmt_time = self.create_format(
                        &hero_font,
                        DWRITE_FONT_WEIGHT_LIGHT,
                        pm.time_dip * s,
                        false,
                    )?;
                    let fmt_period = self.create_format(
                        &meta_font,
                        DWRITE_FONT_WEIGHT_SEMI_BOLD,
                        pm.period_dip * s,
                        strings.is_arabic,
                    )?;
                    let block = self.measure_tabular_time(
                        &fmt_time,
                        &fmt_period,
                        &strings.time_digits,
                        strings.time_period,
                        s,
                    )?;
                    rows.push((
                        SceneRow::TabularTime {
                            block,
                            accent_colon: cfg.accent_first_letter,
                            use_secondary: false,
                        },
                        8.0 * s,
                    ));
                }

                let meta_text = match (show_weekday, show_date) {
                    (true, true) => Some(format!("{}  ·  {}", strings.weekday_upper, strings.date_full)),
                    (true, false) => Some(strings.weekday_upper.clone()),
                    (false, true) => Some(strings.date_full.clone()),
                    (false, false) => None,
                };

                if let Some(meta) = meta_text {
                    if show_time {
                        rows.push((
                            SceneRow::AccentBar {
                                width: 120.0 * s,
                                height: (2.0 * s).max(1.5),
                            },
                            10.0 * s,
                        ));
                    }
                    let fmt_meta = self.create_format(
                        &meta_font,
                        DWRITE_FONT_WEIGHT_SEMI_BOLD,
                        pm.date_dip * s,
                        strings.is_arabic,
                    )?;
                    if strings.is_arabic {
                        let block = self.measure_single(&fmt_meta, &meta)?;
                        rows.push((
                            SceneRow::Single {
                                block,
                                use_accent: false,
                                use_secondary: true,
                            },
                            0.0,
                        ));
                    } else {
                        let track = pm.tracking_secondary * tracking_mul * s;
                        let block = self.measure_tracked(&fmt_meta, &meta, track)?;
                        rows.push((
                            SceneRow::Tracked {
                                block,
                                accent_first: show_weekday && cfg.accent_first_letter,
                                use_secondary: true,
                            },
                            0.0,
                        ));
                    }
                }
            }

            ClockPreset::GlassPill => {
                let ui_font = self.resolve_font(
                    &cfg.font_family,
                    &["Segoe UI Variable Display", "Segoe UI"],
                    strings.is_arabic,
                );

                if show_weekday {
                    let fmt_day = self.create_format(
                        &ui_font,
                        DWRITE_FONT_WEIGHT_SEMI_BOLD,
                        pm.weekday_dip * s,
                        strings.is_arabic,
                    )?;
                    if strings.is_arabic {
                        let block = self.measure_single(&fmt_day, &strings.weekday_upper)?;
                        rows.push((
                            SceneRow::Single {
                                block,
                                use_accent: cfg.accent_first_letter,
                                use_secondary: !cfg.accent_first_letter,
                            },
                            4.0 * s,
                        ));
                    } else {
                        let track = pm.tracking_primary * tracking_mul * s;
                        let block = self.measure_tracked(&fmt_day, &strings.weekday_upper, track)?;
                        rows.push((
                            SceneRow::Tracked {
                                block,
                                accent_first: cfg.accent_first_letter,
                                use_secondary: true,
                            },
                            4.0 * s,
                        ));
                    }
                }

                if show_time {
                    let fmt_time = self.create_format(
                        &ui_font,
                        DWRITE_FONT_WEIGHT_BOLD,
                        pm.time_dip * s,
                        false,
                    )?;
                    let fmt_period = self.create_format(
                        &ui_font,
                        DWRITE_FONT_WEIGHT_SEMI_BOLD,
                        pm.period_dip * s,
                        strings.is_arabic,
                    )?;
                    let block = self.measure_tabular_time(
                        &fmt_time,
                        &fmt_period,
                        &strings.time_digits,
                        strings.time_period,
                        s,
                    )?;
                    rows.push((
                        SceneRow::TabularTime {
                            block,
                            accent_colon: cfg.accent_first_letter,
                            use_secondary: false,
                        },
                        5.0 * s,
                    ));
                }

                if show_date {
                    let fmt_date = self.create_format(
                        &ui_font,
                        DWRITE_FONT_WEIGHT_MEDIUM,
                        pm.date_dip * s,
                        strings.is_arabic,
                    )?;
                    if strings.is_arabic {
                        let block = self.measure_single(&fmt_date, &strings.date_full)?;
                        rows.push((
                            SceneRow::Single {
                                block,
                                use_accent: false,
                                use_secondary: true,
                            },
                            0.0,
                        ));
                    } else {
                        let track = pm.tracking_secondary * tracking_mul * s;
                        let block = self.measure_tracked(&fmt_date, &strings.date_full, track)?;
                        rows.push((
                            SceneRow::Tracked {
                                block,
                                accent_first: false,
                                use_secondary: true,
                            },
                            0.0,
                        ));
                    }
                }
            }

            ClockPreset::StackedBold => {
                let bold_font = self.resolve_font(
                    &cfg.font_family,
                    &["Bahnschrift", "Segoe UI Variable Display", "Segoe UI"],
                    false,
                );
                let header_font = self.resolve_font(
                    "Auto",
                    &["Segoe UI Variable Text", "Segoe UI"],
                    strings.is_arabic,
                );

                let top_meta = match (show_weekday, show_date) {
                    (true, true) => Some(format!("{}  ·  {}", strings.weekday_upper, strings.date_full)),
                    (true, false) => Some(strings.weekday_upper.clone()),
                    (false, true) => Some(strings.date_full.clone()),
                    (false, false) => None,
                };

                if let Some(meta) = top_meta {
                    let fmt_hdr = self.create_format(
                        &header_font,
                        DWRITE_FONT_WEIGHT_BOLD,
                        pm.weekday_dip * s,
                        strings.is_arabic,
                    )?;
                    if strings.is_arabic {
                        let block = self.measure_single(&fmt_hdr, &meta)?;
                        rows.push((
                            SceneRow::Single {
                                block,
                                use_accent: cfg.accent_first_letter,
                                use_secondary: !cfg.accent_first_letter,
                            },
                            2.0 * s,
                        ));
                    } else {
                        let track = pm.tracking_primary * tracking_mul * s;
                        let block = self.measure_tracked(&fmt_hdr, &meta, track)?;
                        rows.push((
                            SceneRow::Tracked {
                                block,
                                accent_first: show_weekday && cfg.accent_first_letter,
                                use_secondary: true,
                            },
                            2.0 * s,
                        ));
                    }
                }

                if show_time {
                    let fmt_time = self.create_format(
                        &bold_font,
                        DWRITE_FONT_WEIGHT_EXTRA_BOLD,
                        pm.time_dip * s,
                        false,
                    )?;
                    let fmt_period = self.create_format(
                        &header_font,
                        DWRITE_FONT_WEIGHT_BOLD,
                        pm.period_dip * s,
                        strings.is_arabic,
                    )?;
                    let block = self.measure_tabular_time(
                        &fmt_time,
                        &fmt_period,
                        &strings.time_digits,
                        strings.time_period,
                        s,
                    )?;
                    rows.push((
                        SceneRow::TabularTime {
                            block,
                            accent_colon: false,
                            use_secondary: false,
                        },
                        0.0,
                    ));
                }
            }

            ClockPreset::MinimalLine => {
                let ui_font = self.resolve_font(
                    &cfg.font_family,
                    &["Segoe UI Variable Text", "Segoe UI"],
                    strings.is_arabic,
                );

                let time_block = if show_time {
                    let fmt_time = self.create_format(
                        &ui_font,
                        DWRITE_FONT_WEIGHT_SEMI_BOLD,
                        pm.time_dip * s,
                        false,
                    )?;
                    let fmt_period = self.create_format(
                        &ui_font,
                        DWRITE_FONT_WEIGHT_MEDIUM,
                        pm.period_dip * s,
                        strings.is_arabic,
                    )?;
                    Some(self.measure_tabular_time(
                        &fmt_time,
                        &fmt_period,
                        &strings.time_digits,
                        strings.time_period,
                        s,
                    )?)
                } else {
                    None
                };

                let meta_text = match (show_weekday, show_date) {
                    (true, true) => Some(strings.date_compact.clone()),
                    (true, false) => Some(strings.weekday_title.clone()),
                    (false, true) => Some(strings.date_full.clone()),
                    (false, false) => None,
                };
                let meta_block = if let Some(meta) = meta_text {
                    let fmt_meta = self.create_format(
                        &ui_font,
                        DWRITE_FONT_WEIGHT_NORMAL,
                        pm.date_dip * s,
                        strings.is_arabic,
                    )?;
                    Some(self.measure_single(&fmt_meta, &meta)?)
                } else {
                    None
                };

                rows.push((
                    SceneRow::MinimalInline {
                        time: time_block,
                        meta: meta_block,
                        dot_radius: (2.6 * s).max(2.0),
                        dot_gap: 13.0 * s,
                        is_arabic: strings.is_arabic,
                    },
                    0.0,
                ));
            }
        }

        // Remove trailing gap from the last visible row.
        if let Some(last) = rows.last_mut() {
            last.1 = 0.0;
        }

        // Proportionally refine any Editorial accent divider bar to match the measured text rows.
        let mut text_max_w = 0.0f32;
        for (r, _) in &rows {
            if !matches!(r, SceneRow::AccentBar { .. }) {
                text_max_w = text_max_w.max(r.width());
            }
        }
        if cfg.preset == ClockPreset::Editorial {
            let target_bar_w = (text_max_w * 0.62).clamp(80.0 * s, 260.0 * s);
            for (r, _) in &mut rows {
                if let SceneRow::AccentBar { width, .. } = r {
                    *width = target_bar_w;
                }
            }
        }

        let mut content_w = 1.0f32;
        let mut content_h = 0.0f32;
        for (r, gap) in &rows {
            content_w = content_w.max(r.width());
            content_h += r.height() + *gap;
        }

        let is_glass_pill = cfg.preset == ClockPreset::GlassPill;
        let pad_x = pm.pad_x * s;
        let pad_y = pm.pad_y * s;
        let corner_radius = pm.corner_radius * s;
        let margin_x = 24.0 * s;
        let margin_y = 20.0 * s;

        let raw_w = (content_w + pad_x * 2.0 + margin_x * 2.0).ceil() as i32;
        let raw_h = (content_h + pad_y * 2.0 + margin_y * 2.0).ceil() as i32;
        // Round up to even dimensions so centering math stays pixel-clean.
        let canvas_w = ((raw_w + 1) & !1).clamp(64, 3200);
        let canvas_h = ((raw_h + 1) & !1).clamp(40, 1600);

        Ok(ClockScene {
            rows,
            content_w,
            content_h,
            margin_x,
            margin_y,
            pad_x,
            pad_y,
            corner_radius,
            is_glass_pill,
            canvas_w,
            canvas_h,
            px_scale: s,
            dpi_scale,
        })
    }

    fn render_to_dib(
        &mut self,
        cfg: &DesktopClockConfig,
        live_accent: [f32; 3],
        strings: &ClockStrings,
        dpi_scale: f32,
        include_drag_hit_box: bool,
    ) -> Result<RenderedDib, String> {
        let scene = self.build_scene(cfg, strings, dpi_scale)?;
        let palette = resolve_palette(cfg, live_accent);

        for attempt in 0..2 {
            let dib = create_top_down_bgra_dib(scene.canvas_w, scene.canvas_h)?;
            let subrect = RECT {
                left: 0,
                top: 0,
                right: scene.canvas_w,
                bottom: scene.canvas_h,
            };

            let draw_res = unsafe {
                self.dc_rt
                    .BindDC(dib.mem_dc, &subrect)
                    .map_err(|e| format!("BindDC: {e}"))?;
                self.dc_rt.BeginDraw();
                self.dc_rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                self.dc_rt
                    .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                self.dc_rt.Clear(Some(&D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.0,
                }));

                let paint_err = paint_scene(
                    &self.dc_rt,
                    &scene,
                    cfg.alignment,
                    &palette,
                    include_drag_hit_box,
                );
                let end_err = self.dc_rt.EndDraw(None, None);
                let _ = GdiFlush();
                paint_err.and_then(|()| end_err.map_err(|e| format!("EndDraw: {e}")))
            };

            match draw_res {
                Ok(()) => return Ok(dib),
                Err(err) => {
                    drop(dib);
                    if attempt == 0 {
                        if let Ok(fresh) = unsafe { Self::create_dc_target(&self.d2d) } {
                            self.dc_rt = fresh;
                            continue;
                        }
                    }
                    return Err(err);
                }
            }
        }

        Err("render_to_dib failed after retry".into())
    }
}

fn create_top_down_bgra_dib(width: i32, height: i32) -> Result<RenderedDib, String> {
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // Top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    unsafe {
        let mem_dc = CreateCompatibleDC(None);
        if mem_dc.is_invalid() {
            return Err("CreateCompatibleDC failed".into());
        }
        let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbmp = match CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0) {
            Ok(b) if !b.is_invalid() => b,
            Ok(_) => {
                let _ = DeleteDC(mem_dc);
                return Err("CreateDIBSection returned invalid HBITMAP".into());
            }
            Err(e) => {
                let _ = DeleteDC(mem_dc);
                return Err(format!("CreateDIBSection: {e}"));
            }
        };
        let old_obj = SelectObject(mem_dc, hbmp);
        Ok(RenderedDib {
            mem_dc,
            hbmp,
            old_obj,
            bits_ptr: bits_ptr as *const u8,
            width,
            height,
        })
    }
}

struct PaintBrushes {
    primary: ID2D1SolidColorBrush,
    secondary: ID2D1SolidColorBrush,
    accent: ID2D1SolidColorBrush,
    shadow_bloom: ID2D1SolidColorBrush,
    shadow_halo: ID2D1SolidColorBrush,
    shadow_tight: ID2D1SolidColorBrush,
    pill_bg: ID2D1SolidColorBrush,
    pill_border: ID2D1SolidColorBrush,
    pill_sheen: ID2D1SolidColorBrush,
}

unsafe fn solid_brush(
    rt: &ID2D1RenderTarget,
    c: &D2D1_COLOR_F,
) -> Result<ID2D1SolidColorBrush, String> {
    rt.CreateSolidColorBrush(c, None)
        .map_err(|e| format!("CreateSolidColorBrush: {e}"))
}

unsafe fn create_brushes(
    rt: &ID2D1RenderTarget,
    p: &ClockPalette,
) -> Result<PaintBrushes, String> {
    Ok(PaintBrushes {
        primary: solid_brush(rt, &p.primary)?,
        secondary: solid_brush(rt, &p.secondary)?,
        accent: solid_brush(rt, &p.accent)?,
        shadow_bloom: solid_brush(rt, &p.shadow_bloom)?,
        shadow_halo: solid_brush(rt, &p.shadow_halo)?,
        shadow_tight: solid_brush(rt, &p.shadow_tight)?,
        pill_bg: solid_brush(rt, &p.pill_bg)?,
        pill_border: solid_brush(rt, &p.pill_border)?,
        pill_sheen: solid_brush(rt, &p.pill_sheen)?,
    })
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_layout_with_shadow(
    rt: &ID2D1RenderTarget,
    layout: &IDWriteTextLayout,
    x: f32,
    y: f32,
    fg_brush: &ID2D1SolidColorBrush,
    brushes: &PaintBrushes,
    shadow_strength: f32,
    px_scale: f32,
) {
    if shadow_strength > 0.01 {
        // Wide feathered bloom + subtle horizontal halo + crisp ground shadow.
        rt.DrawTextLayout(
            D2D_POINT_2F {
                x: x - 0.8 * px_scale,
                y: y + 2.2 * px_scale,
            },
            layout,
            &brushes.shadow_halo,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
        );
        rt.DrawTextLayout(
            D2D_POINT_2F {
                x: x + 0.8 * px_scale,
                y: y + 2.2 * px_scale,
            },
            layout,
            &brushes.shadow_halo,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
        );
        rt.DrawTextLayout(
            D2D_POINT_2F {
                x,
                y: y + 2.7 * px_scale,
            },
            layout,
            &brushes.shadow_bloom,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
        );
        rt.DrawTextLayout(
            D2D_POINT_2F {
                x,
                y: y + 1.15 * px_scale,
            },
            layout,
            &brushes.shadow_tight,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
        );
    }
    rt.DrawTextLayout(
        D2D_POINT_2F { x, y },
        layout,
        fg_brush,
        D2D1_DRAW_TEXT_OPTIONS_NONE,
    );
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_tabular_time(
    rt: &ID2D1RenderTarget,
    block: &TabularTimeBlock,
    x: f32,
    y: f32,
    fg_brush: &ID2D1SolidColorBrush,
    accent_colon: bool,
    brushes: &PaintBrushes,
    shadow_strength: f32,
    px_scale: f32,
) {
    for cell in &block.cells {
        let brush = if cell.is_colon && accent_colon {
            &brushes.accent
        } else {
            fg_brush
        };
        draw_layout_with_shadow(
            rt,
            &cell.layout,
            x + cell.x_offset,
            y + cell.y_offset,
            brush,
            brushes,
            shadow_strength,
            px_scale,
        );
    }
    if let Some((p_layout, px, py)) = &block.period {
        draw_layout_with_shadow(
            rt,
            p_layout,
            x + *px,
            y + *py,
            &brushes.secondary,
            brushes,
            shadow_strength,
            px_scale,
        );
    }
}

unsafe fn draw_accent_dot(
    rt: &ID2D1RenderTarget,
    cx: f32,
    cy: f32,
    dot_radius: f32,
    brushes: &PaintBrushes,
    shadow_strength: f32,
    px_scale: f32,
) {
    if shadow_strength > 0.01 {
        let sh = D2D1_ELLIPSE {
            point: D2D_POINT_2F {
                x: cx,
                y: cy + 1.2 * px_scale,
            },
            radiusX: dot_radius,
            radiusY: dot_radius,
        };
        rt.FillEllipse(&sh, &brushes.shadow_tight);
    }
    let ell = D2D1_ELLIPSE {
        point: D2D_POINT_2F { x: cx, y: cy },
        radiusX: dot_radius,
        radiusY: dot_radius,
    };
    rt.FillEllipse(&ell, &brushes.accent);
}

unsafe fn paint_scene(
    rt: &ID2D1RenderTarget,
    scene: &ClockScene,
    align: ClockAlign,
    palette: &ClockPalette,
    include_drag_hit_box: bool,
) -> Result<(), String> {
    let brushes = create_brushes(rt, palette)?;
    let s = scene.px_scale;

    let content_left = scene.margin_x + scene.pad_x;
    let content_top = scene.margin_y + scene.pad_y;

    if scene.is_glass_pill {
        let pill_rect = D2D_RECT_F {
            left: scene.margin_x,
            top: scene.margin_y,
            right: scene.margin_x + scene.content_w + scene.pad_x * 2.0,
            bottom: scene.margin_y + scene.content_h + scene.pad_y * 2.0,
        };
        if palette.shadow_strength > 0.01 {
            let shadow_far = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: pill_rect.left - 1.5 * s,
                    top: pill_rect.top + 3.5 * s,
                    right: pill_rect.right + 1.5 * s,
                    bottom: pill_rect.bottom + 5.5 * s,
                },
                radiusX: scene.corner_radius + 1.5 * s,
                radiusY: scene.corner_radius + 1.5 * s,
            };
            rt.FillRoundedRectangle(&shadow_far, &brushes.shadow_bloom);
        }
        let rr = D2D1_ROUNDED_RECT {
            rect: pill_rect,
            radiusX: scene.corner_radius,
            radiusY: scene.corner_radius,
        };
        rt.FillRoundedRectangle(&rr, &brushes.pill_bg);

        // Top inner specular glass sheen hairline
        let sheen_inset = (scene.corner_radius * 0.72).min((pill_rect.right - pill_rect.left) * 0.25);
        let sheen_h = (1.1 * scene.dpi_scale).max(1.0);
        let sheen_rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: pill_rect.left + sheen_inset,
                top: pill_rect.top + 1.1 * scene.dpi_scale,
                right: pill_rect.right - sheen_inset,
                bottom: pill_rect.top + 1.1 * scene.dpi_scale + sheen_h,
            },
            radiusX: sheen_h * 0.5,
            radiusY: sheen_h * 0.5,
        };
        rt.FillRoundedRectangle(&sheen_rr, &brushes.pill_sheen);

        // Outer refractive spectral accent border
        let border_w = (1.2 * scene.dpi_scale).max(1.0);
        rt.DrawRoundedRectangle(&rr, &brushes.pill_border, border_w, None);
    } else if include_drag_hit_box {
        // Imperceptible 1/255 alpha hit-box inside the text footprint makes dragging
        // effortless anywhere over wide-tracked letters without pixel-hunting strokes,
        // while keeping outer margins at alpha == 0.
        let hit_brush = rt
            .CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 1.0 / 255.0,
                },
                None,
            )
            .map_err(|e| format!("CreateSolidColorBrush(hit): {e}"))?;
        let pad = 6.0 * s;
        let hit_rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: (content_left - pad).max(4.0),
                top: (content_top - pad).max(4.0),
                right: (content_left + scene.content_w + pad).min(scene.canvas_w as f32 - 4.0),
                bottom: (content_top + scene.content_h + pad).min(scene.canvas_h as f32 - 4.0),
            },
            radiusX: 10.0 * s,
            radiusY: 10.0 * s,
        };
        rt.FillRoundedRectangle(&hit_rr, &hit_brush);
    }

    let mut y = content_top;
    for (row, gap) in &scene.rows {
        let rw = row.width();
        let rh = row.height();
        let x = match align {
            ClockAlign::Left => content_left,
            ClockAlign::Center => content_left + (scene.content_w - rw) * 0.5,
            ClockAlign::Right => content_left + (scene.content_w - rw),
        };

        match row {
            SceneRow::Single {
                block,
                use_accent,
                use_secondary,
            } => {
                let brush = if *use_accent {
                    &brushes.accent
                } else if *use_secondary {
                    &brushes.secondary
                } else {
                    &brushes.primary
                };
                draw_layout_with_shadow(
                    rt,
                    &block.layout,
                    x,
                    y,
                    brush,
                    &brushes,
                    palette.shadow_strength,
                    s,
                );
            }
            SceneRow::Tracked {
                block,
                accent_first,
                use_secondary,
            } => {
                let base_brush = if *use_secondary {
                    &brushes.secondary
                } else {
                    &brushes.primary
                };
                let mut first_colored = false;
                for g in &block.glyphs {
                    if !g.is_visible {
                        continue;
                    }
                    let brush = if *accent_first && !first_colored {
                        first_colored = true;
                        &brushes.accent
                    } else {
                        base_brush
                    };
                    draw_layout_with_shadow(
                        rt,
                        &g.layout,
                        x + g.x_offset,
                        y,
                        brush,
                        &brushes,
                        palette.shadow_strength,
                        s,
                    );
                }
            }
            SceneRow::TabularTime {
                block,
                accent_colon,
                use_secondary,
            } => {
                let brush = if *use_secondary {
                    &brushes.secondary
                } else {
                    &brushes.primary
                };
                draw_tabular_time(
                    rt,
                    block,
                    x,
                    y,
                    brush,
                    *accent_colon,
                    &brushes,
                    palette.shadow_strength,
                    s,
                );
            }
            SceneRow::AccentBar { width, height } => {
                let rad = *height * 0.5;
                if palette.shadow_strength > 0.01 {
                    let sh_rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: x,
                            top: y + 1.4 * s,
                            right: x + *width,
                            bottom: y + *height + 1.4 * s,
                        },
                        radiusX: rad,
                        radiusY: rad,
                    };
                    rt.FillRoundedRectangle(&sh_rr, &brushes.shadow_tight);
                }
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + *width,
                        bottom: y + *height,
                    },
                    radiusX: rad,
                    radiusY: rad,
                };
                rt.FillRoundedRectangle(&rr, &brushes.accent);
            }
            SceneRow::MinimalInline {
                time,
                meta,
                dot_radius,
                dot_gap,
                is_arabic,
            } => match (time, meta) {
                (Some(t), Some(m)) => {
                    let ty = y + (rh - t.height) * 0.5;
                    let my = y + (rh - m.height) * 0.52;
                    let dot_cy = y + rh * 0.52;
                    if *is_arabic {
                        // Natural RTL reading flow: Time on the right, Date on the left.
                        draw_layout_with_shadow(
                            rt,
                            &m.layout,
                            x,
                            my,
                            &brushes.secondary,
                            &brushes,
                            palette.shadow_strength,
                            s,
                        );
                        let dot_cx = x + m.width + *dot_gap + *dot_radius;
                        draw_accent_dot(
                            rt,
                            dot_cx,
                            dot_cy,
                            *dot_radius,
                            &brushes,
                            palette.shadow_strength,
                            s,
                        );
                        let tx = dot_cx + *dot_radius + *dot_gap;
                        draw_tabular_time(
                            rt,
                            t,
                            tx,
                            ty,
                            &brushes.primary,
                            false,
                            &brushes,
                            palette.shadow_strength,
                            s,
                        );
                    } else {
                        draw_tabular_time(
                            rt,
                            t,
                            x,
                            ty,
                            &brushes.primary,
                            false,
                            &brushes,
                            palette.shadow_strength,
                            s,
                        );
                        let dot_cx = x + t.width + *dot_gap + *dot_radius;
                        draw_accent_dot(
                            rt,
                            dot_cx,
                            dot_cy,
                            *dot_radius,
                            &brushes,
                            palette.shadow_strength,
                            s,
                        );
                        let mx = dot_cx + *dot_radius + *dot_gap;
                        draw_layout_with_shadow(
                            rt,
                            &m.layout,
                            mx,
                            my,
                            &brushes.secondary,
                            &brushes,
                            palette.shadow_strength,
                            s,
                        );
                    }
                }
                (Some(t), None) => {
                    draw_tabular_time(
                        rt,
                        t,
                        x,
                        y,
                        &brushes.primary,
                        false,
                        &brushes,
                        palette.shadow_strength,
                        s,
                    );
                }
                (None, Some(m)) => {
                    draw_layout_with_shadow(
                        rt,
                        &m.layout,
                        x,
                        y,
                        &brushes.primary,
                        &brushes,
                        palette.shadow_strength,
                        s,
                    );
                }
                (None, None) => {}
            },
        }

        y += rh + *gap;
    }

    Ok(())
}

// ---- Desktop Z-Order Pinning & Per-Monitor DPI ----

unsafe fn monitor_dpi_scale(m: &MonitorRect) -> f32 {
    let pt = POINT {
        x: m.bounds.left + m.width() / 2,
        y: m.bounds.top + m.height() / 2,
    };
    let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    if !hmon.is_invalid() {
        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok()
            && (72..=480).contains(&dpi_x)
        {
            return (dpi_x as f32 / 96.0).clamp(0.75, 3.0);
        }
    }
    1.0
}

/// Finds the top-level desktop host window owning `SHELLDLL_DefView` (works on Windows 10,
/// Windows 11 23H2 WorkerW, and Windows 11 24H2/26H2 RaisedDesktop Progman).
unsafe fn find_defview_host_hwnd() -> Option<HWND> {
    let def_w = to_wide_null("SHELLDLL_DefView");
    let prog_w = to_wide_null("Progman");

    if let Ok(progman) = FindWindowW(PCWSTR(prog_w.as_ptr()), PCWSTR::null()) {
        if !progman.0.is_null() {
            if let Ok(dv) = FindWindowExW(progman, None, PCWSTR(def_w.as_ptr()), PCWSTR::null()) {
                if !dv.0.is_null() {
                    return Some(progman);
                }
            }
        }
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let def = to_wide_null("SHELLDLL_DefView");
        if let Ok(dv) = FindWindowExW(hwnd, None, PCWSTR(def.as_ptr()), PCWSTR::null()) {
            if !dv.0.is_null() {
                *(lparam.0 as *mut HWND) = hwnd;
                return BOOL(0);
            }
        }
        BOOL(1)
    }

    let mut found = HWND::default();
    let _ = EnumWindows(Some(enum_cb), LPARAM(&mut found as *mut HWND as isize));
    if !found.0.is_null() {
        return Some(found);
    }

    find_desktop_host().map(|h| match h {
        DesktopHost::ProgmanRaised { progman, .. } => progman,
        DesktopHost::ClassicWorkerW { workerw } => workerw,
    })
}

/// Scans `GW_HWNDPREV` upward from `desktop_host`, skipping own-PID and invisible windows,
/// returning the lowest visible normal window above the desktop so inserting after it places
/// our clock behind all apps & taskbar while staying cleanly above the wallpaper host.
unsafe fn compute_desktop_insert_after(desktop_host: HWND, own_pid: u32) -> HWND {
    let mut cur = GetWindow(desktop_host, GW_HWNDPREV).unwrap_or_default();
    while !cur.0.is_null() {
        let mut pid = 0u32;
        GetWindowThreadProcessId(cur, Some(&mut pid));
        if pid != own_pid && IsWindowVisible(cur).as_bool() {
            return cur;
        }
        cur = GetWindow(cur, GW_HWNDPREV).unwrap_or_default();
    }
    HWND_TOP
}

unsafe fn is_overlay_z_order_healthy(hwnd: HWND, desktop_host: HWND, own_pid: u32) -> bool {
    let mut cur = GetWindow(desktop_host, GW_HWNDPREV).unwrap_or_default();
    while !cur.0.is_null() {
        if cur == hwnd {
            return true;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(cur, Some(&mut pid));
        if pid != own_pid && IsWindowVisible(cur).as_bool() {
            return false;
        }
        cur = GetWindow(cur, GW_HWNDPREV).unwrap_or_default();
    }
    false
}

unsafe fn pin_overlay_z_order(hwnd: HWND, desktop_host: Option<HWND>, own_pid: u32) {
    let host = match desktop_host {
        Some(h) if !h.0.is_null() && IsWindow(h).as_bool() => h,
        _ => match find_defview_host_hwnd() {
            Some(h) => h,
            None => return,
        },
    };
    let insert_after = compute_desktop_insert_after(host, own_pid);
    let _ = SetWindowPos(
        hwnd,
        insert_after,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING,
    );
}

// ---- Isolated Desktop Clock Process Runtime (`--clock`) ----

struct OverlayWindow {
    hwnd: HWND,
    monitor: MonitorRect,
    mon_key: String,
    dpi_scale: f32,
    width: i32,
    height: i32,
}

struct OverlayTag {
    ctrl_hwnd: HWND,
    mon_key: String,
}

struct ClockRuntime {
    ctrl_hwnd: HWND,
    own_pid: u32,
    cfg: AppConfig,
    live_accent: [f32; 3],
    renderer: ClockRenderer,
    overlays: Vec<OverlayWindow>,
    last_desktop_host: Option<HWND>,
    last_render_key: String,
    dragging_mon_key: Option<String>,
}

impl ClockRuntime {
    unsafe fn destroy_all_overlays(&mut self) {
        let old = std::mem::take(&mut self.overlays);
        for o in old {
            if !o.hwnd.0.is_null() && IsWindow(o.hwnd).as_bool() {
                let _ = DestroyWindow(o.hwnd);
            }
        }
    }

    unsafe fn rebuild_overlays(&mut self) {
        self.destroy_all_overlays();
        self.last_desktop_host = find_defview_host_hwnd();

        let all_mons = enum_monitors();
        let targets = select_target_monitors(
            &all_mons,
            self.cfg.clock.monitor_mode,
            self.cfg.clock.monitor_index,
        );
        if targets.is_empty() {
            return;
        }

        let cls_w = to_wide_null(OVERLAY_CLASS_NAME);
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let ex_style = overlay_ex_style(self.cfg.clock.locked);

        for mon in targets {
            let key = monitor_key(&mon);
            let dpi_scale = monitor_dpi_scale(&mon);
            let Ok(hwnd) = CreateWindowExW(
                ex_style,
                PCWSTR(cls_w.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                mon.bounds.left,
                mon.bounds.top,
                200,
                100,
                None,
                None,
                hinst,
                None,
            ) else {
                continue;
            };
            let tag = Box::into_raw(Box::new(OverlayTag {
                ctrl_hwnd: self.ctrl_hwnd,
                mon_key: key.clone(),
            }));
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, tag as isize);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            pin_overlay_z_order(hwnd, self.last_desktop_host, self.own_pid);

            self.overlays.push(OverlayWindow {
                hwnd,
                monitor: mon,
                mon_key: key,
                dpi_scale,
                width: 200,
                height: 100,
            });
        }

        self.paint_all_overlays(true);
    }

    unsafe fn apply_locked_style_to_overlays(&self) {
        let target_ex = overlay_ex_style(self.cfg.clock.locked).0 as i32;
        for o in &self.overlays {
            if !o.hwnd.0.is_null() && IsWindow(o.hwnd).as_bool() {
                let cur = GetWindowLongW(o.hwnd, GWL_EXSTYLE);
                if cur != target_ex {
                    let _ = SetWindowLongW(o.hwnd, GWL_EXSTYLE, target_ex);
                    let _ = SetWindowPos(
                        o.hwnd,
                        None,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE
                            | SWP_NOSIZE
                            | SWP_NOZORDER
                            | SWP_NOACTIVATE
                            | SWP_FRAMECHANGED
                            | SWP_NOSENDCHANGING,
                    );
                }
            }
        }
    }

    unsafe fn paint_all_overlays(&mut self, force: bool) {
        let st = GetLocalTime();
        let strings = format_clock_strings(&st, &self.cfg.clock, self.cfg.language);
        let key = strings.render_key();
        if !force && key == self.last_render_key {
            return;
        }
        self.last_render_key = key;

        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let src_pt = POINT { x: 0, y: 0 };
        let include_hit_box = !self.cfg.clock.locked;

        for o in &mut self.overlays {
            if o.hwnd.0.is_null() || !IsWindow(o.hwnd).as_bool() {
                continue;
            }
            o.dpi_scale = monitor_dpi_scale(&o.monitor);
            let Ok(dib) = self.renderer.render_to_dib(
                &self.cfg.clock,
                self.live_accent,
                &strings,
                o.dpi_scale,
                include_hit_box,
            ) else {
                continue;
            };
            o.width = dib.width;
            o.height = dib.height;

            let (ox, oy) = resolve_monitor_offset(&self.cfg.clock, &o.mon_key);
            let dst_pt = compute_overlay_origin(&o.monitor, o.width, o.height, ox, oy, o.dpi_scale);
            let sz = SIZE {
                cx: o.width,
                cy: o.height,
            };
            let _ = UpdateLayeredWindow(
                o.hwnd,
                None,
                Some(&dst_pt),
                Some(&sz),
                dib.mem_dc,
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            // `dib` drops right here, releasing HBITMAP + HDC immediately (near-zero idle GDI handles).
        }
    }

    unsafe fn arm_clock_timer(&self) {
        let st = GetLocalTime();
        let delay = next_tick_delay_ms(&st, self.cfg.clock.show_seconds);
        let _ = KillTimer(self.ctrl_hwnd, CLOCK_TIMER_ID);
        let _ = SetTimer(self.ctrl_hwnd, CLOCK_TIMER_ID, delay, None);
    }

    unsafe fn reload_config_and_apply(&mut self) {
        let new_cfg = AppConfig::load();
        if !new_cfg.clock.enabled {
            PostQuitMessage(0);
            return;
        }
        let monitors_changed = self.cfg.clock.monitor_mode != new_cfg.clock.monitor_mode
            || self.cfg.clock.monitor_index != new_cfg.clock.monitor_index;
        self.cfg = new_cfg;
        self.live_accent = load_live_accent_rgb(&self.cfg);

        if monitors_changed || self.overlays.is_empty() {
            self.rebuild_overlays();
        } else {
            self.apply_locked_style_to_overlays();
            self.paint_all_overlays(true);
            for o in &self.overlays {
                pin_overlay_z_order(o.hwnd, self.last_desktop_host, self.own_pid);
            }
        }
        self.arm_clock_timer();
    }

    unsafe fn handle_watchdog(&mut self) {
        if self.dragging_mon_key.is_some() {
            return;
        }
        let all_mons = enum_monitors();
        let expected = select_target_monitors(
            &all_mons,
            self.cfg.clock.monitor_mode,
            self.cfg.clock.monitor_index,
        );
        let topology_changed = expected.len() != self.overlays.len()
            || expected
                .iter()
                .zip(self.overlays.iter())
                .any(|(m, o)| {
                    m.bounds.left != o.monitor.bounds.left
                        || m.bounds.top != o.monitor.bounds.top
                        || m.bounds.right != o.monitor.bounds.right
                        || m.bounds.bottom != o.monitor.bounds.bottom
                        || o.hwnd.0.is_null()
                        || !IsWindow(o.hwnd).as_bool()
                });
        if topology_changed {
            self.rebuild_overlays();
            self.arm_clock_timer();
            return;
        }

        let cur_host = find_defview_host_hwnd();
        let host_changed = cur_host != self.last_desktop_host;
        self.last_desktop_host = cur_host;

        if let Some(host) = cur_host {
            for o in &self.overlays {
                if host_changed || !is_overlay_z_order_healthy(o.hwnd, host, self.own_pid) {
                    pin_overlay_z_order(o.hwnd, Some(host), self.own_pid);
                }
            }
        }

        // Catch silent wall-clock jumps (e.g. NTP sync or wake without WM_TIMECHANGE).
        let st = GetLocalTime();
        let strings = format_clock_strings(&st, &self.cfg.clock, self.cfg.language);
        if strings.render_key() != self.last_render_key {
            self.paint_all_overlays(true);
            self.arm_clock_timer();
        }
    }

    unsafe fn handle_drag_moved(&mut self, mon_key: &str, new_x: i32, new_y: i32) {
        let Some(idx) = self.overlays.iter().position(|o| o.mon_key == mon_key) else {
            return;
        };
        let o = &self.overlays[idx];
        let (ox, oy) =
            compute_offset_from_origin(&o.monitor, new_x, new_y, o.width, o.height, o.dpi_scale);

        if self.cfg.clock.sync_positions {
            self.cfg.clock.offset_x = ox;
            self.cfg.clock.offset_y = oy;
            for (i, other) in self.overlays.iter().enumerate() {
                if i == idx || other.hwnd.0.is_null() || !IsWindow(other.hwnd).as_bool() {
                    continue;
                }
                let pt = compute_overlay_origin(
                    &other.monitor,
                    other.width,
                    other.height,
                    ox,
                    oy,
                    other.dpi_scale,
                );
                let _ = SetWindowPos(
                    other.hwnd,
                    None,
                    pt.x,
                    pt.y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSENDCHANGING,
                );
            }
        } else {
            self.cfg
                .clock
                .per_monitor_offsets
                .insert(mon_key.to_string(), [ox, oy]);
        }
    }

    unsafe fn handle_drag_finished(&mut self, mon_key: &str, hwnd: HWND) {
        self.dragging_mon_key = None;
        let Some(idx) = self.overlays.iter().position(|o| o.mon_key == mon_key) else {
            return;
        };
        let mut wr = RECT::default();
        if GetWindowRect(hwnd, &mut wr).is_err() {
            return;
        }
        let o = &self.overlays[idx];
        let (ox, oy) =
            compute_offset_from_origin(&o.monitor, wr.left, wr.top, o.width, o.height, o.dpi_scale);

        let sync = self.cfg.clock.sync_positions;
        if sync {
            self.cfg.clock.offset_x = ox;
            self.cfg.clock.offset_y = oy;
        } else {
            self.cfg
                .clock
                .per_monitor_offsets
                .insert(mon_key.to_string(), [ox, oy]);
        }

        let key_owned = mon_key.to_string();
        AppConfig::update_on_disk(|disk| {
            if sync {
                disk.clock.offset_x = ox;
                disk.clock.offset_y = oy;
            } else {
                disk.clock.per_monitor_offsets.insert(key_owned, [ox, oy]);
            }
        });

        // Snap cleanly if dragged past clamp bounds and refresh Z-order.
        self.paint_all_overlays(true);
        for ov in &self.overlays {
            pin_overlay_z_order(ov.hwnd, self.last_desktop_host, self.own_pid);
        }
    }
}

fn overlay_ex_style(locked: bool) -> WINDOW_EX_STYLE {
    let mut ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    if locked {
        ex |= WS_EX_TRANSPARENT;
    }
    ex
}

unsafe extern "system" fn controller_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ClockRuntime;
    let tb_msg = TASKBAR_CREATED_MSG.load(Ordering::Acquire);

    if !ptr.is_null() {
        let rt = &mut *ptr;
        if tb_msg != 0 && msg == tb_msg {
            rt.rebuild_overlays();
            rt.arm_clock_timer();
            return LRESULT(0);
        }

        match msg {
            WM_TIMER => {
                if wparam.0 == CLOCK_TIMER_ID {
                    rt.arm_clock_timer();
                    rt.paint_all_overlays(false);
                } else if wparam.0 == WATCH_TIMER_ID {
                    rt.handle_watchdog();
                }
                return LRESULT(0);
            }
            WM_CLOCK_RELOAD => {
                rt.reload_config_and_apply();
                return LRESULT(0);
            }
            WM_CLOCK_SHUTDOWN | WM_CLOSE => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            WM_CLOCK_THEME_CHANGED => {
                rt.live_accent = load_live_accent_rgb(&rt.cfg);
                rt.paint_all_overlays(true);
                return LRESULT(0);
            }
            WM_CLOCK_REFRESH | WM_DISPLAYCHANGE | WM_DPICHANGED => {
                rt.rebuild_overlays();
                rt.arm_clock_timer();
                return LRESULT(0);
            }
            WM_TIMECHANGE | WM_SETTINGCHANGE => {
                rt.paint_all_overlays(true);
                rt.arm_clock_timer();
                return LRESULT(0);
            }
            WM_POWERBROADCAST => {
                let ev = wparam.0 as u32;
                if ev == PBT_APMRESUMEAUTOMATIC || ev == PBT_APMRESUMESUSPEND {
                    rt.rebuild_overlays();
                    rt.arm_clock_timer();
                }
                return LRESULT(1);
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn overlay_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let tag_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OverlayTag;

    if msg == WM_NCDESTROY {
        if !tag_ptr.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(tag_ptr));
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    if !tag_ptr.is_null() {
        let tag = &*tag_ptr;
        let rt_ptr = if !tag.ctrl_hwnd.0.is_null() && IsWindow(tag.ctrl_hwnd).as_bool() {
            GetWindowLongPtrW(tag.ctrl_hwnd, GWLP_USERDATA) as *mut ClockRuntime
        } else {
            std::ptr::null_mut()
        };

        if !rt_ptr.is_null() {
            let rt = &mut *rt_ptr;
            match msg {
                WM_WINDOWPOSCHANGING => {
                    let wp = &mut *(lparam.0 as *mut WINDOWPOS);
                    if (wp.flags.0 & SWP_NOZORDER.0) == 0 {
                        let host = match rt.last_desktop_host {
                            Some(h) if !h.0.is_null() && IsWindow(h).as_bool() => Some(h),
                            _ => {
                                let fresh = find_defview_host_hwnd();
                                rt.last_desktop_host = fresh;
                                fresh
                            }
                        };
                        if let Some(host) = host {
                            wp.hwndInsertAfter = compute_desktop_insert_after(host, rt.own_pid);
                        }
                    }
                    return LRESULT(0);
                }
                WM_NCHITTEST => {
                    if rt.cfg.clock.locked {
                        return LRESULT(HTTRANSPARENT as isize);
                    }
                    return LRESULT(HTCAPTION as isize);
                }
                WM_SETCURSOR => {
                    if !rt.cfg.clock.locked {
                        if let Ok(cur) = LoadCursorW(None, IDC_SIZEALL) {
                            SetCursor(cur);
                            return LRESULT(1);
                        }
                    } else if let Ok(cur) = LoadCursorW(None, IDC_ARROW) {
                        SetCursor(cur);
                        return LRESULT(1);
                    }
                }
                WM_ENTERSIZEMOVE => {
                    if !rt.cfg.clock.locked {
                        rt.dragging_mon_key = Some(tag.mon_key.clone());
                    }
                    return LRESULT(0);
                }
                WM_WINDOWPOSCHANGED => {
                    if rt.dragging_mon_key.as_deref() == Some(tag.mon_key.as_str()) {
                        let wp = &*(lparam.0 as *const WINDOWPOS);
                        if (wp.flags.0 & SWP_NOMOVE.0) == 0 {
                            rt.handle_drag_moved(&tag.mon_key, wp.x, wp.y);
                        }
                    }
                    return LRESULT(0);
                }
                WM_EXITSIZEMOVE => {
                    if rt.dragging_mon_key.as_deref() == Some(tag.mon_key.as_str()) {
                        rt.handle_drag_finished(&tag.mon_key, hwnd);
                    }
                    return LRESULT(0);
                }
                WM_DPICHANGED => {
                    let _ = PostMessageW(tag.ctrl_hwnd, WM_CLOCK_REFRESH, WPARAM(0), LPARAM(0));
                    return LRESULT(0);
                }
                _ => {}
            }
        }
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn spawn_ipc_listener(
    ctrl_hwnd: HWND,
    e_reload: HANDLE,
    e_shutdown: HANDLE,
    e_wp: HANDLE,
    e_stop: HANDLE,
) -> std::thread::JoinHandle<()> {
    let target_raw = ctrl_hwnd.0 as isize;
    let raw_handles = [
        e_reload.0 as isize,
        e_shutdown.0 as isize,
        e_wp.0 as isize,
        e_stop.0 as isize,
    ];
    std::thread::spawn(move || {
        let target = HWND(target_raw as *mut _);
        let handles = [
            HANDLE(raw_handles[0] as *mut _),
            HANDLE(raw_handles[1] as *mut _),
            HANDLE(raw_handles[2] as *mut _),
            HANDLE(raw_handles[3] as *mut _),
        ];
        loop {
            let res = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
            if res == WAIT_OBJECT_0 {
                unsafe {
                    let _ = PostMessageW(target, WM_CLOCK_RELOAD, WPARAM(0), LPARAM(0));
                }
            } else if res.0 == WAIT_OBJECT_0.0 + 1 {
                unsafe {
                    let _ = PostMessageW(target, WM_CLOCK_SHUTDOWN, WPARAM(0), LPARAM(0));
                }
                break;
            } else if res.0 == WAIT_OBJECT_0.0 + 2 {
                unsafe {
                    let _ = PostMessageW(target, WM_CLOCK_THEME_CHANGED, WPARAM(0), LPARAM(0));
                }
            } else {
                break;
            }
        }
    })
}

/// Entry point for the isolated zero-overhead desktop clock process (`tayf.exe --clock`).
pub fn run_desktop_clock() {
    init_dpi_and_com();

    unsafe {
        let mutex_w = to_wide_null(CLOCK_MUTEX_NAME);
        let Ok(hmutex) = CreateMutexW(None, true, PCWSTR(mutex_w.as_ptr())) else {
            return;
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(hmutex);
            let _ = signal_named_event(CLOCK_EVT_RELOAD);
            return;
        }

        let cfg = AppConfig::load();
        if !cfg.clock.enabled {
            let _ = CloseHandle(hmutex);
            return;
        }

        let Ok(renderer) = ClockRenderer::new() else {
            let _ = CloseHandle(hmutex);
            return;
        };

        let tb_w = to_wide_null("TaskbarCreated");
        TASKBAR_CREATED_MSG.store(RegisterWindowMessageW(PCWSTR(tb_w.as_ptr())), Ordering::Release);

        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let ctrl_cls_w = to_wide_null(CTRL_CLASS_NAME);
        let overlay_cls_w = to_wide_null(OVERLAY_CLASS_NAME);

        let wc_ctrl = WNDCLASSW {
            lpfnWndProc: Some(controller_wndproc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(ctrl_cls_w.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc_ctrl);

        let wc_overlay = WNDCLASSW {
            lpfnWndProc: Some(overlay_wndproc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(overlay_cls_w.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc_overlay);

        // Hidden top-level controller window (NOT HWND_MESSAGE so it receives TaskbarCreated,
        // WM_DISPLAYCHANGE, WM_TIMECHANGE, WM_SETTINGCHANGE, and WM_POWERBROADCAST!).
        let Ok(ctrl_hwnd) = CreateWindowExW(
            Default::default(),
            PCWSTR(ctrl_cls_w.as_ptr()),
            PCWSTR::null(),
            Default::default(),
            0,
            0,
            0,
            0,
            None,
            None,
            hinst,
            None,
        ) else {
            let _ = CloseHandle(hmutex);
            return;
        };

        // Named IPC events + internal unnamed stop event for 0% CPU WaitForMultipleObjects.
        let reload_w = to_wide_null(CLOCK_EVT_RELOAD);
        let shutdown_w = to_wide_null(CLOCK_EVT_SHUTDOWN);
        let wp_w = to_wide_null(WALLPAPER_CHANGED_EVT);

        let e_reload = CreateEventW(None, false, false, PCWSTR(reload_w.as_ptr())).ok();
        let e_shutdown = CreateEventW(None, false, false, PCWSTR(shutdown_w.as_ptr())).ok();
        let e_wp = CreateEventW(None, false, false, PCWSTR(wp_w.as_ptr())).ok();
        let e_stop = CreateEventW(None, true, false, PCWSTR::null()).ok();

        let live_accent = load_live_accent_rgb(&cfg);
        let runtime = Box::new(ClockRuntime {
            ctrl_hwnd,
            own_pid: std::process::id(),
            cfg,
            live_accent,
            renderer,
            overlays: Vec::new(),
            last_desktop_host: None,
            last_render_key: String::new(),
            dragging_mon_key: None,
        });
        let rt_ptr = Box::into_raw(runtime);
        SetWindowLongPtrW(ctrl_hwnd, GWLP_USERDATA, rt_ptr as isize);

        // Background IPC listener thread (true 0.00% CPU while idle via INFINITE wait).
        let ipc_thread = if let (Some(er), Some(es), Some(ew), Some(est)) =
            (e_reload, e_shutdown, e_wp, e_stop)
        {
            Some(spawn_ipc_listener(ctrl_hwnd, er, es, ew, est))
        } else {
            None
        };

        {
            let rt = &mut *rt_ptr;
            rt.rebuild_overlays();
            rt.arm_clock_timer();
        }
        let _ = SetTimer(ctrl_hwnd, WATCH_TIMER_ID, WATCH_INTERVAL_MS, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        // Clean deterministic teardown: wake IPC thread, stop timers, destroy overlays, drop runtime.
        if let Some(est) = e_stop {
            let _ = SetEvent(est);
        }
        if let Some(th) = ipc_thread {
            let _ = th.join();
        }

        let _ = KillTimer(ctrl_hwnd, CLOCK_TIMER_ID);
        let _ = KillTimer(ctrl_hwnd, WATCH_TIMER_ID);

        (*rt_ptr).destroy_all_overlays();
        SetWindowLongPtrW(ctrl_hwnd, GWLP_USERDATA, 0);
        let _ = DestroyWindow(ctrl_hwnd);
        drop(Box::from_raw(rt_ptr));

        for h in [e_stop, e_wp, e_shutdown, e_reload].into_iter().flatten() {
            let _ = CloseHandle(h);
        }
        let _ = CloseHandle(hmutex);
    }
}

// ---- Pure Headless Offscreen Self-Test (Never Opens a Visible Window) ----

/// Headless verification of Direct2D + DirectWrite offscreen rendering across all 5 presets
/// in both English and Arabic, verifying premultiplied alpha invariants, tabular digits,
/// and hex color parsing without ever creating a visible window.
pub fn self_test_desktop_clock() -> Result<(), String> {
    let _com = ComGuard::new();

    // 1. Verify hex color parser.
    let c1 = parse_hex_rgb("#7AA2F7").ok_or("parse_hex_rgb failed on #7AA2F7")?;
    if (c1[0] - 122.0 / 255.0).abs() > 0.002 || (c1[2] - 247.0 / 255.0).abs() > 0.002 {
        return Err(format!("Unexpected RGB for #7AA2F7: {c1:?}"));
    }
    if parse_hex_rgb("FF8800").is_none() || parse_hex_rgb("#F80").is_none() {
        return Err("parse_hex_rgb failed on valid shorthand / unprefixed hex".into());
    }
    if parse_hex_rgb("#GGGGGG").is_some() || parse_hex_rgb("12345").is_some() {
        return Err("parse_hex_rgb accepted invalid hex string".into());
    }

    // 2. Verify EN/AR 12h/24h/seconds formatting.
    let sample_st = SYSTEMTIME {
        wYear: 2026,
        wMonth: 12,
        wDayOfWeek: 6,
        wDay: 26,
        wHour: 16,
        wMinute: 35,
        wSecond: 9,
        wMilliseconds: 250,
    };
    let mut fmt_cfg = DesktopClockConfig {
        time_24h: false,
        show_seconds: true,
        clock_lang: ClockLanguage::English,
        ..DesktopClockConfig::default()
    };
    let en = format_clock_strings(&sample_st, &fmt_cfg, AppLanguage::English);
    if en.weekday_upper != "SATURDAY"
        || en.date_full != "26 DECEMBER 2026"
        || en.time_digits != "04:35:09"
        || en.time_period != Some("PM")
    {
        return Err(format!("Unexpected EN clock format: {en:?}"));
    }
    fmt_cfg.time_24h = true;
    fmt_cfg.clock_lang = ClockLanguage::Arabic;
    let ar = format_clock_strings(&sample_st, &fmt_cfg, AppLanguage::English);
    if ar.weekday_upper != "السبت"
        || ar.date_full != "26 ديسمبر 2026"
        || ar.time_digits != "16:35:09"
        || ar.time_period.is_some()
    {
        return Err(format!("Unexpected AR clock format: {ar:?}"));
    }

    // 3. Create headless D2D + DWrite renderer and verify tabular fixed-width digit invariance.
    let mut renderer = ClockRenderer::new()?;
    let tab_fmt = renderer.create_format("Segoe UI", DWRITE_FONT_WEIGHT_SEMI_BOLD, 48.0, false)?;
    let per_fmt = renderer.create_format("Segoe UI", DWRITE_FONT_WEIGHT_MEDIUM, 18.0, false)?;
    let narrow = renderer.measure_tabular_time(&tab_fmt, &per_fmt, "11:11", Some("AM"), 1.0)?;
    let wide = renderer.measure_tabular_time(&tab_fmt, &per_fmt, "08:48", Some("AM"), 1.0)?;
    if (narrow.width - wide.width).abs() > 0.05 {
        return Err(format!(
            "Tabular digit width drifted: 11:11={} vs 08:48={}",
            narrow.width, wide.width
        ));
    }

    // 4. Render all 5 ClockPreset variants in both English & Arabic into offscreen 32-bpp BGRA DIBs.
    let live_accent = [122.0 / 255.0, 162.0 / 255.0, 247.0 / 255.0];
    for &preset in ClockPreset::ALL {
        for lang in [AppLanguage::English, AppLanguage::Arabic] {
            let cfg = DesktopClockConfig {
                enabled: true,
                preset,
                alignment: ClockAlign::Center,
                show_weekday: true,
                show_date: true,
                show_time: true,
                time_24h: false,
                show_seconds: false,
                clock_lang: if lang.is_arabic() {
                    ClockLanguage::Arabic
                } else {
                    ClockLanguage::English
                },
                accent_first_letter: true,
                ..DesktopClockConfig::default()
            };
            let strings = format_clock_strings(&sample_st, &cfg, lang);
            let dib = renderer.render_to_dib(&cfg, live_accent, &strings, 1.0, false)?;
            if dib.width < 64 || dib.height < 40 {
                return Err(format!(
                    "Preset {:?} ({lang:?}) produced tiny surface {}x{}",
                    preset, dib.width, dib.height
                ));
            }

            let px = dib.bgra_pixels();
            if px.len() != (dib.width as usize) * (dib.height as usize) * 4 {
                return Err("DIB buffer size mismatch".into());
            }

            // Outer corner (0, 0) must remain completely transparent.
            if px[3] != 0 {
                return Err(format!(
                    "Preset {:?} ({lang:?}) corner pixel not transparent (a={})",
                    preset, px[3]
                ));
            }

            let mut visible_count = 0usize;
            for &[b, g, r, a] in px.as_chunks::<4>().0 {
                if b > a || g > a || r > a {
                    return Err(format!(
                        "Preset {:?} ({lang:?}) violated premultiplied alpha BGRA=[{b},{g},{r},{a}]",
                        preset
                    ));
                }
                if a > 16 {
                    visible_count += 1;
                }
            }
            if visible_count < 150 {
                return Err(format!(
                    "Preset {:?} ({lang:?}) rendered too few visible pixels ({visible_count})",
                    preset
                ));
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_mon(left: i32, top: i32, w: i32, h: i32, primary: bool) -> MonitorRect {
        MonitorRect {
            bounds: RECT {
                left,
                top,
                right: left + w,
                bottom: top + h,
            },
            work: RECT {
                left,
                top,
                right: left + w,
                bottom: top + h - 48,
            },
            is_primary: primary,
        }
    }

    #[test]
    fn hex_color_parsing_handles_valid_shorthand_and_invalid() {
        let rgb = parse_hex_rgb("#7AA2F7").expect("valid 6-digit hex");
        assert!((rgb[0] - 122.0 / 255.0).abs() < 1e-4);
        assert!((rgb[1] - 162.0 / 255.0).abs() < 1e-4);
        assert!((rgb[2] - 247.0 / 255.0).abs() < 1e-4);

        let short = parse_hex_rgb("#f80").expect("valid 3-digit hex");
        assert!((short[0] - 1.0).abs() < 1e-4);
        assert!((short[1] - 0x88 as f32 / 255.0).abs() < 1e-4);
        assert!(short[2].abs() < 1e-4);

        assert!(parse_hex_rgb("  FFFFFF ").is_some());
        assert!(parse_hex_rgb("").is_none());
        assert!(parse_hex_rgb("#12345").is_none());
        assert!(parse_hex_rgb("#ZZZZZZ").is_none());
    }

    #[test]
    fn clock_formatting_12h_24h_seconds_en_and_ar() {
        let midnight = SYSTEMTIME {
            wYear: 2026,
            wMonth: 1,
            wDayOfWeek: 0,
            wDay: 4,
            wHour: 0,
            wMinute: 5,
            wSecond: 7,
            wMilliseconds: 0,
        };
        let mut cfg = DesktopClockConfig {
            time_24h: false,
            show_seconds: false,
            clock_lang: ClockLanguage::English,
            ..DesktopClockConfig::default()
        };
        let s = format_clock_strings(&midnight, &cfg, AppLanguage::English);
        assert_eq!(s.weekday_upper, "SUNDAY");
        assert_eq!(s.date_full, "4 JANUARY 2026");
        assert_eq!(s.date_compact, "Sunday, 4 Jan");
        assert_eq!(s.time_digits, "12:05");
        assert_eq!(s.time_period, Some("AM"));

        cfg.time_24h = true;
        cfg.show_seconds = true;
        let s24 = format_clock_strings(&midnight, &cfg, AppLanguage::English);
        assert_eq!(s24.time_digits, "00:05:07");
        assert_eq!(s24.time_period, None);

        let noon = SYSTEMTIME {
            wHour: 12,
            wMinute: 0,
            wSecond: 0,
            wDayOfWeek: 5,
            wMonth: 12,
            wDay: 25,
            wYear: 2026,
            wMilliseconds: 0,
        };
        cfg.time_24h = false;
        cfg.show_seconds = false;
        cfg.clock_lang = ClockLanguage::Arabic;
        let ar = format_clock_strings(&noon, &cfg, AppLanguage::English);
        assert_eq!(ar.weekday_upper, "الجمعة");
        assert_eq!(ar.date_full, "25 ديسمبر 2026");
        assert_eq!(ar.date_compact, "الجمعة، 25 ديسمبر");
        assert_eq!(ar.time_digits, "12:00");
        assert_eq!(ar.time_period, Some("م"));
        assert!(ar.is_arabic);

        cfg.clock_lang = ClockLanguage::FollowApp;
        let follow_ar = format_clock_strings(&noon, &cfg, AppLanguage::Arabic);
        assert!(follow_ar.is_arabic);
        let follow_en = format_clock_strings(&noon, &cfg, AppLanguage::English);
        assert!(!follow_en.is_arabic);
    }

    #[test]
    fn next_tick_delay_aligns_past_minute_and_second_boundaries() {
        let st_mid = SYSTEMTIME {
            wSecond: 20,
            wMilliseconds: 250,
            ..Default::default()
        };
        assert_eq!(next_tick_delay_ms(&st_mid, false), 39_765);
        assert_eq!(next_tick_delay_ms(&st_mid, true), 765);

        let st_edge = SYSTEMTIME {
            wSecond: 59,
            wMilliseconds: 995,
            ..Default::default()
        };
        assert_eq!(next_tick_delay_ms(&st_edge, false), 50);
        assert_eq!(next_tick_delay_ms(&st_edge, true), 50);
    }

    #[test]
    fn monitor_selection_respects_all_primary_and_specific_modes() {
        let mons = vec![
            mk_mon(-1920, 0, 1920, 1080, false),
            mk_mon(0, 0, 2560, 1440, true),
            mk_mon(2560, 0, 1920, 1080, false),
        ];

        assert_eq!(select_target_monitors(&mons, ClockMonitorMode::All, 0).len(), 3);

        let pri = select_target_monitors(&mons, ClockMonitorMode::Primary, 0);
        assert_eq!(pri.len(), 1);
        assert!(pri[0].is_primary);
        assert_eq!(pri[0].width(), 2560);

        let spec = select_target_monitors(&mons, ClockMonitorMode::Specific, 2);
        assert_eq!(spec.len(), 1);
        assert_eq!(spec[0].bounds.left, 2560);

        // Out-of-range specific index clamps safely to the last available monitor.
        let clamped = select_target_monitors(&mons, ClockMonitorMode::Specific, 99);
        assert_eq!(clamped.len(), 1);
        assert_eq!(clamped[0].bounds.left, 2560);
    }

    #[test]
    fn preset_metrics_and_offset_roundtrip_are_consistent() {
        for &p in ClockPreset::ALL {
            let m_en = preset_metrics(p, false);
            let m_ar = preset_metrics(p, true);
            assert!(m_en.time_dip > 10.0 && m_en.date_dip > 10.0);
            // Arabic tracking must ALWAYS be zero so cursive letters stay connected.
            assert_eq!(m_ar.tracking_primary, 0.0);
            assert_eq!(m_ar.tracking_secondary, 0.0);
        }

        let mon = mk_mon(0, 0, 2560, 1440, true);
        let dpi = 1.5f32;
        let origin = compute_overlay_origin(&mon, 600, 240, 120, -140, dpi);
        let (rx, ry) = compute_offset_from_origin(&mon, origin.x, origin.y, 600, 240, dpi);
        assert!((rx - 120).abs() <= 1, "expected ~120, got {rx}");
        assert!((ry - (-140)).abs() <= 1, "expected ~-140, got {ry}");
    }

    #[test]
    fn headless_self_test_renders_all_presets_en_and_ar() {
        self_test_desktop_clock().expect("headless desktop clock self-test should pass");
    }
}
