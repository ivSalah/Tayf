use crate::config::{
    AppConfig, AppLanguage, CardEdges, PickerStyle, SourceMode,
    TransitionKind, WeMonitorMode,
};
use crate::daemon::open_or_focus_settings;
use crate::i18n::{
    style_label, tr, transition_label, we_monitor_mode_label, wh_sort_label,
};
use crate::motion::{
    ease_out_cubic, expand_bezier, project_momentum_target, Spring1D, SpringColor,
    EXPAND_DURATION_SECS, MOMENTUM_DECAY_LAMBDA, OMEGA_ACCENT, OMEGA_CLOSE, OMEGA_HOVER,
    OMEGA_MORPH, OMEGA_OPEN, OMEGA_PEEK, OMEGA_SCROLL, REDUCE_MOTION_DURATION_SECS, SURPRISE_OMEGA,
};
use crate::shaders::get_shader_bytecodes;
use crate::transition::{
    abort_expand_preview_to_old, create_d3d11_device, create_texture_srv,
    get_recent_visual_wallpaper, park_warm_d3d11, spawn_expand_desktop_handoff,
    spawn_random_transition_async, spawn_transition_fast_async, spawn_we_live_reveal_async,
    take_or_create_d3d11, uv_scale_uniform_to_fill, CardOriginSpec, ExpandHandoffRequest,
    PredecodedTransition, TransitionCB,
};
use crate::wallhaven::{
    download_bytes, download_preview_bytes, download_to_folder_with_progress,
    find_existing_download, search_wallhaven, WallhavenEntry,
};
use crate::wallpaper_engine::{
    detect_active_we_wallpaper_id, is_wallpaper_engine_running, scan_wallpaper_engine, WeEntry,
};
use crate::win_util::{
    decode_image_bytes_wic, decode_image_file_wic, enum_monitors,
    expected_prepared_wallpaper_path, extract_vibrant_accent,
    get_wallpaper_for_monitor, init_dpi_and_com, list_local_wallpapers, load_wallhaven_disk_cache,
    monitor_at_cursor, play_ui_sound, save_wallhaven_disk_cache, to_wide_null,
    transcoded_wallpaper_path, window_dpi_scale, ComGuard,
    MonitorRect, RgbaImage, UiSound, WicDecoderSession,
};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1RenderTarget, ID2D1SolidColorBrush,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11BlendState, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader,
    ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D,
    ID3D11VertexShader, D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BLEND_DESC,
    D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD, D3D11_BUFFER_DESC,
    D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_CPU_ACCESS_READ, D3D11_FILTER_MIN_MAG_MIP_LINEAR,
    D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_RENDER_TARGET_BLEND_DESC, D3D11_SAMPLER_DESC,
    D3D11_TEXTURE2D_DESC, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
    D3D11_VIEWPORT,
};
use windows::Win32::Graphics::DirectComposition::{DCompositionCreateDevice, IDCompositionDevice};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_LIGHT, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_READING_DIRECTION_RIGHT_TO_LEFT,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain2, DXGI_ERROR_DEVICE_REMOVED,
    DXGI_ERROR_DEVICE_RESET, DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_SHIFT};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetWindowLongPtrW,
    LoadCursorW, MsgWaitForMultipleObjects, PeekMessageW, RegisterClassW, SetCursor,
    SetForegroundWindow, SetWindowLongPtrW, ShowWindow, TranslateMessage, CS_DBLCLKS,
    GWLP_USERDATA, IDC_ARROW, IDC_HAND, MSG, PM_REMOVE, QS_ALLINPUT, SW_HIDE, SW_SHOW, WM_CHAR,
    WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DROPFILES, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCDESTROY,
    WM_SETCURSOR, WNDCLASSW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

// Picker chrome & dimmed backdrop tokens sourced directly from the unified `crate::theme` module.
use crate::theme::{picker_theme_tokens as picker_chrome_theme, Radius as ThemeRadius};

fn is_wallpaper_cache_path(p: &std::path::Path) -> bool {
    let s = p.to_string_lossy().to_ascii_lowercase();
    s.contains("\\wallpapercache\\") || s.contains("/wallpapercache/")
}

/// Resolves the active local wallpaper path strictly on a background worker thread
/// (safe to call `expected_prepared_wallpaper_path` / `fs::metadata` without ever touching UI thread).
fn resolve_matching_local_path_bg(
    paths: &[PathBuf],
    live_wp: Option<&std::path::Path>,
    mon_saved: Option<&str>,
    last_wp: &str,
) -> Option<PathBuf> {
    let trans_path = transcoded_wallpaper_path();
    let live_is_transcoded = live_wp.is_some_and(|lw| {
        lw.to_string_lossy()
            .eq_ignore_ascii_case(&trans_path.to_string_lossy())
    });
    let live_is_cache = live_wp.is_some_and(is_wallpaper_cache_path);

    if let Some(lw) = live_wp.filter(|_| !live_is_transcoded && !live_is_cache) {
        let lw_str = lw.to_string_lossy();
        if let Some(found) = paths
            .iter()
            .find(|p| p.to_string_lossy().eq_ignore_ascii_case(&lw_str))
        {
            return Some(found.clone());
        }
    }

    if let Some(lw) = live_wp.filter(|_| live_is_cache) {
        let lw_str = lw.to_string_lossy();
        for cand in [mon_saved, Some(last_wp).filter(|s| !s.is_empty())]
            .into_iter()
            .flatten()
        {
            if expected_prepared_wallpaper_path(std::path::Path::new(cand))
                .to_string_lossy()
                .eq_ignore_ascii_case(&lw_str)
            {
                if let Some(found) = paths
                    .iter()
                    .find(|p| p.to_string_lossy().eq_ignore_ascii_case(cand))
                {
                    return Some(found.clone());
                }
            }
        }
        if paths.len() <= 600 {
            if let Some(found) = paths.iter().find(|p| {
                expected_prepared_wallpaper_path(p)
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&lw_str)
            }) {
                return Some(found.clone());
            }
        }
    }

    if live_wp.is_none() || live_is_transcoded || live_is_cache {
        for cand in [mon_saved, Some(last_wp).filter(|s| !s.is_empty())]
            .into_iter()
            .flatten()
        {
            if let Some(found) = paths
                .iter()
                .find(|p| p.to_string_lossy().eq_ignore_ascii_case(cand))
            {
                return Some(found.clone());
            }
        }
    }
    None
}

/// Finds the exact filtered card index matching the current monitor's active static wallpaper,
/// handling raw Windows paths, Tayf's transcoded `WallpaperCache\<hash>.jpg` paths,
/// per-monitor history (`last_wallpapers_by_monitor`), and `last_wallpaper` fallback.
#[cfg_attr(not(test), allow(dead_code))]
fn find_matching_local_item(
    all_items: &[PickerItem],
    filtered: &[usize],
    live_wp: Option<&std::path::Path>,
    mon_saved: Option<&str>,
    last_wp: &str,
) -> Option<usize> {
    let trans_path = transcoded_wallpaper_path();
    let live_is_transcoded = live_wp.is_some_and(|lw| {
        lw.to_string_lossy()
            .eq_ignore_ascii_case(&trans_path.to_string_lossy())
    });
    let live_is_cache = live_wp.is_some_and(is_wallpaper_cache_path);

    // 1. Direct match against Windows' real current wallpaper path for this monitor.
    if let Some(lw) = live_wp.filter(|_| !live_is_transcoded && !live_is_cache) {
        let lw_str = lw.to_string_lossy();
        if let Some(pos) = filtered.iter().position(|&idx| {
            all_items[idx]
                .full_path
                .to_string_lossy()
                .eq_ignore_ascii_case(&lw_str)
        }) {
            return Some(pos);
        }
    }

    // 2. If Windows points to Tayf's transcoded WallpaperCache JPEG, verify per-monitor/last path
    //    via O(1) expected-cache hash match before scanning folder entries.
    if let Some(lw) = live_wp.filter(|_| live_is_cache) {
        let lw_str = lw.to_string_lossy();
        for cand in [mon_saved, Some(last_wp).filter(|s| !s.is_empty())]
            .into_iter()
            .flatten()
        {
            if expected_prepared_wallpaper_path(std::path::Path::new(cand))
                .to_string_lossy()
                .eq_ignore_ascii_case(&lw_str)
            {
                if let Some(pos) = filtered.iter().position(|&idx| {
                    all_items[idx]
                        .full_path
                        .to_string_lossy()
                        .eq_ignore_ascii_case(cand)
                }) {
                    return Some(pos);
                }
            }
        }
        // Fallback hash check for moderate folders (e.g., if applied before config tracked per-monitor).
        if filtered.len() <= 600 {
            if let Some(pos) = filtered.iter().position(|&idx| {
                expected_prepared_wallpaper_path(&all_items[idx].full_path)
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&lw_str)
            }) {
                return Some(pos);
            }
        }
    }

    // 3. Fallback to per-monitor saved original path (when Windows only reports TranscodedWallpaper),
    //    then global `last_wallpaper` — ONLY when live_wp is absent/transcoded/cache so we NEVER
    //    override a newer wallpaper the user set outside Tayf!
    if live_wp.is_none() || live_is_transcoded || live_is_cache {
        for cand in [mon_saved, Some(last_wp).filter(|s| !s.is_empty())]
            .into_iter()
            .flatten()
        {
            if let Some(pos) = filtered.iter().position(|&idx| {
                all_items[idx]
                    .full_path
                    .to_string_lossy()
                    .eq_ignore_ascii_case(cand)
            }) {
                return Some(pos);
            }
        }
    }

    None
}

/// Finds the exact filtered card index matching the active Wallpaper Engine wallpaper on this monitor
/// using both WE's own `config.json` active ID and Tayf's persisted `last_we_wallpaper`.
fn find_matching_we_item(
    all_items: &[PickerItem],
    filtered: &[usize],
    active_we_id: Option<&str>,
    last_we_proj: &str,
) -> Option<usize> {
    if let Some(id) = active_we_id.filter(|s| !s.is_empty()) {
        if let Some(pos) = filtered
            .iter()
            .position(|&idx| all_items[idx].we_id.eq_ignore_ascii_case(id))
        {
            return Some(pos);
        }
    }
    let last_clean = last_we_proj.trim();
    if !last_clean.is_empty() {
        let norm_last = last_clean.replace('/', "\\");
        if let Some(pos) = filtered.iter().position(|&idx| {
            all_items[idx]
                .we_project_json
                .to_string_lossy()
                .replace('/', "\\")
                .eq_ignore_ascii_case(&norm_last)
        }) {
            return Some(pos);
        }
        if let Some(dir_id) = std::path::Path::new(&norm_last)
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy())
        {
            if let Some(pos) = filtered
                .iter()
                .position(|&idx| all_items[idx].we_id.eq_ignore_ascii_case(&dir_id))
            {
                return Some(pos);
            }
        }
    }
    None
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CardCB {
    viewport_size: [f32; 2],
    center_px: [f32; 2],
    half_size_px: [f32; 2],
    uv_scale: [f32; 2],

    rotation_rad: f32,
    skew_x: f32,
    tilt_y: f32,
    corner_rad_px: f32,

    opacity: f32,
    border_px: f32,
    depth_dim: f32,
    shadow_strength: f32,

    border_color: [f32; 4],

    pass_mode: f32,
    backdrop_dim: f32,
    uv_offset: [f32; 2],

    wp_pos_mode: f32,
    light_pos_norm: [f32; 2],
    sheen_strength: f32,
}

// Compile-time verification that Rust CardCB matches HLSL cbuffer CardCB field-by-field.
const _: () = {
    assert!(std::mem::size_of::<CardCB>() == 112);
    assert!(std::mem::offset_of!(CardCB, viewport_size) == 0);
    assert!(std::mem::offset_of!(CardCB, center_px) == 8);
    assert!(std::mem::offset_of!(CardCB, half_size_px) == 16);
    assert!(std::mem::offset_of!(CardCB, uv_scale) == 24);
    assert!(std::mem::offset_of!(CardCB, rotation_rad) == 32);
    assert!(std::mem::offset_of!(CardCB, skew_x) == 36);
    assert!(std::mem::offset_of!(CardCB, tilt_y) == 40);
    assert!(std::mem::offset_of!(CardCB, corner_rad_px) == 44);
    assert!(std::mem::offset_of!(CardCB, opacity) == 48);
    assert!(std::mem::offset_of!(CardCB, border_px) == 52);
    assert!(std::mem::offset_of!(CardCB, depth_dim) == 56);
    assert!(std::mem::offset_of!(CardCB, shadow_strength) == 60);
    assert!(std::mem::offset_of!(CardCB, border_color) == 64);
    assert!(std::mem::offset_of!(CardCB, pass_mode) == 80);
    assert!(std::mem::offset_of!(CardCB, backdrop_dim) == 84);
    assert!(std::mem::offset_of!(CardCB, uv_offset) == 88);
    assert!(std::mem::offset_of!(CardCB, wp_pos_mode) == 96);
    assert!(std::mem::offset_of!(CardCB, light_pos_norm) == 100);
    assert!(std::mem::offset_of!(CardCB, sheen_strength) == 108);
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ThumbState {
    Unloaded,
    Queued,
    Loaded,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HdState {
    Idle,
    Queued,
    Loaded,
    Failed,
}

struct PickerItem {
    name: String,
    name_lower: String,
    full_path: PathBuf,
    is_online: bool,
    is_we: bool,
    we_id: String,
    we_project_json: PathBuf,
    we_badge: &'static str,
    wh_id: String,
    wh_full_url: String,
    resolution_label: String,
    img_w: u32,
    img_h: u32,
    accent: [f32; 4],
    srv: Option<ID3D11ShaderResourceView>,
    thumb_state: ThumbState,
    hd_state: HdState,
    hover_spring: Spring1D,
}

enum SourceMsg {
    LocalPaths {
        gen_id: u64,
        paths: Vec<PathBuf>,
        live_wp: Option<PathBuf>,
        we_running: bool,
        matched_path: Option<PathBuf>,
    },
    WeEntries {
        gen_id: u64,
        exe: PathBuf,
        entries: Vec<WeEntry>,
        active_we_id: Option<String>,
    },
    WallhavenEntries {
        gen_id: u64,
        page: u32,
        entries: Vec<WallhavenEntry>,
    },
    WallhavenThumb {
        gen_id: u64,
        index: usize,
        img: RgbaImage,
        accent: [f32; 4],
    },
    Error {
        gen_id: u64,
        message: String,
        missing_folder: bool,
    },
}

struct LocalThumbJob {
    gen_id: u64,
    item_idx: usize,
    /// Position inside the current filtered view (used for nearest-to-center priority).
    filter_pos: usize,
    path: PathBuf,
    max_w: u32,
}

struct LocalThumbResult {
    gen_id: u64,
    item_idx: usize,
    decoded: Option<(Arc<RgbaImage>, [f32; 4])>,
}

const WH_HD_PREVIEW_MAX_W: u32 = 1280;

struct WhHdJob {
    gen_id: u64,
    item_idx: usize,
    filter_pos: usize,
    wh_id: String,
    full_url: String,
    download_folder: String,
}

struct WhHdResult {
    gen_id: u64,
    item_idx: usize,
    decoded: Option<(Arc<RgbaImage>, [f32; 4])>,
}

struct WhHdQueueState {
    jobs: Vec<WhHdJob>,
    center_pos: usize,
    list_len: usize,
    closed: bool,
}

/// Center-priority Wallhaven HD preview upgrader: upgrades the focused card and its
/// immediate visible neighbors (`circular_dist <= 4`) from Wallhaven's tiny 300 px
/// thumbnail to crisp 1280 px HD without wasting bandwidth on off-screen cards.
struct WhHdQueue {
    inner: Mutex<WhHdQueueState>,
    cv: Condvar,
}

impl WhHdQueue {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(WhHdQueueState {
                jobs: Vec::new(),
                center_pos: 0,
                list_len: 1,
                closed: false,
            }),
            cv: Condvar::new(),
        })
    }

    fn update_center(&self, center_pos: usize, list_len: usize) {
        if let Ok(mut st) = self.inner.lock() {
            let new_len = list_len.max(1);
            if st.center_pos != center_pos || st.list_len != new_len {
                st.center_pos = center_pos;
                st.list_len = new_len;
                if !st.jobs.is_empty() {
                    self.cv.notify_all();
                }
            }
        }
    }

    fn push(&self, job: WhHdJob) {
        if let Ok(mut st) = self.inner.lock() {
            if st.closed {
                return;
            }
            if !st.jobs.iter().any(|j| j.gen_id == job.gen_id && j.item_idx == job.item_idx) {
                st.jobs.push(job);
            }
            self.cv.notify_one();
        }
    }

    fn try_pop_nearest_locked(st: &mut WhHdQueueState, cur_gen: u64) -> Option<WhHdJob> {
        let center = st.center_pos;
        let len = st.list_len.max(1);
        st.jobs.retain(|j| j.gen_id == cur_gen);
        let mut best_i: Option<usize> = None;
        let mut best_d = usize::MAX;
        for (i, j) in st.jobs.iter().enumerate() {
            let d = circular_dist(j.filter_pos, center, len);
            if d <= 4 && d < best_d {
                best_d = d;
                best_i = Some(i);
                if d == 0 {
                    break;
                }
            }
        }
        best_i.map(|i| st.jobs.swap_remove(i))
    }

    fn pop_nearest(&self, active_gen: &AtomicU64) -> Option<WhHdJob> {
        let mut st = self.inner.lock().ok()?;
        loop {
            let cur_gen = active_gen.load(Ordering::Acquire);
            if let Some(job) = Self::try_pop_nearest_locked(&mut st, cur_gen) {
                return Some(job);
            }
            if st.closed {
                return None;
            }
            st = self.cv.wait(st).ok()?;
        }
    }

    fn close(&self) {
        if let Ok(mut st) = self.inner.lock() {
            st.closed = true;
            st.jobs.clear();
            self.cv.notify_all();
        }
    }
}

/// Byte-budgeted in-memory LRU cache of decoded thumbnails inside the warm `--gpu-helper` process.
/// Caps BOTH total pixel bytes (`max_bytes`) and entry count so 1280px HD previews can never bloat RAM,
/// and is explicitly cleared in `release_cached_picker_factories()` on idle exit.
struct ThumbMemCache {
    max_entries: usize,
    max_bytes: usize,
    total_bytes: usize,
    entries: VecDeque<(String, Arc<RgbaImage>, [f32; 4], usize)>,
}

const THUMB_MEM_CACHE_MAX_BYTES: usize = 10 * 1024 * 1024; // 10 MB strict CPU RAM cap (WFT3 disk cache + VRAM hold the rest)

impl ThumbMemCache {
    fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            max_bytes: max_bytes.max(1024 * 1024),
            total_bytes: 0,
            entries: VecDeque::with_capacity(max_entries.min(128)),
        }
    }

    fn get(&mut self, key: &str) -> Option<(Arc<RgbaImage>, [f32; 4])> {
        let idx = self.entries.iter().position(|(k, _, _, _)| k == key)?;
        let entry = self.entries.remove(idx)?;
        let out = (Arc::clone(&entry.1), entry.2);
        self.entries.push_front(entry);
        Some(out)
    }

    fn insert(&mut self, key: String, img: Arc<RgbaImage>, accent: [f32; 4]) {
        let item_bytes = img.pixels.len();
        if let Some(idx) = self.entries.iter().position(|(k, _, _, _)| k == &key) {
            if let Some(old) = self.entries.remove(idx) {
                self.total_bytes = self.total_bytes.saturating_sub(old.3);
            }
        }
        if item_bytes > self.max_bytes {
            return;
        }
        while self.entries.len() >= self.max_entries
            || self.total_bytes.saturating_add(item_bytes) > self.max_bytes
        {
            if let Some(evicted) = self.entries.pop_back() {
                self.total_bytes = self.total_bytes.saturating_sub(evicted.3);
            } else {
                break;
            }
        }
        self.total_bytes = self.total_bytes.saturating_add(item_bytes);
        self.entries.push_front((key, img, accent, item_bytes));
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.total_bytes = 0;
    }
}

type WarmDirEntry = (String, Option<std::time::SystemTime>, Vec<PathBuf>);

static WARM_THUMB_MEM_CACHE: OnceLock<Mutex<ThumbMemCache>> = OnceLock::new();
static WARM_DIR_CACHE: OnceLock<Mutex<Option<WarmDirEntry>>> = OnceLock::new();

fn warm_thumb_cache() -> &'static Mutex<ThumbMemCache> {
    WARM_THUMB_MEM_CACHE
        .get_or_init(|| Mutex::new(ThumbMemCache::new(24, THUMB_MEM_CACHE_MAX_BYTES)))
}

fn warm_dir_cache() -> &'static Mutex<Option<WarmDirEntry>> {
    WARM_DIR_CACHE.get_or_init(|| Mutex::new(None))
}

fn thumb_mem_key(path: &std::path::Path, max_w: u32) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Some(format!("{}|{}|{}|{}", path.to_string_lossy(), meta.len(), mtime, max_w))
}

/// Center-priority thumbnail work queue: workers always decode the card closest to the live
/// scroll center first and discard stale scrolled-past jobs automatically.
struct ThumbQueueState {
    jobs: Vec<LocalThumbJob>,
    center_pos: usize,
    list_len: usize,
    closed: bool,
}

struct PriorityThumbQueue {
    inner: Mutex<ThumbQueueState>,
    cv: Condvar,
}

impl PriorityThumbQueue {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(ThumbQueueState {
                jobs: Vec::new(),
                center_pos: 0,
                list_len: 1,
                closed: false,
            }),
            cv: Condvar::new(),
        })
    }

    fn update_center(&self, center_pos: usize, list_len: usize) {
        if let Ok(mut st) = self.inner.lock() {
            st.center_pos = center_pos;
            st.list_len = list_len.max(1);
        }
    }

    fn push(&self, job: LocalThumbJob) {
        if let Ok(mut st) = self.inner.lock() {
            if st.closed {
                return;
            }
            if !st.jobs.iter().any(|j| j.gen_id == job.gen_id && j.item_idx == job.item_idx) {
                st.jobs.push(job);
            }
            self.cv.notify_one();
        }
    }

    fn try_pop_nearest_locked(st: &mut ThumbQueueState, cur_gen: u64) -> Option<LocalThumbJob> {
        let center = st.center_pos;
        let len = st.list_len.max(1);
        // Drop stale generation jobs and far-off-screen jobs (> 36 slots away) on fast scroll
        st.jobs.retain(|j| {
            j.gen_id == cur_gen && (len <= 72 || circular_dist(j.filter_pos, center, len) <= 36)
        });
        if st.jobs.is_empty() {
            return None;
        }
        let mut best_i = 0usize;
        let mut best_d = usize::MAX;
        for (i, j) in st.jobs.iter().enumerate() {
            let d = circular_dist(j.filter_pos, center, len);
            if d < best_d {
                best_d = d;
                best_i = i;
                if d == 0 {
                    break;
                }
            }
        }
        Some(st.jobs.swap_remove(best_i))
    }

    fn pop_nearest(&self, active_gen: &AtomicU64) -> Option<LocalThumbJob> {
        let mut st = self.inner.lock().ok()?;
        loop {
            let cur_gen = active_gen.load(Ordering::Acquire);
            if let Some(job) = Self::try_pop_nearest_locked(&mut st, cur_gen) {
                return Some(job);
            }
            if st.closed {
                return None;
            }
            st = self.cv.wait(st).ok()?;
        }
    }

    fn close(&self) {
        if let Ok(mut st) = self.inner.lock() {
            st.closed = true;
            st.jobs.clear();
            self.cv.notify_all();
        }
    }
}

fn circular_dist(a: usize, b: usize, len: usize) -> usize {
    if len <= 1 {
        return 0;
    }
    let a = a % len;
    let b = b % len;
    let fwd = (a + len - b) % len;
    fwd.min(len - fwd)
}

enum DownloadMsg {
    Progress { downloaded: u64, total: Option<u64> },
    Done(PathBuf),
    Failed(String),
}

enum LoadState {
    Loading,
    Ready,
    Empty,
    Error { message: String, missing_folder: bool },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ColorMood {
    All,
    Warm,
    Emerald,
    Cool,
    Violet,
    Mono,
}

impl ColorMood {
    const ALL_DOTS: &'static [(ColorMood, &'static str, (f32, f32, f32))] = &[
        (ColorMood::All, "All", (0.604, 0.631, 0.678)),
        (ColorMood::Warm, "Warm", (0.878, 0.545, 0.420)),
        (ColorMood::Emerald, "Emerald", (0.424, 0.761, 0.553)),
        (ColorMood::Cool, "Cool", (0.478, 0.635, 0.969)),
        (ColorMood::Violet, "Violet", (0.706, 0.541, 0.937)),
        (ColorMood::Mono, "Neutral", (0.553, 0.580, 0.635)),
    ];

    fn name(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Warm => "Warm",
            Self::Emerald => "Emerald",
            Self::Cool => "Cool",
            Self::Violet => "Violet",
            Self::Mono => "Neutral",
        }
    }
}

fn classify_color_mood(rgb: [f32; 4]) -> ColorMood {
    let (r, g, b) = (rgb[0], rgb[1], rgb[2]);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let sat = if max > 0.001 { delta / max } else { 0.0 };
    if sat < 0.16 || max < 0.14 {
        return ColorMood::Mono;
    }
    let mut hue = if delta < 0.0001 {
        0.0
    } else if (max - r).abs() < 0.0001 {
        60.0 * (((g - b) / delta) % 6.0)
    } else if (max - g).abs() < 0.0001 {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    if hue < 0.0 {
        hue += 360.0;
    }
    if !(55.0..330.0).contains(&hue) {
        ColorMood::Warm
    } else if hue < 175.0 {
        ColorMood::Emerald
    } else if hue < 255.0 {
        ColorMood::Cool
    } else {
        ColorMood::Violet
    }
}

/// Parses an explicit color search query such as `color:#7AA2F7`, `#7AA2F7`, `color:blue`,
/// or Arabic `لون:أزرق` into normalized linear `[r, g, b]` in `0.0..=1.0`.
fn parse_color_search_query(raw: &str) -> Option<[f32; 3]> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let hex_cand = trimmed
        .strip_prefix("color:")
        .or_else(|| trimmed.strip_prefix("Color:"))
        .or_else(|| trimmed.strip_prefix("COLOR:"))
        .or_else(|| trimmed.strip_prefix("لون:"))
        .map(str::trim);

    let parse_hex6 = |s: &str| -> Option<[f32; 3]> {
        let h = s.strip_prefix('#')?;
        if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let r = u8::from_str_radix(&h[0..2], 16).ok()? as f32 / 255.0;
        let g = u8::from_str_radix(&h[2..4], 16).ok()? as f32 / 255.0;
        let b = u8::from_str_radix(&h[4..6], 16).ok()? as f32 / 255.0;
        Some([r, g, b])
    };

    if let Some(rgb) = parse_hex6(trimmed) {
        return Some(rgb);
    }
    let token = hex_cand?;
    if let Some(rgb) = parse_hex6(token) {
        return Some(rgb);
    }
    let low = token.to_lowercase();
    Some(match low.as_str() {
        "red" | "crimson" | "أحمر" | "احمر" => [0.92, 0.26, 0.28],
        "orange" | "amber" | "sunset" | "برتقالي" => [0.95, 0.54, 0.22],
        "yellow" | "gold" | "أصفر" | "اصفر" | "ذهبي" => [0.94, 0.80, 0.28],
        "green" | "emerald" | "forest" | "أخضر" | "اخضر" | "زمردي" => [0.28, 0.78, 0.48],
        "teal" | "cyan" | "aqua" | "سماوي" | "فيروزي" => [0.22, 0.78, 0.86],
        "blue" | "indigo" | "ocean" | "أزرق" | "ازرق" | "نيلي" => [0.36, 0.56, 0.96],
        "purple" | "violet" | "lavender" | "بنفسجي" => [0.66, 0.44, 0.94],
        "pink" | "rose" | "magenta" | "وردي" => [0.94, 0.44, 0.72],
        "white" | "silver" | "أبيض" | "ابيض" => [0.92, 0.93, 0.96],
        "black" | "dark" | "gray" | "grey" | "أسود" | "اسود" | "داكن" | "رمادي" => [0.24, 0.26, 0.30],
        _ => return None,
    })
}

/// Perceptually weighted Euclidean RGB distance (`redmean`) between target color and extracted accent.
fn accent_color_distance(target: [f32; 3], accent: [f32; 4]) -> f32 {
    let r_mean = 0.5 * (target[0] + accent[0]);
    let dr = target[0] - accent[0];
    let dg = target[1] - accent[1];
    let db = target[2] - accent[2];
    let w_r = 2.0 + r_mean;
    let w_g = 4.0;
    let w_b = 3.0 - r_mean;
    ((w_r * dr * dr + w_g * dg * dg + w_b * db * db) / 9.0).sqrt()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StateAction {
    OpenSettings,
    Retry,
    ClearSearch,
    ClearFavorites,
    ClearMood,
    SwitchSource,
}

#[derive(Clone, Copy, Default)]
struct CardPose {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    scale: f32,
    rot: f32,
    skew_x: f32,
    tilt_y: f32,
    corner_rad: f32,
    border_px: f32,
    opacity: f32,
    depth_dim: f32,
    z: i32,
    is_hero: bool,
    hero_weight: f32,
}

impl CardPose {
    fn lerp(a: Self, b: Self, t: f32) -> Self {
        let u = 1.0 - t;
        Self {
            x: a.x * u + b.x * t,
            y: a.y * u + b.y * t,
            w: a.w * u + b.w * t,
            h: a.h * u + b.h * t,
            scale: a.scale * u + b.scale * t,
            rot: a.rot * u + b.rot * t,
            skew_x: a.skew_x * u + b.skew_x * t,
            tilt_y: a.tilt_y * u + b.tilt_y * t,
            corner_rad: a.corner_rad * u + b.corner_rad * t,
            border_px: a.border_px * u + b.border_px * t,
            opacity: a.opacity * u + b.opacity * t,
            depth_dim: a.depth_dim * u + b.depth_dim * t,
            z: if t < 0.5 { a.z } else { b.z },
            is_hero: b.is_hero,
            hero_weight: a.hero_weight * u + b.hero_weight * t,
        }
    }
}

struct DrawnSlot {
    pose: CardPose,
    item_idx: usize,
    rel_step: i32,
    offset: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ExpandPhase {
    Growing,
    Reversing,
    WaitDesktop,
    SoftReturn,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FullPreviewState {
    Inactive,
    Previewing { item_idx: usize, path: PathBuf },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FullPreviewAction {
    EnteredPreview,
    ConfirmApply,
    Restored,
    Ignored,
}

impl FullPreviewState {
    fn is_active(&self) -> bool {
        matches!(self, Self::Previewing { .. })
    }

    fn on_select(&mut self, enabled: bool, item_idx: usize, path: PathBuf) -> FullPreviewAction {
        if !enabled {
            *self = Self::Inactive;
            return FullPreviewAction::ConfirmApply;
        }
        match self {
            Self::Inactive => {
                *self = Self::Previewing { item_idx, path };
                FullPreviewAction::EnteredPreview
            }
            Self::Previewing { .. } => {
                *self = Self::Inactive;
                FullPreviewAction::ConfirmApply
            }
        }
    }

    fn update_target(&mut self, item_idx: usize, path: PathBuf) {
        if self.is_active() {
            *self = Self::Previewing { item_idx, path };
        }
    }

    fn on_escape(&mut self) -> FullPreviewAction {
        if self.is_active() {
            *self = Self::Inactive;
            FullPreviewAction::Restored
        } else {
            FullPreviewAction::Ignored
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PaletteCommandId {
    NextLayout,
    NextTransition,
    SourceLocal,
    SourceWallhaven,
    SourceWallpaperEngine,
    ToggleFavoritesFilter,
    ToggleFavoriteCurrent,
    SurpriseRandom,
    UndoWallpaper,
    OpenSettings,
    ToggleSavedFolders,
    ToggleHints,
    ToggleLanguage,
    FullPreviewCurrent,
    ExportPaletteJson,
    NextProfile,
}

struct PaletteCommand {
    id: PaletteCommandId,
    title_en: &'static str,
    title_ar: &'static str,
    shortcut: &'static str,
    keywords: &'static str,
}

const PALETTE_COMMANDS: &[PaletteCommand] = &[
    PaletteCommand {
        id: PaletteCommandId::NextLayout,
        title_en: "Switch picker layout",
        title_ar: "تبديل تخطيط العجلة",
        shortcut: "S",
        keywords: "layout style coverflow cards orbit accordion film radial تخطيط ستايل",
    },
    PaletteCommand {
        id: PaletteCommandId::NextTransition,
        title_en: "Switch transition effect",
        title_ar: "تبديل تأثير الانتقال",
        shortcut: "T",
        keywords: "transition effect expand ripple circle wave zoom burn انتقال تأثير",
    },
    PaletteCommand {
        id: PaletteCommandId::SourceLocal,
        title_en: "Source: Local wallpapers",
        title_ar: "المصدر: الخلفيات المحلية",
        shortcut: "W",
        keywords: "source local folder disk محلي مجلد",
    },
    PaletteCommand {
        id: PaletteCommandId::SourceWallhaven,
        title_en: "Source: Wallhaven online",
        title_ar: "المصدر: Wallhaven عبر الإنترنت",
        shortcut: "W",
        keywords: "source wallhaven online browse انترنت",
    },
    PaletteCommand {
        id: PaletteCommandId::SourceWallpaperEngine,
        title_en: "Source: Wallpaper Engine",
        title_ar: "المصدر: Wallpaper Engine",
        shortcut: "W",
        keywords: "source wallpaper engine live steam متحركة",
    },
    PaletteCommand {
        id: PaletteCommandId::FullPreviewCurrent,
        title_en: "Full-screen preview selected wallpaper",
        title_ar: "معاينة الخلفية المحددة بملء الشاشة",
        shortcut: "Space",
        keywords: "preview full screen peek inspect معاينة كاملة",
    },
    PaletteCommand {
        id: PaletteCommandId::SurpriseRandom,
        title_en: "Surprise me (random wallpaper)",
        title_ar: "فاجئني (خلفية عشوائية)",
        shortcut: "R",
        keywords: "random surprise spin shuffle عشوائي فاجئني",
    },
    PaletteCommand {
        id: PaletteCommandId::UndoWallpaper,
        title_en: "Undo to previous wallpaper",
        title_ar: "تراجع إلى الخلفية السابقة",
        shortcut: "Z",
        keywords: "undo previous restore back تراجع سابقة",
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleFavoriteCurrent,
        title_en: "Favorite / unfavorite selected",
        title_ar: "إضافة أو إزالة من المفضلة",
        shortcut: "V",
        keywords: "favorite star bookmark heart مفضلة نجمة",
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleFavoritesFilter,
        title_en: "Filter: Favorites only",
        title_ar: "تصفية: المفضلة فقط",
        shortcut: "Q",
        keywords: "filter favorites starred تصفية مفضلة",
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleSavedFolders,
        title_en: "Switch saved folder",
        title_ar: "تبديل المجلد المحفوظ",
        shortcut: "Tab",
        keywords: "folder directory saved switch مجلدات",
    },
    PaletteCommand {
        id: PaletteCommandId::ExportPaletteJson,
        title_en: "Export active wallpaper palette JSON",
        title_ar: "تصدير لوحة ألوان الخلفية كـ JSON",
        shortcut: "",
        keywords: "palette export json colors terminal scheme لوحة ألوان تصدير",
    },
    PaletteCommand {
        id: PaletteCommandId::NextProfile,
        title_en: "Switch wallpaper profile",
        title_ar: "تبديل ملف التعريف",
        shortcut: "",
        keywords: "profile workspace preset folder transition accent بروفايل ملف تعريف",
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleHints,
        title_en: "Toggle bottom shortcut hints",
        title_ar: "إظهار / إخفاء شريط الاختصارات",
        shortcut: "?",
        keywords: "hints keycaps help footer اختصارات",
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleLanguage,
        title_en: "Switch language (English / العربية)",
        title_ar: "تبديل اللغة (العربية / English)",
        shortcut: "",
        keywords: "language arabic english rtl لغة عربي انجليزي",
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettings,
        title_en: "Open Tayf Settings",
        title_ar: "فتح إعدادات طيف",
        shortcut: "C",
        keywords: "settings preferences config options إعدادات",
    },
];

fn filter_palette_commands(query: &str, _lang: AppLanguage) -> Vec<&'static PaletteCommand> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return PALETTE_COMMANDS.iter().collect();
    }
    let tokens: Vec<&str> = q.split_whitespace().collect();
    PALETTE_COMMANDS
        .iter()
        .filter(|cmd| {
            let hay = format!(
                "{} {} {} {}",
                cmd.title_en.to_lowercase(),
                cmd.title_ar.to_lowercase(),
                cmd.shortcut.to_lowercase(),
                cmd.keywords.to_lowercase()
            );
            tokens.iter().all(|tok| hay.contains(tok))
        })
        .collect()
}

struct ExpandState {
    phase: ExpandPhase,
    item_idx: Option<usize>,
    path: PathBuf,
    target_monitor_override: Option<i32>,
    transition: TransitionKind,
    duration_secs: f32,
    card_origin: CardOriginSpec,
    start_pose: CardPose,
    started_at: Instant,
    progress_t: f32,
    reverse_spring: Spring1D,
    wait_started: Option<Instant>,
    soft_return_start: Option<Instant>,
    full_srv: Option<(ID3D11ShaderResourceView, u32, u32)>,
    full_img_arc: Option<Arc<RgbaImage>>,
    handoff_spawned: bool,
    reveal_new: Arc<AtomicBool>,
    desktop_ready: Option<Arc<AtomicBool>>,
    side_snapshots: Vec<(usize, CardPose, f32)>,
    we_live_reveal_ms: Option<u32>,
}

struct ThrowAnim {
    item_idx: usize,
    start_pose: CardPose,
    dir_x: f32,
    dir_y: f32,
    spring: Spring1D,
}

const POOL_SIZE: usize = 11;
const WH_SORTS: [&str; 4] = ["toplist", "hot", "views", "random"];

struct WaitableHandle(Option<HANDLE>);

impl Drop for WaitableHandle {
    fn drop(&mut self) {
        if let Some(h) = self.0.take() {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
    }
}

/// Event-driven Win32 auto-reset wake handle so idle picker sleeps at 0 wakeups/sec
/// until input arrives, a background worker delivers results, or the next clock minute ticks.
struct WakeEvent(HANDLE);
unsafe impl Send for WakeEvent {}
unsafe impl Sync for WakeEvent {}

impl WakeEvent {
    fn new() -> Option<Arc<Self>> {
        unsafe {
            CreateEventW(None, false, false, PCWSTR::null())
                .ok()
                .map(|h| Arc::new(Self(h)))
        }
    }

    #[inline]
    fn signal(&self) {
        unsafe {
            let _ = SetEvent(self.0);
        }
    }

    #[inline]
    fn handle(&self) -> HANDLE {
        self.0
    }
}

impl Drop for WakeEvent {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn ms_until_next_clock_minute() -> u32 {
    let st = unsafe { GetLocalTime() };
    let rem_secs = 60u32.saturating_sub(u32::from(st.wSecond));
    let rem_ms = rem_secs
        .saturating_mul(1000)
        .saturating_sub(u32::from(st.wMilliseconds).min(999));
    rem_ms.clamp(50, 60_000)
}

enum PendingClose {
    Dismiss,
    ApplyLocal(PathBuf, Option<i32>),
    Random,
    OpenSettings,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DropAction {
    Folder(PathBuf),
    Image(PathBuf),
}

fn is_supported_image_ext(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png" | "bmp" | "webp" | "jfif"))
}

fn existing_history_paths(history: &[String]) -> Vec<PathBuf> {
    history
        .iter()
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .collect()
}

fn classify_dropped_paths(paths: &[PathBuf]) -> Option<DropAction> {
    for p in paths {
        if p.is_dir() {
            return Some(DropAction::Folder(p.clone()));
        }
    }
    for p in paths {
        if p.is_file() && is_supported_image_ext(p) {
            return Some(DropAction::Image(p.clone()));
        }
    }
    None
}

const FIRST_RUN_GUIDE_STEPS: u8 = 3;

fn first_run_guide_step(step: u8, lang: AppLanguage) -> Option<(&'static str, &'static str, &'static str)> {
    match step {
        1 => Some((
            tr(lang, "Welcome to Tayf", "أهلاً بك في طيف"),
            tr(
                lang,
                "Scroll or type anywhere to search by name, #tag, or color. Press S to switch layouts.",
                "مرّر بالعجلة أو اكتب للبحث بالاسم أو الوسم # أو اللون. اضغط S لتبديل التخطيطات.",
            ),
            tr(lang, "Next", "التالي"),
        )),
        2 => Some((
            tr(lang, "Apply & Preview", "التطبيق والمعاينة"),
            tr(
                lang,
                "Enter applies smoothly. Hold Space to Peek, 1/2 to target a monitor, or Z to Undo.",
                "Enter يطبّق بسلاسة. استمر على Space للمعاينة، 1/2 لتحديد الشاشة، أو Z للتراجع.",
            ),
            tr(lang, "Next", "التالي"),
        )),
        3 => Some((
            tr(lang, "Sources & Settings", "المصادر والإعدادات"),
            tr(
                lang,
                "Press W for Local, Wallhaven, or Wallpaper Engine, H for History, and C for Settings.",
                "اضغط W للمحلي أو Wallhaven أو Wallpaper Engine، و H للسجل، و C للإعدادات واللغة.",
            ),
            tr(lang, "Done", "تم"),
        )),
        _ => None,
    }
}

enum PickerEvent {
    Wheel(i32),
    KeyDown(u32, bool, bool, bool), // (vk, shift, ctrl, is_repeat)
    KeyUp(u32),
    Char(char),
    MouseMove(f32, f32),
    MouseDown(f32, f32),
    MouseUp(f32, f32),
    DoubleClick(f32, f32),
    DropFiles(Vec<PathBuf>),
    LostFocus,
    CloseRequested,
}

struct SharedEvents {
    queue: Mutex<Vec<PickerEvent>>,
    opened_at: Instant,
    hover_clickable: AtomicBool,
}

type PredecodedOldMonitors = Vec<(RECT, Arc<RgbaImage>)>;

enum PickerExitAction {
    None,
    ApplyLocal {
        path: PathBuf,
        target_monitor_override: Option<i32>,
        d3d: (ID3D11Device, ID3D11DeviceContext, IDXGIFactory2),
        predecoded_new: Option<PredecodedTransition>,
        predecoded_old: Option<PredecodedOldMonitors>,
    },
    Random,
    OpenSettings,
}

static PICKER_ACTIVE: AtomicBool = AtomicBool::new(false);

#[derive(Clone)]
struct WarmPickerPipeline {
    dev_ptr: usize,
    dcomp: IDCompositionDevice,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    trans_vs: ID3D11VertexShader,
    trans_ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    blend: ID3D11BlendState,
    cb: ID3D11Buffer,
    trans_cb: ID3D11Buffer,
    dummy_srv: ID3D11ShaderResourceView,
    placeholder_srv: ID3D11ShaderResourceView,
}

#[derive(Clone)]
struct CachedKeycapLayout {
    kl: IDWriteTextLayout,
    kw: f32,
    ll: IDWriteTextLayout,
    lw: f32,
}

#[derive(Clone)]
struct CachedHintSet {
    items: Vec<CachedKeycapLayout>,
    total_w: f32,
}

#[derive(Clone)]
struct WarmPickerTextFormats {
    key: (u32, u32, u32, bool),
    fmt_day: IDWriteTextFormat,
    fmt_date: IDWriteTextFormat,
    fmt_time: IDWriteTextFormat,
    fmt_title: IDWriteTextFormat,
    fmt_body: IDWriteTextFormat,
    fmt_search: IDWriteTextFormat,
    fmt_seg: IDWriteTextFormat,
    fmt_hint_key: IDWriteTextFormat,
    fmt_hint_lbl: IDWriteTextFormat,
    hints_local: CachedHintSet,
    hints_wh: CachedHintSet,
    hints_we: CachedHintSet,
}

thread_local! {
    /// Cached per-helper-thread D2D, DirectWrite, pipeline state, and text formats so warm Picker
    /// opens hit <10 ms with zero factory churn across 50+ cycles (dropped cleanly on helper exit).
    static CACHED_D2D_DWRITE: RefCell<Option<(ID2D1Factory, IDWriteFactory)>> = const { RefCell::new(None) };
    static CACHED_PIPELINE: RefCell<Option<WarmPickerPipeline>> = const { RefCell::new(None) };
    static CACHED_TEXT_FORMATS: RefCell<Option<WarmPickerTextFormats>> = const { RefCell::new(None) };
}

fn get_or_create_d2d_dwrite() -> Option<(ID2D1Factory, IDWriteFactory)> {
    CACHED_D2D_DWRITE.with(|cell| {
        let mut opt = cell.borrow_mut();
        if let Some(pair) = opt.as_ref() {
            return Some(pair.clone());
        }
        unsafe {
            let d2d: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            *opt = Some((d2d.clone(), dw.clone()));
            Some((d2d, dw))
        }
    })
}

fn get_or_create_picker_pipeline(
    dev: &ID3D11Device,
    shaders: &crate::shaders::ShaderBytecodes,
) -> Option<WarmPickerPipeline> {
    let dev_ptr = dev.as_raw() as usize;
    CACHED_PIPELINE.with(|cell| {
        let mut opt = cell.borrow_mut();
        if let Some(p) = opt.as_ref() {
            if p.dev_ptr == dev_ptr {
                return Some(p.clone());
            }
        }
        unsafe {
            let dxgi_dev: IDXGIDevice = dev.cast().ok()?;
            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi_dev).ok()?;
            let mut vs: Option<ID3D11VertexShader> = None;
            let mut ps: Option<ID3D11PixelShader> = None;
            let mut trans_vs: Option<ID3D11VertexShader> = None;
            let mut trans_ps: Option<ID3D11PixelShader> = None;
            dev.CreateVertexShader(&shaders.picker_vs, None, Some(&mut vs)).ok()?;
            dev.CreatePixelShader(&shaders.picker_ps, None, Some(&mut ps)).ok()?;
            dev.CreateVertexShader(&shaders.trans_vs, None, Some(&mut trans_vs)).ok()?;
            dev.CreatePixelShader(&shaders.trans_ps, None, Some(&mut trans_ps)).ok()?;
            let (vs, ps, trans_vs, trans_ps) = (vs?, ps?, trans_vs?, trans_ps?);

            let samp_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                ..Default::default()
            };
            let mut sampler: Option<ID3D11SamplerState> = None;
            dev.CreateSamplerState(&samp_desc, Some(&mut sampler)).ok()?;
            let sampler = sampler?;

            let blend_desc = D3D11_BLEND_DESC {
                RenderTarget: [D3D11_RENDER_TARGET_BLEND_DESC {
                    BlendEnable: true.into(),
                    SrcBlend: D3D11_BLEND_ONE,
                    DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                    BlendOp: D3D11_BLEND_OP_ADD,
                    SrcBlendAlpha: D3D11_BLEND_ONE,
                    DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                    BlendOpAlpha: D3D11_BLEND_OP_ADD,
                    RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
                }; 8],
                ..Default::default()
            };
            let mut blend: Option<ID3D11BlendState> = None;
            dev.CreateBlendState(&blend_desc, Some(&mut blend)).ok()?;
            let blend = blend?;

            let cb_desc = D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of::<CardCB>() as u32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            let mut cb: Option<ID3D11Buffer> = None;
            dev.CreateBuffer(&cb_desc, None, Some(&mut cb)).ok()?;
            let cb = cb?;
            let trans_cb_desc = D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of::<TransitionCB>() as u32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            let mut trans_cb: Option<ID3D11Buffer> = None;
            dev.CreateBuffer(&trans_cb_desc, None, Some(&mut trans_cb)).ok()?;
            let trans_cb = trans_cb?;

            let dummy_img = RgbaImage {
                width: 1,
                height: 1,
                orig_width: 1,
                orig_height: 1,
                pixels: vec![255, 255, 255, 255],
            };
            let dummy_srv = create_texture_srv(dev, &dummy_img)?;
            // Frosted obsidian-glass diagonal sheen placeholder (64x64) so loading cards look refined.
            let pw = 64u32;
            let ph = 64u32;
            let mut p_pixels = vec![0u8; (pw * ph * 4) as usize];
            for y in 0..ph {
                for x in 0..pw {
                    let u = x as f32 / (pw - 1) as f32;
                    let v = y as f32 / (ph - 1) as f32;
                    let diag = 1.0 - ((u * 0.85 + v * 0.65) - 0.72).abs().clamp(0.0, 1.0);
                    let sheen = (diag * diag) * 11.0 + (1.0 - v) * 4.5;
                    let r = (18.0 + sheen).clamp(0.0, 255.0) as u8;
                    let g = (20.0 + sheen * 1.05).clamp(0.0, 255.0) as u8;
                    let b = (26.0 + sheen * 1.25).clamp(0.0, 255.0) as u8;
                    let i = ((y * pw + x) * 4) as usize;
                    p_pixels[i] = r;
                    p_pixels[i + 1] = g;
                    p_pixels[i + 2] = b;
                    p_pixels[i + 3] = 255;
                }
            }
            let placeholder_img = RgbaImage {
                width: pw,
                height: ph,
                orig_width: pw,
                orig_height: ph,
                pixels: p_pixels,
            };
            let placeholder_srv = create_texture_srv(dev, &placeholder_img)?;

            let pipe = WarmPickerPipeline {
                dev_ptr,
                dcomp,
                vs,
                ps,
                trans_vs,
                trans_ps,
                sampler,
                blend,
                cb,
                trans_cb,
                dummy_srv,
                placeholder_srv,
            };
            *opt = Some(pipe.clone());
            Some(pipe)
        }
    })
}

fn get_or_create_text_formats(
    dwrite: &IDWriteFactory,
    w: u32,
    h: u32,
    dpi: f32,
    lang: AppLanguage,
    layout: &PickerLayout,
) -> Option<WarmPickerTextFormats> {
    let key = (w, h, dpi.to_bits(), lang.is_arabic());
    CACHED_TEXT_FORMATS.with(|cell| {
        let mut opt = cell.borrow_mut();
        if let Some(f) = opt.as_ref() {
            if f.key == key {
                return Some(f.clone());
            }
        }
        unsafe {
            let font_segoe = to_wide_null("Segoe UI");
            let font_light = to_wide_null("Segoe UI Light");
            let locale = to_wide_null(if lang.is_arabic() { "ar-SA" } else { "" });
            let ui_s = layout.scale;

            let mk = |font: &[u16], weight, size, align, rtl_capable: bool| -> Option<IDWriteTextFormat> {
                let fmt = dwrite
                    .CreateTextFormat(
                        PCWSTR(font.as_ptr()),
                        None,
                        weight,
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        size,
                        PCWSTR(locale.as_ptr()),
                    )
                    .ok()?;
                let _ = fmt.SetTextAlignment(align);
                let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                if rtl_capable && lang.is_arabic() {
                    let _ = fmt.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT);
                }
                Some(fmt)
            };

            let fmt_day = if lang.is_arabic() {
                mk(&font_segoe, DWRITE_FONT_WEIGHT_SEMI_BOLD, layout.day_px, DWRITE_TEXT_ALIGNMENT_CENTER, true)?
            } else {
                mk(&font_light, DWRITE_FONT_WEIGHT_LIGHT, layout.day_px, DWRITE_TEXT_ALIGNMENT_CENTER, false)?
            };
            let fmt_date = mk(&font_segoe, DWRITE_FONT_WEIGHT_SEMI_BOLD, layout.date_px, DWRITE_TEXT_ALIGNMENT_CENTER, true)?;
            let fmt_time = mk(&font_segoe, DWRITE_FONT_WEIGHT_MEDIUM, layout.time_px, DWRITE_TEXT_ALIGNMENT_CENTER, true)?;
            let fmt_title = mk(&font_segoe, DWRITE_FONT_WEIGHT_SEMI_BOLD, 14.5 * ui_s, DWRITE_TEXT_ALIGNMENT_CENTER, true)?;
            let fmt_body = mk(&font_segoe, DWRITE_FONT_WEIGHT_NORMAL, layout.meta_px, DWRITE_TEXT_ALIGNMENT_CENTER, true)?;
            let fmt_search = mk(&font_segoe, DWRITE_FONT_WEIGHT_NORMAL, layout.search_px, DWRITE_TEXT_ALIGNMENT_LEADING, true)?;
            let fmt_seg = mk(&font_segoe, DWRITE_FONT_WEIGHT_SEMI_BOLD, layout.seg_px, DWRITE_TEXT_ALIGNMENT_CENTER, true)?;
            let fmt_hint_key = mk(&font_segoe, DWRITE_FONT_WEIGHT_SEMI_BOLD, layout.hint_key_px, DWRITE_TEXT_ALIGNMENT_CENTER, false)?;
            let fmt_hint_lbl = mk(&font_segoe, DWRITE_FONT_WEIGHT_MEDIUM, layout.hint_lbl_px, DWRITE_TEXT_ALIGNMENT_CENTER, true)?;

            // Pre-build source-aware bottom keycap sets ONCE (0 per-frame DirectWrite allocation at 180 Hz!)
            let cap_h = layout.bottom_hints_rect.bottom - layout.bottom_hints_rect.top;
            let cap_pad_x = 9.0 * ui_s;
            let key_label_gap = 7.0 * ui_s;
            let item_gap = 20.0 * ui_s;
            let build_hints = |pairs: &[(&str, &str)]| -> CachedHintSet {
                let mut items = Vec::with_capacity(pairs.len());
                let mut total_w = 0.0f32;
                for &(k, lbl) in pairs {
                    if let (Some((kl, km)), Some((ll, lm))) = (
                        create_text_layout(dwrite, &fmt_hint_key, k, 120.0 * ui_s, cap_h, false),
                        create_text_layout(dwrite, &fmt_hint_lbl, lbl, 140.0 * ui_s, cap_h, false),
                    ) {
                        let kw = km.width + cap_pad_x * 2.0;
                        let lw = lm.width;
                        let _ = kl.SetMaxWidth(kw);
                        let _ = kl.SetMaxHeight(cap_h);
                        let _ = ll.SetMaxWidth(lw + 2.0);
                        let _ = ll.SetMaxHeight(cap_h);
                        total_w += kw + key_label_gap + lw;
                        items.push(CachedKeycapLayout { kl, kw, ll, lw });
                    }
                }
                if items.len() > 1 {
                    total_w += item_gap * (items.len() - 1) as f32;
                }
                CachedHintSet { items, total_w }
            };

            let hints_local = build_hints(&[
                ("← →", tr(lang, "Browse", "تصفح")),
                ("Enter", tr(lang, "Apply", "تطبيق")),
                ("Tab", tr(lang, "Folders", "مجلدات")),
                ("V", tr(lang, "Favorite", "مفضلة")),
                ("C", tr(lang, "Settings", "إعدادات")),
                ("Esc", tr(lang, "Close", "إغلاق")),
            ]);
            let hints_wh = build_hints(&[
                ("← →", tr(lang, "Browse", "تصفح")),
                ("Enter", tr(lang, "Apply", "تطبيق")),
                ("[ ]", tr(lang, "Page", "صفحة")),
                ("O", tr(lang, "Sort", "فرز")),
                ("C", tr(lang, "Settings", "إعدادات")),
                ("Esc", tr(lang, "Close", "إغلاق")),
            ]);
            let hints_we = build_hints(&[
                ("← →", tr(lang, "Browse", "تصفح")),
                ("Enter", tr(lang, "Apply", "تطبيق")),
                ("U", tr(lang, "Preview", "معاينة")),
                ("V", tr(lang, "Favorite", "مفضلة")),
                ("C", tr(lang, "Settings", "إعدادات")),
                ("Esc", tr(lang, "Close", "إغلاق")),
            ]);

            let out = WarmPickerTextFormats {
                key,
                fmt_day,
                fmt_date,
                fmt_time,
                fmt_title,
                fmt_body,
                fmt_search,
                fmt_seg,
                fmt_hint_key,
                fmt_hint_lbl,
                hints_local,
                hints_wh,
                hints_we,
            };
            *opt = Some(out.clone());
            Some(out)
        }
    })
}

pub fn release_cached_picker_factories() {
    CACHED_TEXT_FORMATS.with(|cell| {
        cell.borrow_mut().take();
    });
    CACHED_PIPELINE.with(|cell| {
        cell.borrow_mut().take();
    });
    CACHED_D2D_DWRITE.with(|cell| {
        cell.borrow_mut().take();
    });
    if let Ok(mut tc) = warm_thumb_cache().lock() {
        tc.clear();
    }
    if let Ok(mut dc) = warm_dir_cache().lock() {
        *dc = None;
    }
}

fn rect_contains(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn format_clock_header(lang: AppLanguage) -> (String, String, String) {
    let st = unsafe { GetLocalTime() };
    let day = if lang.is_arabic() {
        match st.wDayOfWeek {
            0 => "الأحد",
            1 => "الإثنين",
            2 => "الثلاثاء",
            3 => "الأربعاء",
            4 => "الخميس",
            5 => "الجمعة",
            _ => "السبت",
        }
    } else {
        match st.wDayOfWeek {
            0 => "S U N D A Y",
            1 => "M O N D A Y",
            2 => "T U E S D A Y",
            3 => "W E D N E S D A Y",
            4 => "T H U R S D A Y",
            5 => "F R I D A Y",
            _ => "S A T U R D A Y",
        }
    };
    let month = if lang.is_arabic() {
        match st.wMonth {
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
        }
    } else {
        match st.wMonth {
            1 => "JAN",
            2 => "FEB",
            3 => "MAR",
            4 => "APR",
            5 => "MAY",
            6 => "JUN",
            7 => "JUL",
            8 => "AUG",
            9 => "SEP",
            10 => "OCT",
            11 => "NOV",
            _ => "DEC",
        }
    };
    let date = format!("{:02} {} {}", st.wDay, month, st.wYear);
    let (h12, ampm) = match st.wHour {
        0 => (12, tr(lang, "AM", "ص")),
        1..=11 => (st.wHour, tr(lang, "AM", "ص")),
        12 => (12, tr(lang, "PM", "م")),
        _ => (st.wHour - 12, tr(lang, "PM", "م")),
    };
    let time = format!("·  {:02}:{:02} {}  ·", h12, st.wMinute, ampm);
    (day.to_string(), date, time)
}

unsafe fn create_text_layout(
    dwrite: &IDWriteFactory,
    fmt: &IDWriteTextFormat,
    text: &str,
    max_w: f32,
    max_h: f32,
    wrap: bool,
) -> Option<(IDWriteTextLayout, DWRITE_TEXT_METRICS)> {
    let wide: Vec<u16> = text.encode_utf16().collect();
    let layout = dwrite
        .CreateTextLayout(&wide, fmt, max_w.max(1.0), max_h.max(1.0))
        .ok()?;
    let _ = layout.SetWordWrapping(if wrap {
        DWRITE_WORD_WRAPPING_WRAP
    } else {
        DWRITE_WORD_WRAPPING_NO_WRAP
    });
    let mut metrics = DWRITE_TEXT_METRICS::default();
    layout.GetMetrics(&mut metrics).ok()?;
    Some((layout, metrics))
}

unsafe extern "system" fn picker_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_SETCURSOR {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const SharedEvents;
        let hand = !ptr.is_null() && (*ptr).hover_clickable.load(Ordering::Relaxed);
        let cur_id = if hand { IDC_HAND } else { IDC_ARROW };
        if let Ok(c) = LoadCursorW(None, cur_id) {
            SetCursor(c);
            return LRESULT(1);
        }
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const SharedEvents;
    if !ptr.is_null() {
        let evs = &*ptr;
        match msg {
            WM_CLOSE | WM_DISPLAYCHANGE | WM_DPICHANGED => {
                if let Ok(mut q) = evs.queue.lock() {
                    q.push(PickerEvent::CloseRequested);
                }
                return LRESULT(0);
            }
            WM_NCDESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) as i16) as i32;
                if let Ok(mut q) = evs.queue.lock() {
                    q.push(PickerEvent::Wheel(delta));
                }
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                let shift = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                let ctrl = (GetKeyState(0x11) as u16 & 0x8000) != 0; // VK_CONTROL
                let is_repeat = (lparam.0 & (1 << 30)) != 0;
                if let Ok(mut q) = evs.queue.lock() {
                    q.push(PickerEvent::KeyDown(wparam.0 as u32, shift, ctrl, is_repeat));
                }
                return LRESULT(0);
            }
            WM_KEYUP => {
                if let Ok(mut q) = evs.queue.lock() {
                    q.push(PickerEvent::KeyUp(wparam.0 as u32));
                }
                return LRESULT(0);
            }
            WM_CHAR => {
                if let Some(ch) = char::from_u32(wparam.0 as u32) {
                    if let Ok(mut q) = evs.queue.lock() {
                        q.push(PickerEvent::Char(ch));
                    }
                }
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                if let Ok(mut q) = evs.queue.lock() {
                    // Coalesce consecutive MouseMove events (prevents 1000 Hz gaming mouse queue storms)
                    if let Some(PickerEvent::MouseMove(lx, ly)) = q.last_mut() {
                        *lx = x;
                        *ly = y;
                    } else {
                        q.push(PickerEvent::MouseMove(x, y));
                    }
                }
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                if let Ok(mut q) = evs.queue.lock() {
                    q.push(PickerEvent::MouseDown(x, y));
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                if let Ok(mut q) = evs.queue.lock() {
                    q.push(PickerEvent::MouseUp(x, y));
                }
                return LRESULT(0);
            }
            WM_LBUTTONDBLCLK => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                if let Ok(mut q) = evs.queue.lock() {
                    q.push(PickerEvent::DoubleClick(x, y));
                }
                return LRESULT(0);
            }
            WM_DROPFILES => {
                let hdrop = HDROP(wparam.0 as *mut _);
                let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
                let mut paths = Vec::with_capacity((count as usize).min(32));
                for i in 0..count.min(32) {
                    let needed = DragQueryFileW(hdrop, i, None);
                    if needed > 0 && needed < 4096 {
                        let mut buf = vec![0u16; needed as usize + 1];
                        let written = DragQueryFileW(hdrop, i, Some(&mut buf));
                        if written > 0 {
                            paths.push(PathBuf::from(String::from_utf16_lossy(
                                &buf[..written as usize],
                            )));
                        }
                    }
                }
                DragFinish(hdrop);
                if !paths.is_empty() {
                    if let Ok(mut q) = evs.queue.lock() {
                        q.push(PickerEvent::DropFiles(paths));
                    }
                }
                return LRESULT(0);
            }
            WM_KILLFOCUS => {
                if evs.opened_at.elapsed().as_millis() > 350 {
                    if let Ok(mut q) = evs.queue.lock() {
                        q.push(PickerEvent::LostFocus);
                    }
                }
                return LRESULT(0);
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub struct MeasureSession {
    pub run_start: Instant,
    pub first_frame_ms: f64,
    pub active_frame_deltas_ms: Vec<f64>,
    pub cpu_render_ms: Vec<f64>,
    pub idle_wakeups: u32,
    pub idle_duration_ms: f64,
    pub idle_started_at: Option<Instant>,
    pub working_set_mb: f64,
    pub private_commit_mb: f64,
    pub was_warm_device: bool,
    pub quick_close_ms: Option<u64>,
}

impl MeasureSession {
    fn new() -> Self {
        Self {
            run_start: Instant::now(),
            first_frame_ms: 0.0,
            active_frame_deltas_ms: Vec::with_capacity(512),
            cpu_render_ms: Vec::with_capacity(512),
            idle_wakeups: 0,
            idle_duration_ms: 0.0,
            idle_started_at: None,
            working_set_mb: 0.0,
            private_commit_mb: 0.0,
            was_warm_device: false,
            quick_close_ms: None,
        }
    }

    fn summary_lines(&self, label: &str) -> Vec<String> {
        let mut sorted = self.active_frame_deltas_ms.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let mut cpu_sorted = self.cpu_render_ms.clone();
        cpu_sorted.sort_by(|a, b| a.total_cmp(b));
        let avg = if sorted.is_empty() {
            0.0
        } else {
            sorted.iter().sum::<f64>() / sorted.len() as f64
        };
        let pct = |v: &[f64], p: f64| -> f64 {
            if v.is_empty() {
                return 0.0;
            }
            let idx = ((v.len() as f64 - 1.0) * p).round() as usize;
            v[idx.min(v.len() - 1)]
        };
        let cpu_avg = if cpu_sorted.is_empty() {
            0.0
        } else {
            cpu_sorted.iter().sum::<f64>() / cpu_sorted.len() as f64
        };
        vec![
            format!("{label}_WARM_DEVICE={}", self.was_warm_device),
            format!("{label}_OPEN_TO_FIRST_FRAME_MS={:.2}", self.first_frame_ms),
            format!("{label}_ACTIVE_FRAMES={}", sorted.len()),
            format!("{label}_FRAME_AVG_MS={avg:.2}"),
            format!("{label}_FRAME_P95_MS={:.2}", pct(&sorted, 0.95)),
            format!("{label}_FRAME_P99_MS={:.2}", pct(&sorted, 0.99)),
            format!("{label}_FRAME_WORST_MS={:.2}", sorted.last().copied().unwrap_or(0.0)),
            format!("{label}_CPU_RENDER_AVG_MS={cpu_avg:.2}"),
            format!("{label}_CPU_RENDER_P99_MS={:.2}", pct(&cpu_sorted, 0.99)),
            format!("{label}_IDLE_WAKEUPS={}", self.idle_wakeups),
            format!("{label}_IDLE_WINDOW_MS={:.0}", self.idle_duration_ms),
            format!("{label}_WS_MB={:.2}", self.working_set_mb),
            format!("{label}_PRIVATE_COMMIT_MB={:.2}", self.private_commit_mb),
        ]
    }
}

/// Non-destructive reproducible picker benchmark (`--measure-picker <out>`):
/// measures Cold open + Warm open, active 180 Hz scroll frame times, open-idle wakeups, and RAM
/// without modifying user config or changing desktop wallpaper.
pub fn run_measure_picker(out_path: Option<&str>) {
    init_dpi_and_com();
    let monitors = enum_monitors();
    if monitors.is_empty() {
        return;
    }
    let mon = monitor_at_cursor(&monitors);
    let mut lines = Vec::new();
    let _ = get_shader_bytecodes();

    for (run_idx, label) in [(0, "COLD"), (1, "WARM")] {
        let mut cfg = AppConfig::load();
        // Keep measurement deterministic & side-effect free (no intro overlay, no wallpaper apply).
        cfg.intro_seen = true;
        let mut base = cfg.clone();
        if run_idx == 0 {
            crate::transition::release_warm_d3d11_now();
            release_cached_picker_factories();
        }
        let mut sess = MeasureSession::new();
        let _ = run_picker_loop(&mut cfg, &mut base, mon, &monitors, Some(&mut sess));
        lines.extend(sess.summary_lines(label));
    }

    release_cached_picker_factories();
    crate::transition::release_warm_d3d11_now();

    let report = lines.join("\n");
    if let Some(p) = out_path {
        let _ = std::fs::write(p, &report);
    } else {
        let p = AppConfig::cache_dir().join("measure_picker.txt");
        let _ = std::fs::write(p, &report);
    }
}

/// Non-destructive rapid open/close spam + multi-monitor mixed-DPI stress test.
pub fn run_stress_picker_cycles(cycles: usize) -> Vec<String> {
    init_dpi_and_com();
    let monitors = enum_monitors();
    let mut lines = Vec::new();
    let _ = get_shader_bytecodes();

    // 1. Mixed-DPI multi-monitor layout matrix across all 6 picker styles
    let dpi_cases = [
        (1920.0, 1080.0, 1.0_f32),
        (2560.0, 1440.0, 1.25_f32),
        (3840.0, 2160.0, 1.5_f32),
        (3840.0, 2160.0, 2.0_f32),
        (1680.0, 1050.0, 1.0_f32),
        (1366.0, 768.0, 1.25_f32),
    ];
    let mut layout_ok = true;
    for (w, h, dpi) in dpi_cases {
        let lay = compute_picker_layout(w, h, dpi);
        if lay.search_rect.bottom > lay.stage_top + 1.0
            || lay.stage_bottom > lay.bottom_meta_rect.top + 1.0
            || lay.stage_avail_h < 120.0
        {
            layout_ok = false;
        }
        for &style in PickerStyle::ALL {
            let p = compute_style_pose(
                style,
                CardEdges::Clean,
                0.0,
                w * 0.5,
                (lay.stage_top + lay.stage_bottom) * 0.5,
                w,
                lay.stage_avail_h,
                dpi,
                16.0 * dpi,
            );
            if p.w <= 10.0 || p.h <= 10.0 || !p.x.is_finite() || !p.y.is_finite() {
                layout_ok = false;
            }
        }
    }
    lines.push(format!(
        "STRESS_MIXED_DPI_MATRIX={} (cases={}, styles={}, live_monitors={})",
        if layout_ok { "OK" } else { "FAIL" },
        dpi_cases.len(),
        PickerStyle::ALL.len(),
        monitors.len()
    ));

    // 2. Rapid open/close spam cycles on live monitor(s), alternating monitors when >= 2 connected
    if !monitors.is_empty() {
        for i in 0..cycles {
            let mon = monitors[i % monitors.len()];
            let mut cfg = AppConfig::load();
            cfg.intro_seen = true;
            let mut base = cfg.clone();
            let mut sess = MeasureSession::new();
            sess.quick_close_ms = Some(140);
            let _ = run_picker_loop(&mut cfg, &mut base, mon, &monitors, Some(&mut sess));
            lines.push(format!(
                "STRESS_OPEN_CLOSE_CYCLE_{}=OK (mon={}x{}, warm={}, open_ms={:.2}, ws_mb={:.2}, priv_mb={:.2})",
                i + 1,
                mon.width(),
                mon.height(),
                sess.was_warm_device,
                sess.first_frame_ms,
                sess.working_set_mb,
                sess.private_commit_mb
            ));
        }
        release_cached_picker_factories();
        crate::transition::release_warm_d3d11_now();
    }
    lines
}

pub fn run_picker() {
    if PICKER_ACTIVE.swap(true, Ordering::AcqRel) {
        return;
    }
    init_dpi_and_com();

    let mut cfg = AppConfig::load();
    let mut baseline_cfg = cfg.clone();
    let monitors = enum_monitors();
    if monitors.is_empty() {
        PICKER_ACTIVE.store(false, Ordering::Release);
        return;
    }
    let mon = monitor_at_cursor(&monitors);
    let action = run_picker_loop(&mut cfg, &mut baseline_cfg, mon, &monitors, None);
    PICKER_ACTIVE.store(false, Ordering::Release);

    match action {
        PickerExitAction::None => {}
        PickerExitAction::ApplyLocal { path, target_monitor_override, d3d, predecoded_new, predecoded_old } => {
            // Park warm D3D device and dispatch transition asynchronously so `--gpu-helper`
            // stays 100% responsive to rapid `Alt+W` / `Alt+Shift+W` presses!
            park_warm_d3d11(d3d.0, d3d.1, d3d.2);
            if let Some(ov) = target_monitor_override {
                cfg.target_monitor = ov;
            }
            if crate::win_util::should_pause_effects(&cfg) {
                cfg.reduce_motion = true;
            }
            spawn_transition_fast_async(cfg, path, predecoded_new, predecoded_old);
        }
        PickerExitAction::Random => {
            spawn_random_transition_async(cfg);
        }
        PickerExitAction::OpenSettings => {
            open_or_focus_settings();
        }
    }
}

/// Returns local wallpapers in `folder` using the warm mtime-validated directory cache.
pub fn list_local_wallpapers_cached(folder: &str) -> Vec<PathBuf> {
    let p = std::path::Path::new(folder);
    if folder.trim().is_empty() || !p.exists() {
        return Vec::new();
    }
    let dir_mtime = std::fs::metadata(p).and_then(|m| m.modified()).ok();
    if let Ok(guard) = warm_dir_cache().lock() {
        if let Some((ref cached_dir, cached_mtime, ref cached_paths)) = *guard {
            if cached_dir.eq_ignore_ascii_case(folder)
                && cached_mtime.is_some()
                && cached_mtime == dir_mtime
            {
                return cached_paths.clone();
            }
        }
    }
    let paths = list_local_wallpapers(folder);
    if let Ok(mut guard) = warm_dir_cache().lock() {
        *guard = Some((folder.to_string(), dir_mtime, paths.clone()));
    }
    paths
}

fn spawn_local_scan(
    folder: String,
    mon_bounds: RECT,
    mon_saved_wp: Option<String>,
    last_wp: String,
    gen_id: u64,
    tx: Sender<SourceMsg>,
    wake: Option<Arc<WakeEvent>>,
) {
    std::thread::spawn(move || {
        let _com = ComGuard::new();
        let p = std::path::Path::new(&folder);
        if folder.trim().is_empty() || !p.exists() {
            let _ = tx.send(SourceMsg::Error {
                gen_id,
                message: "Your wallpaper folder could not be found.".into(),
                missing_folder: true,
            });
            if let Some(w) = wake {
                w.signal();
            }
            return;
        }
        let paths = list_local_wallpapers_cached(&folder);
        // Perform COM wallpaper identity, WE running check, and WallpaperCache hash matching off the UI thread.
        let recent_visual = get_recent_visual_wallpaper(mon_bounds);
        let we_running = recent_visual.is_none() && is_wallpaper_engine_running();
        let live_wp = recent_visual
            .as_ref()
            .map(|(p, _)| p.clone())
            .or_else(|| get_wallpaper_for_monitor(mon_bounds));
        let matched_path = resolve_matching_local_path_bg(
            &paths,
            live_wp.as_deref(),
            mon_saved_wp.as_deref(),
            &last_wp,
        );
        let _ = tx.send(SourceMsg::LocalPaths {
            gen_id,
            paths,
            live_wp,
            we_running,
            matched_path,
        });
        if let Some(w) = wake {
            w.signal();
        }
    });
}

fn spawn_local_thumb_workers(
    active_gen: Arc<AtomicU64>,
    wake: Option<Arc<WakeEvent>>,
) -> (Arc<PriorityThumbQueue>, Receiver<LocalThumbResult>) {
    let queue = PriorityThumbQueue::new();
    let (res_tx, res_rx) = mpsc::channel::<LocalThumbResult>();
    let worker_count = 2usize;

    for _ in 0..worker_count {
        let q = queue.clone();
        let tx = res_tx.clone();
        let gen_ref = active_gen.clone();
        let wake_c = wake.clone();
        std::thread::spawn(move || {
            let _com = ComGuard::new();
            let wic = WicDecoderSession::new();
            while let Some(job) = q.pop_nearest(&gen_ref) {
                if gen_ref.load(Ordering::Acquire) != job.gen_id {
                    continue;
                }
                let mem_key = thumb_mem_key(&job.path, job.max_w);
                let cached_mem = mem_key
                    .as_deref()
                    .and_then(|k| warm_thumb_cache().lock().ok().and_then(|mut c| c.get(k)));
                let decoded = if let Some(hit) = cached_mem {
                    Some(hit)
                } else {
                    let loaded = if let Some(ref session) = wic {
                        session.load_or_build_cached_thumb(&job.path, job.max_w)
                    } else {
                        crate::win_util::load_or_build_cached_thumb(&job.path, job.max_w)
                    };
                    loaded.map(|(img, accent)| {
                        let arc_img = Arc::new(img);
                        if let Some(k) = mem_key {
                            if let Ok(mut c) = warm_thumb_cache().lock() {
                                c.insert(k, Arc::clone(&arc_img), accent);
                            }
                        }
                        (arc_img, accent)
                    })
                };
                if gen_ref.load(Ordering::Acquire) != job.gen_id {
                    continue;
                }
                if tx
                    .send(LocalThumbResult {
                        gen_id: job.gen_id,
                        item_idx: job.item_idx,
                        decoded,
                    })
                    .is_err()
                {
                    break;
                }
                if let Some(ref w) = wake_c {
                    w.signal();
                }
            }
        });
    }
    (queue, res_rx)
}

fn spawn_wallhaven_hd_workers(
    active_gen: Arc<AtomicU64>,
    wake: Option<Arc<WakeEvent>>,
) -> (Arc<WhHdQueue>, Receiver<WhHdResult>) {
    let queue = WhHdQueue::new();
    let (res_tx, res_rx) = mpsc::channel::<WhHdResult>();
    for _ in 0..2 {
        let q = queue.clone();
        let tx = res_tx.clone();
        let gen_ref = active_gen.clone();
        let wake_c = wake.clone();
        std::thread::spawn(move || {
            let _com = ComGuard::new();
            let wic = WicDecoderSession::new();
            while let Some(job) = q.pop_nearest(&gen_ref) {
                if gen_ref.load(Ordering::Acquire) != job.gen_id {
                    continue;
                }
                let mem_key = format!("wh-hd|{}|{}", job.wh_id, WH_HD_PREVIEW_MAX_W);
                let cached_mem = warm_thumb_cache()
                    .lock()
                    .ok()
                    .and_then(|mut c| c.get(&mem_key));
                let decoded = if let Some(hit) = cached_mem {
                    Some(hit)
                } else {
                    let hd_cache_key = format!("hd_{}", job.wh_id);
                    let img_opt = if let Some(local_path) =
                        find_existing_download(&job.wh_id, &job.download_folder)
                    {
                        if let Some(ref session) = wic {
                            session.decode_file(&local_path, WH_HD_PREVIEW_MAX_W)
                        } else {
                            decode_image_file_wic(&local_path, WH_HD_PREVIEW_MAX_W)
                        }
                    } else if let Some(cached_bytes) = load_wallhaven_disk_cache(&hd_cache_key) {
                        if let Some(ref session) = wic {
                            session.decode_bytes(&cached_bytes, WH_HD_PREVIEW_MAX_W)
                        } else {
                            decode_image_bytes_wic(&cached_bytes, WH_HD_PREVIEW_MAX_W)
                        }
                    } else if let Ok(bytes) = download_preview_bytes(&job.full_url) {
                        save_wallhaven_disk_cache(&hd_cache_key, &bytes);
                        if gen_ref.load(Ordering::Acquire) != job.gen_id {
                            continue;
                        }
                        if let Some(ref session) = wic {
                            session.decode_bytes(&bytes, WH_HD_PREVIEW_MAX_W)
                        } else {
                            decode_image_bytes_wic(&bytes, WH_HD_PREVIEW_MAX_W)
                        }
                    } else {
                        None
                    };
                    img_opt.map(|img| {
                        let accent = extract_vibrant_accent(&img);
                        let arc_img = Arc::new(img);
                        if let Ok(mut c) = warm_thumb_cache().lock() {
                            c.insert(mem_key, Arc::clone(&arc_img), accent);
                        }
                        (arc_img, accent)
                    })
                };
                if gen_ref.load(Ordering::Acquire) != job.gen_id {
                    continue;
                }
                if tx
                    .send(WhHdResult {
                        gen_id: job.gen_id,
                        item_idx: job.item_idx,
                        decoded,
                    })
                    .is_err()
                {
                    break;
                }
                if let Some(ref w) = wake_c {
                    w.signal();
                }
            }
        });
    }
    (queue, res_rx)
}

fn spawn_we_scan(
    custom_exe: String,
    include_defaults: bool,
    custom_thumbs: std::collections::BTreeMap<String, String>,
    active_mon_idx: usize,
    gen_id: u64,
    tx: Sender<SourceMsg>,
    wake: Option<Arc<WakeEvent>>,
) {
    // Pure local disk scan of Steam Workshop project.json files — NEVER spawns wallpaper64.exe!
    std::thread::spawn(move || {
        let active_we_id = detect_active_we_wallpaper_id(&custom_exe, active_mon_idx);
        match scan_wallpaper_engine(&custom_exe, include_defaults, &custom_thumbs) {
            Ok((exe, entries)) => {
                let _ = tx.send(SourceMsg::WeEntries {
                    gen_id,
                    exe,
                    entries,
                    active_we_id,
                });
            }
            Err(message) => {
                let _ = tx.send(SourceMsg::Error {
                    gen_id,
                    message,
                    missing_folder: true,
                });
            }
        }
        if let Some(w) = wake {
            w.signal();
        }
    });
}

fn spawn_wallhaven_loader(
    cfg: &AppConfig,
    query_override: Option<String>,
    page: u32,
    gen_id: u64,
    active_gen: Arc<AtomicU64>,
    tx: Sender<SourceMsg>,
    wake: Option<Arc<WakeEvent>>,
) {
    let q = query_override.unwrap_or_else(|| cfg.wallhaven_query.clone());
    let sort = cfg.wallhaven_sorting.clone();
    let cats = cfg.wallhaven_categories.clone();
    let pur = cfg.wallhaven_purity.clone();
    let key = cfg.wallhaven_api_key.clone();
    let page = page.max(1);

    std::thread::spawn(move || {
        let _com = ComGuard::new();
        match search_wallhaven(&q, &sort, &cats, &pur, &key, page) {
            Ok(entries) => {
                if active_gen.load(Ordering::Acquire) != gen_id {
                    return;
                }
                let _ = tx.send(SourceMsg::WallhavenEntries {
                    gen_id,
                    page,
                    entries: entries.clone(),
                });
                if let Some(ref w) = wake {
                    w.signal();
                }
                // Bounded 3-worker thumbnail downloader (no global rayon thread-pool bloat!)
                let queue = Arc::new(Mutex::new(
                    entries.into_iter().enumerate().collect::<std::collections::VecDeque<_>>(),
                ));
                let mut joins = Vec::with_capacity(3);
                for _ in 0..3 {
                    let q_ref = queue.clone();
                    let gen_ref = active_gen.clone();
                    let tx_c = tx.clone();
                    let wake_c = wake.clone();
                    joins.push(std::thread::spawn(move || {
                        let _com = ComGuard::new();
                        let wic = WicDecoderSession::new();
                        loop {
                            if gen_ref.load(Ordering::Acquire) != gen_id {
                                break;
                            }
                            let next = q_ref.lock().ok().and_then(|mut g| g.pop_front());
                            let Some((idx, e)) = next else { break; };
                            let cache_key = format!("th_{}", e.id);
                            let bytes_opt = load_wallhaven_disk_cache(&cache_key).or_else(|| {
                                let fetched = download_bytes(&e.thumb_url).ok()?;
                                save_wallhaven_disk_cache(&cache_key, &fetched);
                                Some(fetched)
                            });
                            if let Some(bytes) = bytes_opt {
                                if gen_ref.load(Ordering::Acquire) != gen_id {
                                    break;
                                }
                                let img_opt = if let Some(ref session) = wic {
                                    session.decode_bytes(&bytes, 800)
                                } else {
                                    decode_image_bytes_wic(&bytes, 800)
                                };
                                if let Some(img) = img_opt {
                                    let accent = extract_vibrant_accent(&img);
                                    if tx_c
                                        .send(SourceMsg::WallhavenThumb {
                                            gen_id,
                                            index: idx,
                                            img,
                                            accent,
                                        })
                                        .is_err()
                                    {
                                        break;
                                    }
                                    if let Some(ref w) = wake_c {
                                        w.signal();
                                    }
                                }
                            }
                        }
                    }));
                }
                for j in joins {
                    let _ = j.join();
                }
            }
            Err(message) => {
                if active_gen.load(Ordering::Acquire) == gen_id {
                    let _ = tx.send(SourceMsg::Error {
                        gen_id,
                        message,
                        missing_folder: false,
                    });
                    if let Some(w) = wake {
                        w.signal();
                    }
                }
            }
        }
    });
}

fn run_picker_loop(
    cfg: &mut AppConfig,
    baseline_cfg: &mut AppConfig,
    mon: MonitorRect,
    all_monitors: &[MonitorRect],
    mut measure: Option<&mut MeasureSession>,
) -> PickerExitAction {
    if let Some(m) = measure.as_deref_mut() {
        m.run_start = Instant::now();
    }
    let mon_count = all_monitors.len();
    // Strictly bound the topmost Picker window to `mon.work` so it NEVER draws a single pixel
    // over the taskbar at any frame! Behind a transparent taskbar, the synchronized Progman
    // desktop-layer swapchain renders the exact continuation of every transition in real time.
    let area = mon.work;
    let w = (area.right - area.left).max(320) as u32;
    let h = (area.bottom - area.top).max(240) as u32;
    let work_left = 0.0_f32;
    let work_top = 0.0_f32;
    let work_w = w as f32;
    let work_h = h as f32;
    let mon_w_f = mon.width().max(1) as f32;
    let mon_h_f = mon.height().max(1) as f32;
    let mon_aspect = mon_w_f / mon_h_f;
    let sub_origin_uv = [
        (area.left - mon.bounds.left) as f32 / mon_w_f,
        (area.top - mon.bounds.top) as f32 / mon_h_f,
    ];
    let sub_size_uv = [w as f32 / mon_w_f, h as f32 / mon_h_f];
    let max_mon_w = all_monitors
        .iter()
        .map(|m| m.width() as u32)
        .max()
        .unwrap_or(1920)
        .clamp(1280, 3840);

    let Ok(shaders) = get_shader_bytecodes() else {
        return PickerExitAction::None;
    };

    let Some(((mut dev, mut ctx, mut factory), was_warm)) = take_or_create_d3d11() else {
        return PickerExitAction::None;
    };
    if let Some(m) = measure.as_deref_mut() {
        m.was_warm_device = was_warm;
    }

    unsafe {
        let mut pipe_opt = get_or_create_picker_pipeline(&dev, shaders);
        if pipe_opt.is_none() && was_warm {
            // Warm device was invalidated (e.g. GPU driver reset/sleep): retry once fresh.
            release_cached_picker_factories();
            if let Some((d, c, f)) = create_d3d11_device() {
                dev = d;
                ctx = c;
                factory = f;
                pipe_opt = get_or_create_picker_pipeline(&dev, shaders);
            }
        }
        let Some(pipe) = pipe_opt else {
            return PickerExitAction::None;
        };
        let WarmPickerPipeline {
            dcomp,
            vs,
            ps,
            trans_vs,
            trans_ps,
            sampler,
            blend,
            cb,
            trans_cb,
            dummy_srv,
            placeholder_srv,
            ..
        } = pipe;

        let cls = to_wide_null("WallFlowRustPickerStage");
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(picker_wndproc),
            hInstance: hinst.into(),
            hCursor: arrow,
            lpszClassName: PCWSTR(cls.as_ptr()),
            style: CS_DBLCLKS,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            PCWSTR(cls.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            area.left,
            area.top,
            w as i32,
            h as i32,
            None,
            None,
            hinst,
            None,
        ) else {
            return PickerExitAction::None;
        };

        // True per-monitor DPI scaling driven by unified `crate::theme::Radius`.
        let dpi = window_dpi_scale(hwnd);
        let radius_card = ThemeRadius::PICKER_CARD * dpi;
        let radius_ctrl = ThemeRadius::PICKER_CONTROL * dpi;

        let shared = Arc::new(SharedEvents {
            queue: Mutex::new(Vec::new()),
            opened_at: Instant::now(),
            hover_clickable: AtomicBool::new(false),
        });
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Arc::as_ptr(&shared) as isize);
        if cfg.feature_drag_drop {
            DragAcceptFiles(hwnd, true);
        }

        let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: w,
            Height: h,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
            ..Default::default()
        };
        let Ok(swap) = factory.CreateSwapChainForComposition(&dev, &sc_desc, None) else {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };
        // Low-latency waitable frame pacing (<= 1 frame input-to-screen latency at 60–240 Hz).
        let frame_waitable = WaitableHandle(swap.cast::<IDXGISwapChain2>().ok().and_then(|sc2| {
            let _ = sc2.SetMaximumFrameLatency(1);
            let h = sc2.GetFrameLatencyWaitableObject();
            if h.is_invalid() { None } else { Some(h) }
        }));

        let Ok(dcomp_target) = dcomp.CreateTargetForHwnd(hwnd, true) else {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };
        let Ok(dcomp_visual) = dcomp.CreateVisual() else {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };
        let _ = dcomp_visual.SetContent(&swap);
        let _ = dcomp_target.SetRoot(&dcomp_visual);
        let _ = dcomp.Commit();

        let Ok(back): Result<ID3D11Texture2D, _> = swap.GetBuffer(0) else {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };
        let mut rtv: Option<ID3D11RenderTargetView> = None;
        if dev.CreateRenderTargetView(&back, None, Some(&mut rtv)).is_err() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        }
        let Some(rtv) = rtv else {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };

        let Some((d2d_factory, dwrite)) = get_or_create_d2d_dwrite() else {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };
        let Ok(dxgi_surface): Result<IDXGISurface, _> = back.cast() else {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };
        let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let Ok(mut d2d_rt): Result<ID2D1RenderTarget, _> =
            d2d_factory.CreateDxgiSurfaceRenderTarget(&dxgi_surface, &rt_props)
        else {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };

        let chrome_theme = picker_chrome_theme(cfg.settings_theme);
        let preset_accent = cfg.accent_preset.picker_rgba_f32();
        let make_brushes = |rt: &ID2D1RenderTarget| {
            let s = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: chrome_theme.surface.0, g: chrome_theme.surface.1, b: chrome_theme.surface.2, a: chrome_theme.surface_alpha }, None).ok()?;
            let b = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: chrome_theme.border.0, g: chrome_theme.border.1, b: chrome_theme.border.2, a: chrome_theme.border_alpha }, None).ok()?;
            let t = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: chrome_theme.text.0, g: chrome_theme.text.1, b: chrome_theme.text.2, a: 0.98 }, None).ok()?;
            let m = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: chrome_theme.muted.0, g: chrome_theme.muted.1, b: chrome_theme.muted.2, a: 0.90 }, None).ok()?;
            let a = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: preset_accent[0], g: preset_accent[1], b: preset_accent[2], a: 0.90 }, None).ok()?;
            let af = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: preset_accent[0], g: preset_accent[1], b: preset_accent[2], a: 0.22 }, None).ok()?;
            let sh = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: chrome_theme.shadow_alpha }, None).ok()?;
            let hf = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: chrome_theme.hover_rgb.0, g: chrome_theme.hover_rgb.1, b: chrome_theme.hover_rgb.2, a: chrome_theme.hover_alpha }, None).ok()?;
            let st = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.96, g: 0.79, b: 0.42, a: 0.98 }, None).ok()?;
            Some((s, b, t, m, a, af, sh, hf, st))
        };

        let Some((
            mut brush_surface,
            mut brush_border,
            mut brush_text,
            mut brush_muted,
            mut brush_accent,
            mut brush_accent_fill,
            mut brush_shadow,
            mut brush_hover_fill,
            mut brush_star,
        )) = make_brushes(&d2d_rt) else {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };

        let wf = w as f32;
        let hf = h as f32;
        let layout = compute_picker_layout_in_work(work_left, work_top, work_w, work_h, dpi);

        let Some(text_fmts) = get_or_create_text_formats(&dwrite, w, h, dpi, cfg.language, &layout) else {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };
        let WarmPickerTextFormats {
            fmt_day,
            fmt_date,
            fmt_time,
            fmt_title,
            fmt_body,
            fmt_search,
            fmt_seg,
            fmt_hint_key,
            fmt_hint_lbl,
            hints_local,
            hints_wh,
            hints_we,
            ..
        } = text_fmts;

        // Present Frame 0 IMMEDIATELY (warm hotkey-to-first-frame < 10 ms!) BEFORE SetForegroundWindow
        // and background worker thread spawns so the user sees instant visual response on frame 0!
        let _ = ShowWindow(hwnd, SW_SHOW);
        {
            let clear0 = [0.0f32, 0.0, 0.0, 0.0];
            ctx.ClearRenderTargetView(&rtv, &clear0);
            let vp0 = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: wf,
                Height: hf,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            ctx.RSSetViewports(Some(&[vp0]));
            ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            ctx.OMSetBlendState(&blend, None, 0xFFFFFFFF);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            ctx.VSSetShader(&vs, None);
            ctx.PSSetShader(&ps, None);
            ctx.PSSetSamplers(0, Some(&[Some(sampler.clone())]));
            ctx.VSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
            let bg0 = CardCB {
                viewport_size: [wf, hf],
                center_px: [wf * 0.5, hf * 0.5],
                half_size_px: [wf * 0.5, hf * 0.5],
                uv_scale: [1.0, 1.0],
                rotation_rad: 0.0,
                skew_x: 0.0,
                tilt_y: 0.0,
                corner_rad_px: 0.0,
                opacity: 0.06,
                border_px: 0.0,
                depth_dim: 1.0,
                shadow_strength: 0.0,
                border_color: [
                    chrome_theme.backdrop_rgb[0],
                    chrome_theme.backdrop_rgb[1],
                    chrome_theme.backdrop_rgb[2],
                    1.0,
                ],
                pass_mode: 1.0,
                backdrop_dim: 0.0,
                uv_offset: [0.0, 0.0],
                wp_pos_mode: 0.0,
                light_pos_norm: [0.0, 0.0],
                sheen_strength: 0.0,
            };
            ctx.UpdateSubresource(&cb, 0, None, &bg0 as *const _ as *const _, 0, 0);
            ctx.PSSetShaderResources(0, Some(&[Some(dummy_srv.clone())]));
            ctx.Draw(4, 0);
            ctx.OMSetRenderTargets(None, None);
            let _ = swap.Present(0, DXGI_PRESENT(0));
            if let Some(m) = measure.as_deref_mut() {
                m.first_frame_ms = m.run_start.elapsed().as_secs_f64() * 1000.0;
            }
        }
        if let Some(m_ref) = measure.as_deref() {
            let quick_ms = m_ref.quick_close_ms;
            let hwnd_val = hwnd.0 as isize;
            std::thread::spawn(move || {
                if let Some(ms) = quick_ms {
                    std::thread::sleep(Duration::from_millis(ms));
                } else {
                    std::thread::sleep(Duration::from_millis(280));
                    for _ in 0..12 {
                        let h = HWND(hwnd_val as *mut _);
                        let wparam = WPARAM(((-120i16 as u16) as usize) << 16);
                        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                            h,
                            WM_MOUSEWHEEL,
                            wparam,
                            LPARAM(0),
                        );
                        std::thread::sleep(Duration::from_millis(60));
                    }
                    std::thread::sleep(Duration::from_millis(2000));
                }
                let h = HWND(hwnd_val as *mut _);
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    h,
                    WM_CLOSE,
                    WPARAM(0),
                    LPARAM(0),
                );
            });
        }
        let _ = SetForegroundWindow(hwnd);
        SetCursor(arrow);

        // Spawn background workers AFTER Frame 0 is already presented on screen (0ms UI delay!).
        // 1. Coalescing background config saver (guarantees ZERO disk I/O on the UI thread and
        //    collapses rapid S/T/B/V bursts into ONE atomic disk write instead of N sequential flushes!).
        let (cfg_save_tx, cfg_save_rx) = mpsc::channel::<(AppConfig, AppConfig)>();
        std::thread::spawn(move || {
            while let Ok((mut latest, mut base)) = cfg_save_rx.recv() {
                while let Ok((newer, _)) = cfg_save_rx.try_recv() {
                    latest = newer;
                }
                latest.save_diff(&mut base);
            }
        });
        let queue_cfg_save = |cur: &AppConfig, base: &mut AppConfig| {
            let _ = cfg_save_tx.send((cur.clone(), base.clone()));
            *base = cur.clone();
        };

        let active_mon_idx = all_monitors
            .iter()
            .position(|m| m.bounds.left == mon.bounds.left && m.bounds.top == mon.bounds.top);
        let mon_key = format!("{},{}", mon.bounds.left, mon.bounds.top);
        let mon_saved_wp = cfg.last_wallpapers_by_monitor.get(&mon_key).cloned();

        // Pure O(1) in-memory active visual check (zero COM IPC, zero process snapshots, zero disk I/O
        // on the UI thread!). Full wallpaper/WE identity is resolved on background worker threads.
        let recent_visual_on_open = get_recent_visual_wallpaper(mon.bounds);
        let mut we_running_on_open = false;
        let live_wp_on_open = recent_visual_on_open.as_ref().map(|(p, _)| p.clone());
        let folder_norm_lc = cfg.wallpaper_folder.trim().replace('/', "\\").to_ascii_lowercase();
        let expected_local_wp_in_folder = cfg.source_mode == SourceMode::Local
            && !folder_norm_lc.is_empty()
            && [
                live_wp_on_open
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned()),
                mon_saved_wp.clone(),
                (!cfg.last_wallpaper.is_empty()).then(|| cfg.last_wallpaper.clone()),
            ]
            .into_iter()
            .flatten()
            .any(|cand| cand.replace('/', "\\").to_ascii_lowercase().starts_with(&folder_norm_lc));

        // Event-driven wake handle signaled by all background workers so idle sleeps at 0 wakeups/sec.
        let bg_wake = WakeEvent::new();

        // 2. Background current-monitor wallpaper predecoder for smooth open zoom-out & transitions.
        let predecoded_old_slot: Arc<Mutex<Option<PredecodedOldMonitors>>> = Arc::new(Mutex::new(None));
        let (sharp_tx, sharp_rx) = mpsc::channel::<(Arc<RgbaImage>, Option<PathBuf>)>();
        let mut backdrop_worker_started = false;
        let bg_wake_bd = bg_wake.clone();
        let all_mon_rects_bd: Vec<RECT> = all_monitors.iter().map(|m| m.bounds).collect();
        let spawn_backdrop_worker = move |sharp_tx: Sender<(Arc<RgbaImage>, Option<PathBuf>)>,
                                          slot: Arc<Mutex<Option<PredecodedOldMonitors>>>| {
            let mon_rects = all_mon_rects_bd.clone();
            let active_bounds = mon.bounds;
            let backdrop_decode_w = max_mon_w.min(1280);
            let wake_c = bg_wake_bd.clone();
            std::thread::spawn(move || {
                let _com = ComGuard::new();
                let wic = WicDecoderSession::new();
                let mut decoded = Vec::with_capacity(mon_rects.len());
                let mut active_sent = false;
                let mut ordered_rects = Vec::with_capacity(mon_rects.len());
                for &r in &mon_rects {
                    if r.left == active_bounds.left && r.top == active_bounds.top {
                        ordered_rects.push(r);
                    }
                }
                for &r in &mon_rects {
                    if !(r.left == active_bounds.left && r.top == active_bounds.top) {
                        ordered_rects.push(r);
                    }
                }
                for r in ordered_rects {
                    if let Some((p, arc_img)) = get_recent_visual_wallpaper(r) {
                        if !active_sent {
                            let _ = sharp_tx.send((Arc::clone(&arc_img), Some(p)));
                            if let Some(ref w) = wake_c {
                                w.signal();
                            }
                            active_sent = true;
                        }
                        decoded.push((r, arc_img));
                        continue;
                    }
                    if let Some(p) = get_wallpaper_for_monitor(r) {
                        let img_opt = if let Some(ref session) = wic {
                            session.decode_file(&p, backdrop_decode_w)
                        } else {
                            decode_image_file_wic(&p, backdrop_decode_w)
                        };
                        if let Some(img) = img_opt {
                            let arc_img = Arc::new(img);
                            if !active_sent {
                                let _ = sharp_tx.send((Arc::clone(&arc_img), Some(p.clone())));
                                if let Some(ref w) = wake_c {
                                    w.signal();
                                }
                                active_sent = true;
                            }
                            decoded.push((r, arc_img));
                        }
                    }
                }
                if let Ok(mut guard) = slot.lock() {
                    *guard = Some(decoded);
                }
            });
        };
        if expected_local_wp_in_folder {
            backdrop_worker_started = true;
            spawn_backdrop_worker(sharp_tx.clone(), predecoded_old_slot.clone());
        }

        let predecoded_new_slot: Arc<Mutex<Option<PredecodedTransition>>> = Arc::new(Mutex::new(None));
        let predecode_gen = Arc::new(AtomicU64::new(0));

        // 3. Source channel + center-priority windowed streaming thumbnail workers (Wallhaven HD workers spawned lazily).
        let source_gen = Arc::new(AtomicU64::new(1));
        let (src_tx, src_rx) = mpsc::channel::<SourceMsg>();
        let (thumb_queue, thumb_res_rx) = spawn_local_thumb_workers(source_gen.clone(), bg_wake.clone());
        let mut wh_hd_workers: Option<(Arc<WhHdQueue>, Receiver<WhHdResult>)> =
            if cfg.source_mode == SourceMode::Wallhaven {
                Some(spawn_wallhaven_hd_workers(source_gen.clone(), bg_wake.clone()))
            } else {
                None
            };

        let bg_wake_src = bg_wake.clone();
        let scan_mon_bounds = mon.bounds;
        let scan_mon_saved_wp = mon_saved_wp.clone();
        let scan_active_mon_idx = active_mon_idx.unwrap_or(0);
        let start_source_load = move |cfg: &AppConfig,
                                      query_override: Option<String>,
                                      wh_page: u32,
                                      gen_counter: &Arc<AtomicU64>,
                                      tx: &Sender<SourceMsg>|
         -> u64 {
            let g = gen_counter.fetch_add(1, Ordering::AcqRel) + 1;
            match cfg.source_mode {
                SourceMode::Local => spawn_local_scan(
                    cfg.wallpaper_folder.clone(),
                    scan_mon_bounds,
                    scan_mon_saved_wp.clone(),
                    cfg.last_wallpaper.clone(),
                    g,
                    tx.clone(),
                    bg_wake_src.clone(),
                ),
                SourceMode::Wallhaven => spawn_wallhaven_loader(
                    cfg,
                    query_override,
                    wh_page,
                    g,
                    gen_counter.clone(),
                    tx.clone(),
                    bg_wake_src.clone(),
                ),
                SourceMode::WallpaperEngine => spawn_we_scan(
                    cfg.we_exe_path.clone(),
                    cfg.we_include_defaults,
                    cfg.we_custom_thumbs.clone(),
                    scan_active_mon_idx,
                    g,
                    tx.clone(),
                    bg_wake_src.clone(),
                ),
            }
            g
        };

        // Ensure current wallpaper folder is tracked in `saved_folders` for Tab quick-switch.
        cfg.remember_folder(&cfg.wallpaper_folder.clone());

        let mut wh_page: u32 = 1;
        let mut we_exe_detected: Option<PathBuf> = None;
        let mut folders_open = false;
        let mut folder_row_hits: Vec<(D2D_RECT_F, String)> = Vec::new();
        // Opt-in Command Palette (`Ctrl+K` / `Ctrl+P`, OFF by default).
        let mut cmd_palette_open = false;
        let mut cmd_palette_query = String::new();
        let mut cmd_palette_sel: usize = 0;
        let mut cmd_palette_panel_rect = D2D_RECT_F::default();
        let mut cmd_palette_hits: Vec<(D2D_RECT_F, PaletteCommandId)> = Vec::new();
        let mut active_gen = start_source_load(cfg, None, wh_page, &source_gen, &src_tx);
        let mut load_state = LoadState::Loading;

        let mut sharp_backdrop: Option<(ID3D11ShaderResourceView, u32, u32, u32, u32)> = None;
        let mut sharp_backdrop_done = false;
        let mut active_desktop_wp_path: Option<PathBuf> = live_wp_on_open.clone();
        let mut open_focused_current_wp = false;

        let mut all_items: Vec<PickerItem> = Vec::new();
        let mut filtered_indices: Vec<usize> = Vec::new();
        let mut favorites_only = false;
        let mut history_view = false;
        let mut active_collection: Option<String> = None;
        let mut active_mood = ColorMood::All;
        let mut is_searching = false;
        let mut ignore_next_char = false;
        let mut search_query = String::new();

        let mut download_rx: Option<Receiver<DownloadMsg>> = None;
        let mut download_status: Option<String> = None;

        let mut scroll_spring = Spring1D::new(0.0, OMEGA_SCROLL);

        // Shared critically damped springs for Open, Dismiss, Style Morph, and Accent Color
        let mut open_spring = Spring1D::new(if cfg.reduce_motion { 1.0 } else { 0.0 }, OMEGA_OPEN);
        open_spring.set_target(1.0);
        let mut dismiss_spring = Spring1D::new(1.0, OMEGA_CLOSE);
        let mut reverse_open_on_close = false;

        let mut prev_style = cfg.picker_style;
        let mut style_morph_spring = Spring1D::new(1.0, OMEGA_MORPH);
        let mut style_scroll_memory: [Option<f32>; 6] = [None; 6];
        let mut hero_tilt_x = Spring1D::new(0.0, OMEGA_HOVER);
        let mut hero_tilt_y = Spring1D::new(0.0, OMEGA_HOVER);
        let mut hero_sheen = Spring1D::new(0.0, OMEGA_HOVER);

        let mut accent_spring = SpringColor::new(preset_accent, OMEGA_ACCENT);
        let mut expand_state: Option<ExpandState> = None;

        // Feature 1 (Peek): Hold Space to smoothly preview selected wallpaper full screen
        let mut peek_spring = Spring1D::new(0.0, OMEGA_PEEK);
        // Feature 5 (Surprise me): R spins the carousel with exponential momentum decay.
        let mut surprise_spinning = false;
        let mut peek_active = false;
        // Opt-in Full Preview before applying (Enter -> preview full screen; Enter -> apply, Esc -> restore).
        let mut full_preview = FullPreviewState::Inactive;
        let mut full_preview_apply_rect = D2D_RECT_F::default();
        let mut full_preview_restore_rect = D2D_RECT_F::default();
        let mut peek_full_srv: Option<(PathBuf, ID3D11ShaderResourceView, u32, u32)> = None;

        // Feature 3 (Monitor Throw): Keys 1/2 fly selected card toward a specific monitor only
        let mut throw_anim: Option<ThrowAnim> = None;

        let mut mouse_x = -1000.0f32;
        let mut mouse_y = -1000.0f32;
        let mut intro_step: u8 = if cfg.intro_seen { 0 } else { 1 };
        let mut intro_next_rect = D2D_RECT_F::default();
        let mut intro_skip_rect = D2D_RECT_F::default();
        let mut drag_active = false;
        let mut drag_moved = false;
        let mut drag_start_x = 0.0f32;
        let mut drag_last_x = 0.0f32;
        let mut drag_last_time = Instant::now();
        let mut drag_vel_ema = 0.0f32;
        let mut toast_text = String::new();
        let mut toast_until = Instant::now();

        let mut last_predecoded_path = PathBuf::new();
        let mut focus_changed_at = Instant::now();
        let mut last_focus_idx: Option<usize> = None;
        let mut last_tick_sound_at = Instant::now() - Duration::from_secs(1);

        let mut drawn_slots: Vec<DrawnSlot> = Vec::with_capacity(POOL_SIZE);
        let mut state_btn_hit: Option<(D2D_RECT_F, StateAction)> = None;

        let open_time = Instant::now();
        let mut last_frame = Instant::now();
        let mut last_clock_poll = Instant::now() - Duration::from_secs(2);
        let mut clock_header = format_clock_header(cfg.language);

        let mut closing_since: Option<Instant> = None;
        let mut close_start_alpha: f32 = 1.0;
        let mut cur_vis_alpha: f32 = 0.0;
        let mut pending_close: Option<PendingClose> = None;
        let mut running = true;
        let mut msg = MSG::default();

        // Unpack verified non-overlapping responsive layout rects.
        let cx = layout.cx;
        let cy = layout.cy;
        let day_rect = layout.day_rect;
        let date_rect = layout.date_rect;
        let time_rect = layout.time_rect;
        let search_rect = layout.search_rect;
        let seg_outer = layout.seg_outer;
        let seg_local_rect = layout.seg_local_rect;
        let seg_wh_rect = layout.seg_wh_rect;
        let seg_we_rect = layout.seg_we_rect;
        let bottom_meta_rect = layout.bottom_meta_rect;
        let bottom_hints_rect = layout.bottom_hints_rect;
        let stage_avail_h = layout.stage_avail_h;
        let ui_s = layout.scale;

        let rebuild_filter = |all: &[PickerItem],
                              cfg: &AppConfig,
                              fav_only: bool,
                              mood: ColorMood,
                              query: &str,
                              active_col: Option<&str>,
                              out: &mut Vec<usize>| {
            out.clear();
            let q = query.trim().to_lowercase();
            let color_target = if cfg.feature_color_search {
                parse_color_search_query(query)
            } else {
                None
            };
            let tag_only_q = if color_target.is_some() {
                None
            } else {
                q.strip_prefix('#').map(str::trim)
            };
            let mut color_scored: Vec<(usize, f32)> = Vec::new();
            for (i, item) in all.iter().enumerate() {
                let fav_key = if item.is_we {
                    item.we_project_json.to_string_lossy()
                } else {
                    item.full_path.to_string_lossy()
                };
                if !item.is_online && fav_only && !cfg.is_favorite(&fav_key) {
                    continue;
                }
                if !item.is_online && cfg.feature_collections {
                    if let Some(col) = active_col {
                        if !cfg.wallpaper_has_tag(&fav_key, col) {
                            continue;
                        }
                    }
                }
                if mood != ColorMood::All
                    && (item.thumb_state != ThumbState::Loaded
                        || classify_color_mood(item.accent) != mood)
                {
                    continue;
                }
                if let Some(target_rgb) = color_target {
                    if item.thumb_state != ThumbState::Loaded {
                        continue;
                    }
                    let dist = accent_color_distance(target_rgb, item.accent);
                    if dist <= 0.42 {
                        color_scored.push((i, dist));
                    }
                    continue;
                }
                if !q.is_empty() && !item.is_online {
                    if let Some(tq) = tag_only_q.filter(|_| cfg.feature_collections) {
                        let tags = cfg.tags_for_wallpaper(&fav_key);
                        if !tags.iter().any(|t| t.to_lowercase().contains(tq)) {
                            continue;
                        }
                    } else {
                        let tag_hit = cfg.feature_collections
                            && cfg
                                .tags_for_wallpaper(&fav_key)
                                .iter()
                                .any(|t| t.to_lowercase().contains(&q));
                        if !item.name_lower.contains(&q) && !tag_hit {
                            continue;
                        }
                    }
                }
                out.push(i);
            }
            if color_target.is_some() {
                color_scored.sort_by(|a, b| a.1.total_cmp(&b.1));
                out.extend(color_scored.into_iter().map(|(i, _)| i));
            }
        };

        // Minimal color mood dot hit rects sitting quietly to the right of search_rect (zero overlap!).
        let mood_pill_h = (search_rect.bottom - search_rect.top) * 0.78;
        let mood_cy = (search_rect.top + search_rect.bottom) * 0.5;
        let mood_dot_r = (5.5 * ui_s).clamp(4.0, 8.0);
        let mood_dot_gap = (19.0 * ui_s).clamp(14.0, 26.0);
        let mood_pad_x = 12.0 * ui_s;
        let mood_pill_w = mood_pad_x * 2.0 + mood_dot_gap * (ColorMood::ALL_DOTS.len() as f32 - 1.0) + mood_dot_r * 2.0;
        let mood_pill_rect = D2D_RECT_F {
            left: search_rect.right + 12.0 * ui_s,
            top: mood_cy - mood_pill_h * 0.5,
            right: search_rect.right + 12.0 * ui_s + mood_pill_w,
            bottom: mood_cy + mood_pill_h * 0.5,
        };
        let show_mood_dots = cfg.feature_color_mood && mood_pill_rect.right < wf - 20.0 * ui_s;
        // Clickable Multi-Monitor Target Pill (`All | M1 | M2`) sitting quietly left of seg_outer.
        let mon_pill_w = (54.0 * ui_s).clamp(42.0, 72.0 * dpi);
        let mon_pill_rect = D2D_RECT_F {
            left: seg_outer.left - 10.0 * ui_s - mon_pill_w,
            top: seg_outer.top,
            right: seg_outer.left - 10.0 * ui_s,
            bottom: seg_outer.bottom,
        };
        let show_mon_pill = mon_count > 1 && mon_pill_rect.left > day_rect.right + 12.0 * ui_s;

        // Clickable Wallhaven Page Pill (`‹ P1 ›`) sitting symmetrically left of search_rect (zero overlap!).
        let wh_pill_w = (96.0 * ui_s).clamp(76.0, 128.0 * dpi);
        let wh_pill_rect = D2D_RECT_F {
            left: search_rect.left - 12.0 * ui_s - wh_pill_w,
            top: mood_cy - mood_pill_h * 0.5,
            right: search_rect.left - 12.0 * ui_s,
            bottom: mood_cy + mood_pill_h * 0.5,
        };
        let wh_btn_w = (26.0 * ui_s).clamp(20.0, 34.0 * dpi);
        let wh_prev_rect = D2D_RECT_F {
            left: wh_pill_rect.left,
            top: wh_pill_rect.top,
            right: wh_pill_rect.left + wh_btn_w,
            bottom: wh_pill_rect.bottom,
        };
        let wh_next_rect = D2D_RECT_F {
            left: wh_pill_rect.right - wh_btn_w,
            top: wh_pill_rect.top,
            right: wh_pill_rect.right,
            bottom: wh_pill_rect.bottom,
        };
        let show_wh_page_pill = wh_pill_rect.left > 20.0 * ui_s;

        // Clickable Search Clear (`×`) button inside the right edge of search_rect.
        let search_clear_w = (28.0 * ui_s).clamp(22.0, 36.0 * dpi);
        let search_clear_rect = D2D_RECT_F {
            left: search_rect.right - search_clear_w - 4.0 * ui_s,
            top: search_rect.top + 3.0 * ui_s,
            right: search_rect.right - 4.0 * ui_s,
            bottom: search_rect.bottom - 3.0 * ui_s,
        };

        // Smooth critically damped sliding pill springs for the 3-way Source toggle (Local | Wallhaven | WE).
        let init_seg_r = match cfg.source_mode {
            SourceMode::Local => seg_local_rect,
            SourceMode::Wallhaven => seg_wh_rect,
            SourceMode::WallpaperEngine => seg_we_rect,
        };
        let mut seg_pill_left = Spring1D::new(init_seg_r.left, OMEGA_HOVER);
        let mut seg_pill_right = Spring1D::new(init_seg_r.right, OMEGA_HOVER);
        struct MoodDot {
            mood: ColorMood,
            x: f32,
            y: f32,
            rgb: (f32, f32, f32),
        }
        let mood_dot_centers: Vec<MoodDot> = ColorMood::ALL_DOTS
            .iter()
            .enumerate()
            .map(|(i, &(mood, _, rgb))| {
                let x = mood_pill_rect.left + mood_pad_x + mood_dot_r + i as f32 * mood_dot_gap;
                MoodDot { mood, x, y: mood_cy, rgb }
            })
            .collect();

        let bg_wake_dl = bg_wake.clone();
        let begin_online_download = move |id: String,
                                          url: String,
                                          folder: String,
                                          dl_rx: &mut Option<Receiver<DownloadMsg>>,
                                          dl_status: &mut Option<String>| {
            let (tx, rx) = mpsc::channel();
            *dl_rx = Some(rx);
            *dl_status = Some("Downloading wallpaper...".into());
            let wake_c = bg_wake_dl.clone();
            std::thread::spawn(move || {
                let res = download_to_folder_with_progress(&id, &url, &folder, |got, total| {
                    let _ = tx.send(DownloadMsg::Progress { downloaded: got, total });
                    if let Some(ref w) = wake_c {
                        w.signal();
                    }
                });
                match res {
                    Ok(path) => {
                        let _ = tx.send(DownloadMsg::Done(path));
                    }
                    Err(err) => {
                        let _ = tx.send(DownloadMsg::Failed(err));
                    }
                }
                if let Some(w) = wake_c {
                    w.signal();
                }
            });
        };

        let hit_test_slot = |slots: &[DrawnSlot], mx: f32, my: f32| -> Option<usize> {
            let mut best: Option<(usize, i32)> = None;
            for (i, s) in slots.iter().enumerate() {
                if s.pose.opacity < 0.06 {
                    continue;
                }
                let hw = s.pose.w * s.pose.scale * 0.5;
                let hh = s.pose.h * s.pose.scale * 0.5;
                let dx = mx - s.pose.x - (my - s.pose.y) * s.pose.skew_x;
                let dy = my - s.pose.y;
                if dx.abs() <= hw
                    && dy.abs() <= hh
                    && best.map(|(_, z)| s.pose.z >= z).unwrap_or(true)
                {
                    best = Some((i, s.pose.z));
                }
            }
            best.map(|(i, _)| i)
        };

        // Single dedicated predecode worker thread (prevents spawning overlapping 4K decode threads on scroll!)
        let (predecode_tx, predecode_rx) = mpsc::channel::<(u64, PathBuf)>();
        {
            let gen_ref = predecode_gen.clone();
            let slot_c = predecoded_new_slot.clone();
            std::thread::spawn(move || {
                let _com = ComGuard::new();
                let wic = WicDecoderSession::new();
                while let Ok((mut gen_id, mut path)) = predecode_rx.recv() {
                    // Coalesce rapid scroll bursts (~90 ms) so intermediate passed-by cards never allocate 15 MB 4K buffers.
                    while let Ok((ng, np)) = predecode_rx.recv_timeout(Duration::from_millis(90)) {
                        gen_id = ng;
                        path = np;
                    }
                    if gen_ref.load(Ordering::Acquire) != gen_id {
                        continue;
                    }
                    let img_opt = if let Some(ref session) = wic {
                        session.decode_file(&path, max_mon_w)
                    } else {
                        decode_image_file_wic(&path, max_mon_w)
                    };
                    if let Some(img) = img_opt {
                        if gen_ref.load(Ordering::Acquire) == gen_id {
                            if let Ok(mut guard) = slot_c.lock() {
                                *guard = Some(PredecodedTransition {
                                    new_path: path,
                                    new_img: Arc::new(img),
                                });
                            }
                        }
                    }
                }
            });
        }

        let start_predecode = |path: PathBuf,
                               last_path: &mut PathBuf,
                               gen_counter: &Arc<AtomicU64>,
                               _slot: &Arc<Mutex<Option<PredecodedTransition>>>| {
            if path == *last_path || path.as_os_str().is_empty() {
                return;
            }
            *last_path = path.clone();
            let gen_id = gen_counter.fetch_add(1, Ordering::AcqRel) + 1;
            let _ = predecode_tx.send((gen_id, path));
        };

        let mut device_lost = false;
        let mut cached_meta: Option<(String, IDWriteTextLayout)> = None;
        let mut last_evict_center: Option<usize> = None;
        let mut frames_rendered: u32 = 0;
        let mut was_idle_sleeping = false;
        let mut last_active_at = Instant::now();
        let mut last_presented_at: Option<Instant> = None;

        let request_close = |action: PendingClose,
                                 closing_since: &mut Option<Instant>,
                                 close_start_alpha: &mut f32,
                                 cur_vis_alpha: f32,
                                 pending_close: &mut Option<PendingClose>,
                                 last_path: &mut PathBuf| {
            if closing_since.is_some() {
                return;
            }
            if let PendingClose::ApplyLocal(ref p, _) = action {
                start_predecode(p.clone(), last_path, &predecode_gen, &predecoded_new_slot);
            }
            *closing_since = Some(Instant::now());
            *close_start_alpha = cur_vis_alpha.clamp(0.05, 1.0);
            *pending_close = Some(action);
        };

        while running {
            // Event-driven idle wait (0 polling wakeups/sec!) + low-latency waitable swapchain pacing.
            let woke_from_idle = if was_idle_sleeping {
                let now_sleep = Instant::now();
                let mut wait_ms = ms_until_next_clock_minute();
                if toast_until > now_sleep {
                    let toast_rem = toast_until
                        .saturating_duration_since(now_sleep)
                        .as_millis()
                        .clamp(16, 60_000) as u32;
                    wait_ms = wait_ms.min(toast_rem);
                }
                if let Some(ref wake) = bg_wake {
                    let handles = [wake.handle()];
                    let _ = MsgWaitForMultipleObjects(Some(&handles), false, wait_ms, QS_ALLINPUT);
                } else {
                    let _ = MsgWaitForMultipleObjects(None, false, wait_ms, QS_ALLINPUT);
                }
                if let Some(fw) = frame_waitable.0 {
                    // Drain any already-signaled waitable handle without blocking so DWM stays synced.
                    let _ = WaitForSingleObject(fw, 0);
                }
                was_idle_sleeping = false;
                if let Some(m) = measure.as_deref_mut() {
                    m.idle_wakeups += 1;
                }
                true
            } else {
                // Low-latency waitable swapchain + VBlank pacing for DirectComposition:
                // 1) Wait on frame_waitable first (strict <=1 frame GPU queue depth)
                // 2) DwmFlush locks cadence 1:1 to native refresh rate (180 Hz = 5.56 ms; avoids 1000 FPS spin)
                // 3) PeekMessageW immediately after captures the freshest input before rendering!
                if let Some(fw) = frame_waitable.0 {
                    let _ = WaitForSingleObject(fw, 16);
                }
                let _ = DwmFlush();
                false
            };
            let frame_cpu_start = Instant::now();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let mut bg_dirty = frames_rendered < 3;

            // Refresh clock header once per second.
            if last_clock_poll.elapsed() >= Duration::from_secs(1) {
                let next_clock = format_clock_header(cfg.language);
                if next_clock != clock_header {
                    clock_header = next_clock;
                    bg_dirty = true;
                }
                last_clock_poll = Instant::now();
            }

            // Upload sharp desktop wallpaper IMMEDIATELY when decoded (~12 ms -> smooth Open shrink!).
            if !sharp_backdrop_done {
                if let Ok((sharp_img, wp_path)) = sharp_rx.try_recv() {
                    sharp_backdrop_done = true;
                    if let Some(srv) = create_texture_srv(&dev, &sharp_img) {
                        sharp_backdrop = Some((
                            srv,
                            sharp_img.width,
                            sharp_img.height,
                            sharp_img.orig_width,
                            sharp_img.orig_height,
                        ));
                        bg_dirty = true;
                    }
                    active_desktop_wp_path = wp_path;
                }
            }

            // 1. Poll active Wallhaven full-image download progress / completion / errors.
            if let Some(ref rx) = download_rx {
                let mut finished = false;
                while let Ok(dmsg) = rx.try_recv() {
                    match dmsg {
                        DownloadMsg::Progress { downloaded, total } => {
                            let mb = downloaded as f64 / (1024.0 * 1024.0);
                            if let Some(tot) = total.filter(|&t| t > 0) {
                                let pct = ((downloaded as f64 / tot as f64) * 100.0).min(100.0);
                                let tot_mb = tot as f64 / (1024.0 * 1024.0);
                                download_status = Some(format!(
                                    "Downloading... {pct:.0}% ({mb:.1} / {tot_mb:.1} MB)"
                                ));
                            } else {
                                download_status = Some(format!("Downloading... {mb:.1} MB"));
                            }
                        }
                        DownloadMsg::Done(local_path) => {
                            download_status = None;
                            finished = true;
                            let unified_here =
                                cfg.target_monitor < 0 || Some(cfg.target_monitor as usize) == active_mon_idx;
                            if unified_here {
                                start_predecode(local_path.clone(), &mut last_predecoded_path, &predecode_gen, &predecoded_new_slot);
                                let hero_slot = drawn_slots.iter().find(|s| s.rel_step == 0);
                                let start_pose = hero_slot.map(|s| s.pose).unwrap_or_else(|| {
                                    compute_style_pose(cfg.picker_style, cfg.card_edges, 0.0, cx, cy, wf, stage_avail_h, dpi, radius_card)
                                });
                                let item_idx = hero_slot.map(|s| s.item_idx);
                                let resolved_tr = if cfg.transition == TransitionKind::Random {
                                    use rand::Rng;
                                    let mut rng = rand::thread_rng();
                                    TransitionKind::CONCRETE[rng.gen_range(0..TransitionKind::CONCRETE.len())]
                                } else {
                                    cfg.transition
                                };
                                let keep_hero_in_sides = !matches!(resolved_tr, TransitionKind::Expand | TransitionKind::Zoom);
                                let side_snapshots: Vec<(usize, CardPose, f32)> = drawn_slots
                                    .iter()
                                    .filter(|s| keep_hero_in_sides || Some(s.item_idx) != item_idx)
                                    .map(|s| (s.item_idx, s.pose, s.offset))
                                    .collect();
                                let tr_dur = if cfg.reduce_motion {
                                    REDUCE_MOTION_DURATION_SECS
                                } else if resolved_tr == TransitionKind::Expand {
                                    EXPAND_DURATION_SECS
                                } else {
                                    cfg.duration_secs.clamp(0.25, 2.0)
                                };
                                let card_origin = CardOriginSpec {
                                    center_uv: [
                                        sub_origin_uv[0] + (start_pose.x / wf) * sub_size_uv[0],
                                        sub_origin_uv[1] + (start_pose.y / hf) * sub_size_uv[1],
                                    ],
                                    half_uv: [
                                        (start_pose.w * start_pose.scale * 0.5) / mon_w_f,
                                        (start_pose.h * start_pose.scale * 0.5) / mon_h_f,
                                    ],
                                    skew_x: start_pose.skew_x,
                                    rot_rad: start_pose.rot.to_radians(),
                                    rad_uv: start_pose.corner_rad / mon_h_f,
                                };
                                expand_state = Some(ExpandState {
                                    phase: if cfg.reduce_motion { ExpandPhase::WaitDesktop } else { ExpandPhase::Growing },
                                    item_idx,
                                    path: local_path,
                                    target_monitor_override: None,
                                    transition: resolved_tr,
                                    duration_secs: tr_dur,
                                    card_origin,
                                    start_pose,
                                    started_at: Instant::now(),
                                    progress_t: if cfg.reduce_motion { 1.0 } else { 0.0 },
                                    reverse_spring: Spring1D::new(0.0, OMEGA_OPEN),
                                    wait_started: if cfg.reduce_motion { Some(Instant::now()) } else { None },
                                    soft_return_start: None,
                                    full_srv: None,
                                    full_img_arc: None,
                                    handoff_spawned: false,
                                    reveal_new: Arc::new(AtomicBool::new(cfg.reduce_motion)),
                                    desktop_ready: None,
                                    side_snapshots,
                                    we_live_reveal_ms: None,
                                });
                            } else {
                                request_close(
                                    PendingClose::ApplyLocal(local_path, None),
                                    &mut closing_since,
                                    &mut close_start_alpha,
                                    cur_vis_alpha,
                                    &mut pending_close,
                                    &mut last_predecoded_path,
                                );
                            }
                        }
                        DownloadMsg::Failed(err) => {
                            download_status = None;
                            toast_text = format!("Download failed: {err}");
                            toast_until = Instant::now() + Duration::from_secs(4);
                            finished = true;
                        }
                    }
                }
                if finished {
                    download_rx = None;
                }
            }

            // 2. Poll source index & Wallhaven streaming messages.
            while let Ok(smsg) = src_rx.try_recv() {
                match smsg {
                    SourceMsg::LocalPaths {
                        gen_id,
                        paths,
                        live_wp,
                        we_running,
                        matched_path,
                    } if gen_id == active_gen => {
                        we_running_on_open = we_running;
                        if active_desktop_wp_path.is_none() {
                            active_desktop_wp_path = live_wp;
                        }
                        all_items.clear();
                        all_items.reserve(paths.len());
                        for path in paths {
                            let name = path
                                .file_stem()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned();
                            let name_lower = name.to_lowercase();
                            all_items.push(PickerItem {
                                name,
                                name_lower,
                                full_path: path,
                                is_online: false,
                                is_we: false,
                                we_id: String::new(),
                                we_project_json: PathBuf::new(),
                                we_badge: "",
                                wh_id: String::new(),
                                wh_full_url: String::new(),
                                resolution_label: String::new(),
                                img_w: 16,
                                img_h: 9,
                                accent: preset_accent,
                                srv: None,
                                thumb_state: ThumbState::Unloaded,
                                hd_state: HdState::Idle,
                                hover_spring: Spring1D::new(0.0, OMEGA_HOVER),
                            });
                        }
                        rebuild_filter(&all_items, cfg, favorites_only, active_mood, &search_query, active_collection.as_deref(), &mut filtered_indices);
                        load_state = if all_items.is_empty() {
                            LoadState::Empty
                        } else {
                            LoadState::Ready
                        };
                        let matched_pos = matched_path.as_ref().and_then(|mp| {
                            let mp_str = mp.to_string_lossy();
                            filtered_indices.iter().position(|&idx| {
                                all_items[idx]
                                    .full_path
                                    .to_string_lossy()
                                    .eq_ignore_ascii_case(&mp_str)
                            })
                        });
                        if let Some(pos) = matched_pos {
                            scroll_spring.snap(pos as f32);
                            open_focused_current_wp = !we_running;
                            if open_focused_current_wp && !backdrop_worker_started {
                                backdrop_worker_started = true;
                                spawn_backdrop_worker(
                                    sharp_tx.clone(),
                                    predecoded_old_slot.clone(),
                                );
                            }
                        } else {
                            open_focused_current_wp = false;
                        }
                        if !filtered_indices.is_empty() {
                            let ci = wrap_mod(scroll_spring.target.round() as i32, filtered_indices.len());
                            let p = all_items[filtered_indices[ci]].full_path.clone();
                            start_predecode(p, &mut last_predecoded_path, &predecode_gen, &predecoded_new_slot);
                        }
                        bg_dirty = true;
                    }
                    SourceMsg::WeEntries {
                        gen_id,
                        exe,
                        entries,
                        active_we_id,
                    } if gen_id == active_gen => {
                        we_exe_detected = Some(exe);
                        all_items.clear();
                        all_items.reserve(entries.len());
                        for e in entries {
                            let name_lower = e.title.to_lowercase();
                            let has_preview = e.preview_path.is_some();
                            all_items.push(PickerItem {
                                name: e.title,
                                name_lower,
                                full_path: e.preview_path.unwrap_or_default(),
                                is_online: false,
                                is_we: true,
                                we_id: e.id,
                                we_project_json: e.project_json,
                                we_badge: e.wall_type.badge(),
                                wh_id: String::new(),
                                wh_full_url: String::new(),
                                resolution_label: e.wall_type.badge().to_string(),
                                img_w: 16,
                                img_h: 9,
                                accent: preset_accent,
                                srv: None,
                                thumb_state: if has_preview {
                                    ThumbState::Unloaded
                                } else {
                                    ThumbState::Failed
                                },
                                hd_state: HdState::Idle,
                                hover_spring: Spring1D::new(0.0, OMEGA_HOVER),
                            });
                        }
                        rebuild_filter(&all_items, cfg, favorites_only, active_mood, &search_query, active_collection.as_deref(), &mut filtered_indices);
                        load_state = if all_items.is_empty() {
                            LoadState::Empty
                        } else {
                            LoadState::Ready
                        };
                        let matched_we = find_matching_we_item(
                            &all_items,
                            &filtered_indices,
                            active_we_id.as_deref(),
                            &cfg.last_we_wallpaper,
                        );
                        if let Some(pos) = matched_we {
                            scroll_spring.snap(pos as f32);
                        }
                        open_focused_current_wp = false;
                        bg_dirty = true;
                    }
                    SourceMsg::WallhavenEntries { gen_id, page, entries } if gen_id == active_gen => {
                        wh_page = page;
                        all_items.clear();
                        all_items.reserve(entries.len());
                        for e in entries {
                            let name = format!("wallhaven-{}", e.id);
                            let name_lower = name.to_lowercase();
                            all_items.push(PickerItem {
                                name,
                                name_lower,
                                full_path: PathBuf::new(),
                                is_online: true,
                                is_we: false,
                                we_id: String::new(),
                                we_project_json: PathBuf::new(),
                                we_badge: "",
                                wh_id: e.id,
                                wh_full_url: e.full_url,
                                resolution_label: e.resolution,
                                img_w: 16,
                                img_h: 9,
                                accent: preset_accent,
                                srv: None,
                                thumb_state: ThumbState::Queued,
                                hd_state: HdState::Idle,
                                hover_spring: Spring1D::new(0.0, OMEGA_HOVER),
                            });
                        }
                        rebuild_filter(&all_items, cfg, favorites_only, active_mood, &search_query, active_collection.as_deref(), &mut filtered_indices);
                        load_state = if all_items.is_empty() {
                            LoadState::Empty
                        } else {
                            LoadState::Ready
                        };
                        open_focused_current_wp = false;
                        bg_dirty = true;
                    }
                    SourceMsg::WallhavenThumb { gen_id, index, img, accent } if gen_id == active_gen => {
                        if let Some(item) = all_items.get_mut(index) {
                            // Never downgrade an item that already received its crisp 1280px HD preview!
                            if item.hd_state != HdState::Loaded {
                                if let Some(srv) = create_texture_srv(&dev, &img) {
                                    item.img_w = img.width;
                                    item.img_h = img.height;
                                    item.accent = accent;
                                    item.srv = Some(srv);
                                    item.thumb_state = ThumbState::Loaded;
                                    if active_mood != ColorMood::All
                                        && classify_color_mood(accent) == active_mood
                                    {
                                        rebuild_filter(&all_items, cfg, favorites_only, active_mood, &search_query, active_collection.as_deref(), &mut filtered_indices);
                                    }
                                    bg_dirty = true;
                                } else {
                                    item.thumb_state = ThumbState::Failed;
                                }
                            }
                        }
                    }
                    SourceMsg::Error { gen_id, message, missing_folder } if gen_id == active_gen => {
                        all_items.clear();
                        filtered_indices.clear();
                        load_state = LoadState::Error { message, missing_folder };
                        bg_dirty = true;
                    }
                    _ => {}
                }
            }

            // 3. Stream decoded local thumbnails smoothly (up to 2 GPU uploads within 1.5 ms budget ->
            //    2x faster card pop-in on rapid scrolling while preserving 0 dropped frames at 180 Hz!).
            let upload_start = Instant::now();
            let mut uploaded_this_frame = 0usize;
            while uploaded_this_frame < 2 && upload_start.elapsed() < Duration::from_micros(1500) {
                let Ok(res) = thumb_res_rx.try_recv() else { break; };
                if res.gen_id == active_gen {
                    if let Some(item) = all_items.get_mut(res.item_idx) {
                        if let Some((img, accent)) = res.decoded {
                            if let Some(srv) = create_texture_srv(&dev, &img) {
                                item.img_w = img.width;
                                item.img_h = img.height;
                                if img.orig_width > 0 && img.orig_height > 0 && !item.is_we {
                                    item.resolution_label =
                                        format!("{} × {}", img.orig_width, img.orig_height);
                                }
                                item.accent = accent;
                                item.srv = Some(srv);
                                item.thumb_state = ThumbState::Loaded;
                                let color_search_active = cfg.feature_color_search
                                    && parse_color_search_query(&search_query).is_some();
                                if color_search_active
                                    || (active_mood != ColorMood::All
                                        && classify_color_mood(accent) == active_mood)
                                {
                                    rebuild_filter(&all_items, cfg, favorites_only, active_mood, &search_query, active_collection.as_deref(), &mut filtered_indices);
                                }
                                bg_dirty = true;
                                uploaded_this_frame += 1;
                            } else {
                                item.thumb_state = ThumbState::Failed;
                            }
                        } else {
                            item.thumb_state = ThumbState::Failed;
                        }
                    }
                }
            }

            // 3b. Hot-swap upgraded crisp 1280px HD Wallhaven wheel previews (1 GPU upload/frame budget).
            if upload_start.elapsed() < Duration::from_micros(1500) {
                if let Some((_, ref wh_hd_rx)) = wh_hd_workers {
                if let Ok(res) = wh_hd_rx.try_recv() {
                    if res.gen_id == active_gen {
                        if let Some(item) = all_items.get_mut(res.item_idx) {
                            if let Some((img, accent)) = res.decoded {
                                if let Some(srv) = create_texture_srv(&dev, &img) {
                                    item.img_w = img.width;
                                    item.img_h = img.height;
                                    item.accent = accent;
                                    item.srv = Some(srv);
                                    item.thumb_state = ThumbState::Loaded;
                                    item.hd_state = HdState::Loaded;
                                    if active_mood != ColorMood::All
                                        && classify_color_mood(accent) == active_mood
                                    {
                                        rebuild_filter(&all_items, cfg, favorites_only, active_mood, &search_query, active_collection.as_deref(), &mut filtered_indices);
                                    }
                                    bg_dirty = true;
                                } else {
                                    item.hd_state = HdState::Failed;
                                }
                            } else {
                                item.hd_state = HdState::Failed;
                            }
                        }
                    }
                }
                }
            }

            // 4. Center-priority windowed on-demand local thumbnail scheduling + O(1)-cadence VRAM eviction.
            let mut thumbs_pending = matches!(load_state, LoadState::Loading)
                || (backdrop_worker_started && !sharp_backdrop_done);
            if cfg.source_mode == SourceMode::Wallhaven && !filtered_indices.is_empty() {
                let (ref wh_hd_queue, _) = *wh_hd_workers.get_or_insert_with(|| {
                    spawn_wallhaven_hd_workers(source_gen.clone(), bg_wake.clone())
                });
                let count = filtered_indices.len();
                let center = wrap_mod(scroll_spring.target.round() as i32, count);
                wh_hd_queue.update_center(center, count);
                let center_item_idx = filtered_indices[center];
                let settled_ms = if last_focus_idx == Some(center_item_idx) {
                    focus_changed_at.elapsed().as_millis()
                } else {
                    0
                };
                let hd_radius = 2usize.min(count / 2);
                for step in 0..=hd_radius {
                    let offsets: &[i32] = if step == 0 {
                        &[0]
                    } else {
                        &[step as i32, -(step as i32)]
                    };
                    let min_settle_ms = if step == 0 { 40 } else { 90 };
                    for &d in offsets {
                        let fi = wrap_mod(center as i32 + d, count);
                        let item_idx = filtered_indices[fi];
                        let item = &mut all_items[item_idx];
                        if item.thumb_state == ThumbState::Queued {
                            thumbs_pending = true;
                        }
                        match item.hd_state {
                            HdState::Idle => {
                                if settled_ms >= min_settle_ms && !item.wh_full_url.is_empty() {
                                    item.hd_state = HdState::Queued;
                                    wh_hd_queue.push(WhHdJob {
                                        gen_id: active_gen,
                                        item_idx,
                                        filter_pos: fi,
                                        wh_id: item.wh_id.clone(),
                                        full_url: item.wh_full_url.clone(),
                                        download_folder: cfg.wallhaven_download_folder.clone(),
                                    });
                                    thumbs_pending = true;
                                } else if settled_ms < min_settle_ms {
                                    thumbs_pending = true;
                                }
                            }
                            HdState::Queued => {
                                thumbs_pending = true;
                            }
                            HdState::Loaded | HdState::Failed => {}
                        }
                    }
                }
            }
            if matches!(cfg.source_mode, SourceMode::Local | SourceMode::WallpaperEngine)
                && !filtered_indices.is_empty()
            {
                let count = filtered_indices.len();
                let center = wrap_mod(scroll_spring.target.round() as i32, count);
                thumb_queue.update_center(center, count);
                let window_radius = 8usize.min(count / 2 + 1);
                let mut queued_this_frame = 0usize;
                for step in 0..=window_radius {
                    let offsets: &[i32] = if step == 0 {
                        &[0]
                    } else {
                        &[step as i32, -(step as i32)]
                    };
                    for &d in offsets {
                        let fi = wrap_mod(center as i32 + d, count);
                        let item_idx = filtered_indices[fi];
                        match all_items[item_idx].thumb_state {
                            ThumbState::Unloaded => {
                                thumbs_pending = true;
                                if queued_this_frame < 6 {
                                    all_items[item_idx].thumb_state = ThumbState::Queued;
                                    thumb_queue.push(LocalThumbJob {
                                        gen_id: active_gen,
                                        item_idx,
                                        filter_pos: fi,
                                        path: all_items[item_idx].full_path.clone(),
                                        max_w: 560,
                                    });
                                    queued_this_frame += 1;
                                }
                            }
                            ThumbState::Queued => {
                                thumbs_pending = true;
                            }
                            ThumbState::Loaded | ThumbState::Failed => {}
                        }
                    }
                }

                // Release `sharp_backdrop` GPU texture once the open zoom-out finishes and center card is uploaded.
                if sharp_backdrop.is_some()
                    && open_spring.pos >= 0.99
                    && !matches!(load_state, LoadState::Loading)
                    && all_items[filtered_indices[center]].srv.is_some()
                {
                    sharp_backdrop = None;
                }

                // Only run eviction when scroll center shifts >= 3 cards (keeps GPU/driver commit tight without scanning every frame).
                let should_evict = count > 28
                    && last_evict_center
                        .map(|prev| circular_dist(prev, center, count) >= 3)
                        .unwrap_or(true);
                if should_evict {
                    last_evict_center = Some(center);
                    for (pos, &item_idx) in filtered_indices.iter().enumerate() {
                        if all_items[item_idx].srv.is_some()
                            && circular_dist(pos, center, count) > 14
                        {
                            all_items[item_idx].srv = None;
                            all_items[item_idx].thumb_state = ThumbState::Unloaded;
                        }
                    }
                }
            }

            // 5. Predictive 1-slot pre-decode of currently focused local wallpaper.
            if !filtered_indices.is_empty() && closing_since.is_none() {
                let ci = wrap_mod(scroll_spring.target.round() as i32, filtered_indices.len());
                let cur_item_idx = filtered_indices[ci];
                if last_focus_idx != Some(cur_item_idx) {
                    if last_focus_idx.is_some()
                        && cfg.ui_sounds
                        && last_tick_sound_at.elapsed() >= Duration::from_millis(48)
                    {
                        play_ui_sound(true, UiSound::Tick);
                        last_tick_sound_at = Instant::now();
                    }
                    last_focus_idx = Some(cur_item_idx);
                    focus_changed_at = Instant::now();
                } else if focus_changed_at.elapsed() >= Duration::from_millis(35) {
                    let item = &all_items[cur_item_idx];
                    if !item.is_online && !item.full_path.as_os_str().is_empty() {
                        start_predecode(
                            item.full_path.clone(),
                            &mut last_predecoded_path,
                            &predecode_gen,
                            &predecoded_new_slot,
                        );
                    }
                }
            }

            // Helper closure for switching source or triggering local / Wallpaper Engine apply cleanly.
            struct WeApplyReq {
                project_json: PathBuf,
                preview: Option<PathBuf>,
                item_idx: Option<usize>,
                mon_override: Option<i32>,
            }
            let mut switch_source_to: Option<SourceMode> = None;
            let mut pending_palette_cmd: Option<PaletteCommandId> = None;
            let mut trigger_apply_local: Option<(PathBuf, Option<usize>, Option<i32>)> = None;
            let mut trigger_apply_we: Option<WeApplyReq> = None;

            let events: Vec<PickerEvent> = {
                let mut q = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
                std::mem::take(&mut *q)
            };
            let had_events = !events.is_empty();
            for ev in events {
                if closing_since.is_some() {
                    // Mid-flight dismiss interruptibility: scrolling or pressing any non-Esc key
                    // during a Dismiss fade retargets smoothly back to open from live alpha!
                    let can_reopen = matches!(pending_close, Some(PendingClose::Dismiss))
                        && match ev {
                            PickerEvent::Wheel(_) => true,
                            PickerEvent::KeyDown(vk, _, _, _) => vk != 0x1B,
                            _ => false,
                        };
                    if can_reopen {
                        closing_since = None;
                        pending_close = None;
                        reverse_open_on_close = false;
                        open_spring.pos = cur_vis_alpha.clamp(0.05, 1.0);
                        open_spring.vel = 0.0;
                        open_spring.omega = OMEGA_OPEN;
                        open_spring.set_target(1.0);
                        dismiss_spring.snap(1.0);
                    } else {
                        continue;
                    }
                }
                // Any real user input interrupts a Surprise spin from its live position.
                if surprise_spinning
                    && matches!(
                        ev,
                        PickerEvent::KeyDown(..) | PickerEvent::Wheel(_) | PickerEvent::MouseDown(..)
                    )
                {
                    surprise_spinning = false;
                    scroll_spring.omega = OMEGA_SCROLL;
                    scroll_spring.set_target(scroll_spring.pos.round());
                }
                // 100% non-blocking mid-flight interruptibility during ANY phase of an active card
                // transition (`Growing`, `WaitDesktop`, or `SoftReturn`): rapid switching NEVER locks out!
                if let Some(ref mut exp) = expand_state {
                    let smooth_rev = exp.phase == ExpandPhase::Growing && exp.progress_t < 0.48;
                    let mut instant_abort_to_carousel = false;
                    match ev {
                        PickerEvent::CloseRequested => {
                            // User pressed Alt+W while transitioning: abort preview cleanly and immediately
                            // restore the interactive carousel instead of freezing or closing!
                            abort_expand_preview_to_old();
                            instant_abort_to_carousel = true;
                        }
                        PickerEvent::KeyDown(vk, _, _, _) => match vk {
                            0x1B => {
                                abort_expand_preview_to_old();
                                if smooth_rev {
                                    let cur_b = expand_bezier(exp.progress_t);
                                    exp.phase = ExpandPhase::Reversing;
                                    exp.reverse_spring = Spring1D::new(cur_b, OMEGA_OPEN);
                                    exp.reverse_spring.set_target(0.0);
                                } else {
                                    instant_abort_to_carousel = true;
                                }
                            }
                            0x27 | 0x28 | 0x44 => {
                                abort_expand_preview_to_old();
                                if smooth_rev {
                                    let cur_b = expand_bezier(exp.progress_t);
                                    exp.phase = ExpandPhase::Reversing;
                                    exp.reverse_spring = Spring1D::new(cur_b, OMEGA_OPEN);
                                    exp.reverse_spring.set_target(0.0);
                                } else {
                                    instant_abort_to_carousel = true;
                                }
                                if !filtered_indices.is_empty() {
                                    scroll_spring.set_target(scroll_spring.target.round() + 1.0);
                                }
                            }
                            0x25 | 0x26 | 0x41 => {
                                abort_expand_preview_to_old();
                                if smooth_rev {
                                    let cur_b = expand_bezier(exp.progress_t);
                                    exp.phase = ExpandPhase::Reversing;
                                    exp.reverse_spring = Spring1D::new(cur_b, OMEGA_OPEN);
                                    exp.reverse_spring.set_target(0.0);
                                } else {
                                    instant_abort_to_carousel = true;
                                }
                                if !filtered_indices.is_empty() {
                                    scroll_spring.set_target(scroll_spring.target.round() - 1.0);
                                }
                            }
                            _ => {}
                        },
                        PickerEvent::Wheel(delta) => {
                            abort_expand_preview_to_old();
                            if smooth_rev {
                                let cur_b = expand_bezier(exp.progress_t);
                                exp.phase = ExpandPhase::Reversing;
                                exp.reverse_spring = Spring1D::new(cur_b, OMEGA_OPEN);
                                exp.reverse_spring.set_target(0.0);
                            } else {
                                instant_abort_to_carousel = true;
                            }
                            if !filtered_indices.is_empty() {
                                let notches = -(delta as f32 / 120.0);
                                scroll_spring.set_target((scroll_spring.target + notches).round());
                            }
                        }
                        PickerEvent::MouseDown(_, _) => {
                            abort_expand_preview_to_old();
                            if smooth_rev {
                                let cur_b = expand_bezier(exp.progress_t);
                                exp.phase = ExpandPhase::Reversing;
                                exp.reverse_spring = Spring1D::new(cur_b, OMEGA_OPEN);
                                exp.reverse_spring.set_target(0.0);
                            } else {
                                instant_abort_to_carousel = true;
                            }
                        }
                        _ => {}
                    }
                    if instant_abort_to_carousel {
                        expand_state = None;
                        closing_since = None;
                        open_spring.set_target(1.0);
                        dismiss_spring.snap(1.0);
                        bg_dirty = true;
                    }
                    continue;
                }
                match ev {
                    PickerEvent::LostFocus | PickerEvent::CloseRequested => {
                        if !cfg.reduce_motion && open_spring.pos < 0.85 {
                            reverse_open_on_close = true;
                            open_spring.omega = OMEGA_CLOSE;
                            open_spring.set_target(0.0);
                        } else {
                            dismiss_spring.pos = cur_vis_alpha.clamp(0.05, 1.0);
                            dismiss_spring.vel = 0.0;
                            dismiss_spring.set_target(0.0);
                        }
                        request_close(
                            PendingClose::Dismiss,
                            &mut closing_since,
                            &mut close_start_alpha,
                            cur_vis_alpha,
                            &mut pending_close,
                            &mut last_predecoded_path,
                        );
                    }
                    PickerEvent::MouseMove(mx, my) => {
                        mouse_x = mx;
                        mouse_y = my;
                        if drag_active && !filtered_indices.is_empty() {
                            let dx = mx - drag_last_x;
                            if (mx - drag_start_x).abs() > 7.0 {
                                drag_moved = true;
                            }
                            if drag_moved {
                                let move_dt = drag_last_time.elapsed().as_secs_f32().clamp(0.002, 0.08);
                                drag_last_time = Instant::now();
                                let delta_idx = -dx / (175.0 * dpi);
                                scroll_spring.pos += delta_idx;
                                scroll_spring.target = scroll_spring.pos;
                                let inst_vel = (delta_idx / move_dt).clamp(-26.0, 26.0);
                                drag_vel_ema = drag_vel_ema * 0.55 + inst_vel * 0.45;
                                scroll_spring.vel = drag_vel_ema;
                            }
                            drag_last_x = mx;
                        }
                    }
                    PickerEvent::MouseDown(mx, my) => {
                        mouse_x = mx;
                        mouse_y = my;
                        if !rect_contains(search_rect, mx, my)
                            && !rect_contains(seg_outer, mx, my)
                            && !(show_mood_dots && rect_contains(mood_pill_rect, mx, my))
                            && state_btn_hit.map(|(r, _)| !rect_contains(r, mx, my)).unwrap_or(true)
                        {
                            drag_active = true;
                            drag_moved = false;
                            drag_start_x = mx;
                            drag_last_x = mx;
                            drag_last_time = Instant::now();
                            drag_vel_ema = 0.0;
                        }
                    }
                    PickerEvent::MouseUp(mx, my) => {
                        let was_drag = drag_moved;
                        drag_active = false;
                        drag_moved = false;
                        if was_drag {
                            if drag_last_time.elapsed().as_millis() > 90 || cfg.reduce_motion {
                                drag_vel_ema = 0.0;
                            }
                            let proj = if drag_vel_ema.abs() > 0.75 {
                                project_momentum_target(scroll_spring.pos, drag_vel_ema, MOMENTUM_DECAY_LAMBDA).round()
                            } else {
                                scroll_spring.pos.round()
                            };
                            scroll_spring.vel = drag_vel_ema.clamp(-24.0, 24.0);
                            scroll_spring.set_target(proj);
                        } else if cmd_palette_open {
                            if let Some((_, cmd_id)) = cmd_palette_hits
                                .iter()
                                .find(|(r, _)| rect_contains(*r, mx, my))
                                .copied()
                            {
                                cmd_palette_open = false;
                                cmd_palette_query.clear();
                                pending_palette_cmd = Some(cmd_id);
                                bg_dirty = true;
                            } else if !rect_contains(cmd_palette_panel_rect, mx, my) {
                                cmd_palette_open = false;
                                cmd_palette_query.clear();
                                bg_dirty = true;
                            }
                        } else if full_preview.is_active() {
                            if rect_contains(full_preview_restore_rect, mx, my) {
                                full_preview.on_escape();
                                if cfg.reduce_motion {
                                    peek_spring.snap(0.0);
                                } else {
                                    peek_spring.set_target(0.0);
                                }
                                bg_dirty = true;
                            } else if rect_contains(full_preview_apply_rect, mx, my)
                                || !filtered_indices.is_empty()
                            {
                                let target_pair = match &full_preview {
                                    FullPreviewState::Previewing { item_idx, path } => {
                                        Some((*item_idx, path.clone()))
                                    }
                                    FullPreviewState::Inactive => None,
                                };
                                full_preview = FullPreviewState::Inactive;
                                if let Some((idx, path)) = target_pair {
                                    trigger_apply_local = Some((path, Some(idx), None));
                                }
                            }
                        } else if intro_step > 0 && rect_contains(intro_next_rect, mx, my) {
                            if intro_step < FIRST_RUN_GUIDE_STEPS {
                                intro_step += 1;
                            } else {
                                intro_step = 0;
                                cfg.intro_seen = true;
                                queue_cfg_save(cfg, baseline_cfg);
                            }
                        } else if intro_step > 0 && rect_contains(intro_skip_rect, mx, my) {
                            intro_step = 0;
                            cfg.intro_seen = true;
                            queue_cfg_save(cfg, baseline_cfg);
                        } else if show_mon_pill && rect_contains(mon_pill_rect, mx, my) {
                            is_searching = false;
                            if cfg.source_mode == SourceMode::WallpaperEngine
                                && cfg.we_monitor_mode != WeMonitorMode::FollowGlobal
                            {
                                cfg.we_monitor_mode = match cfg.we_monitor_mode {
                                    WeMonitorMode::All => WeMonitorMode::ActiveMonitor,
                                    WeMonitorMode::ActiveMonitor => WeMonitorMode::PrimaryOnly,
                                    WeMonitorMode::PrimaryOnly => WeMonitorMode::FollowGlobal,
                                    WeMonitorMode::FollowGlobal => WeMonitorMode::All,
                                };
                                queue_cfg_save(cfg, baseline_cfg);
                                toast_text = format!(
                                    "WE · {}",
                                    we_monitor_mode_label(cfg.language, cfg.we_monitor_mode)
                                );
                                toast_until = Instant::now() + Duration::from_millis(1200);
                            } else {
                                let next = if cfg.target_monitor < 0 {
                                    0
                                } else if (cfg.target_monitor + 1) as usize >= mon_count {
                                    -1
                                } else {
                                    cfg.target_monitor + 1
                                };
                                cfg.target_monitor = next;
                                queue_cfg_save(cfg, baseline_cfg);
                                toast_text = if next < 0 {
                                    format!(
                                        "{} · {} ({mon_count})",
                                        tr(cfg.language, "Target", "الهدف"),
                                        tr(cfg.language, "All Monitors", "كل الشاشات")
                                    )
                                } else {
                                    format!(
                                        "{} · {} {}",
                                        tr(cfg.language, "Target", "الهدف"),
                                        tr(cfg.language, "Monitor", "الشاشة"),
                                        next + 1
                                    )
                                };
                                toast_until = Instant::now() + Duration::from_millis(1100);
                            }
                        } else if !search_query.is_empty() && rect_contains(search_clear_rect, mx, my) {
                            search_query.clear();
                            is_searching = false;
                            if matches!(cfg.source_mode, SourceMode::Local | SourceMode::WallpaperEngine) {
                                rebuild_filter(&all_items, cfg, favorites_only, active_mood, "", active_collection.as_deref(), &mut filtered_indices);
                                scroll_spring.snap(0.0);
                            }
                            bg_dirty = true;
                        } else if rect_contains(search_rect, mx, my) {
                            is_searching = true;
                        } else if cfg.source_mode == SourceMode::Wallhaven
                            && show_wh_page_pill
                            && rect_contains(wh_prev_rect, mx, my)
                        {
                            is_searching = false;
                            if wh_page > 1 {
                                wh_page -= 1;
                                all_items.clear();
                                filtered_indices.clear();
                                scroll_spring.snap(0.0);
                                load_state = LoadState::Loading;
                                active_gen = start_source_load(cfg, None, wh_page, &source_gen, &src_tx);
                                toast_text = format!("Wallhaven · Page {wh_page}");
                                toast_until = Instant::now() + Duration::from_millis(1100);
                            }
                        } else if cfg.source_mode == SourceMode::Wallhaven
                            && show_wh_page_pill
                            && rect_contains(wh_next_rect, mx, my)
                        {
                            is_searching = false;
                            wh_page = wh_page.saturating_add(1);
                            all_items.clear();
                            filtered_indices.clear();
                            scroll_spring.snap(0.0);
                            load_state = LoadState::Loading;
                            active_gen = start_source_load(cfg, None, wh_page, &source_gen, &src_tx);
                            toast_text = format!("Wallhaven · Page {wh_page}");
                            toast_until = Instant::now() + Duration::from_millis(1100);
                        } else if show_mood_dots && rect_contains(mood_pill_rect, mx, my) {
                            is_searching = false;
                            if let Some(dot) = mood_dot_centers.iter().min_by(|a, b| {
                                (a.x - mx).abs().total_cmp(&(b.x - mx).abs())
                            }) {
                                active_mood = if active_mood == dot.mood {
                                    ColorMood::All
                                } else {
                                    dot.mood
                                };
                                rebuild_filter(&all_items, cfg, favorites_only, active_mood, &search_query, active_collection.as_deref(), &mut filtered_indices);
                                scroll_spring.snap(0.0);
                                toast_text = format!("Mood · {}", active_mood.name());
                                toast_until = Instant::now() + Duration::from_millis(1100);
                            }
                        } else if folders_open {
                            if let Some((_, folder_path)) = folder_row_hits
                                .iter()
                                .find(|(r, _)| rect_contains(*r, mx, my))
                                .cloned()
                            {
                                folders_open = false;
                                if !cfg.wallpaper_folder.eq_ignore_ascii_case(&folder_path) {
                                    cfg.wallpaper_folder = folder_path.clone();
                                    cfg.remember_folder(&folder_path);
                                    queue_cfg_save(cfg, baseline_cfg);
                                    all_items.clear();
                                    filtered_indices.clear();
                                    scroll_spring.snap(0.0);
                                    load_state = LoadState::Loading;
                                    active_gen = start_source_load(cfg, None, wh_page, &source_gen, &src_tx);
                                    let short = std::path::Path::new(&folder_path)
                                        .file_name()
                                        .map(|s| s.to_string_lossy().into_owned())
                                        .unwrap_or(folder_path);
                                    toast_text = format!("Folder · {short}");
                                    toast_until = Instant::now() + Duration::from_millis(1200);
                                }
                            } else {
                                folders_open = false;
                            }
                        } else if rect_contains(seg_local_rect, mx, my) {
                            is_searching = false;
                            if cfg.source_mode != SourceMode::Local {
                                switch_source_to = Some(SourceMode::Local);
                            }
                        } else if rect_contains(seg_wh_rect, mx, my) {
                            is_searching = false;
                            if cfg.source_mode != SourceMode::Wallhaven {
                                switch_source_to = Some(SourceMode::Wallhaven);
                            }
                        } else if rect_contains(seg_we_rect, mx, my) {
                            is_searching = false;
                            if cfg.source_mode != SourceMode::WallpaperEngine {
                                switch_source_to = Some(SourceMode::WallpaperEngine);
                            }
                        } else if let Some((btn_r, act)) = state_btn_hit {
                            if rect_contains(btn_r, mx, my) {
                                match act {
                                    StateAction::OpenSettings => {
                                        dismiss_spring.pos = cur_vis_alpha.clamp(0.05, 1.0);
                                        dismiss_spring.vel = 0.0;
                                        dismiss_spring.set_target(0.0);
                                        request_close(
                                            PendingClose::OpenSettings,
                                            &mut closing_since,
                                            &mut close_start_alpha,
                                            cur_vis_alpha,
                                            &mut pending_close,
                                            &mut last_predecoded_path,
                                        );
                                    }
                                    StateAction::Retry => {
                                        load_state = LoadState::Loading;
                                        active_gen = start_source_load(cfg, None, wh_page, &source_gen, &src_tx);
                                    }
                                    StateAction::ClearSearch => {
                                        is_searching = false;
                                        search_query.clear();
                                        rebuild_filter(&all_items, cfg, favorites_only, active_mood, "", active_collection.as_deref(), &mut filtered_indices);
                                    }
                                    StateAction::ClearFavorites => {
                                        favorites_only = false;
                                        rebuild_filter(&all_items, cfg, false, active_mood, &search_query, active_collection.as_deref(), &mut filtered_indices);
                                    }
                                    StateAction::ClearMood => {
                                        active_mood = ColorMood::All;
                                        rebuild_filter(&all_items, cfg, favorites_only, ColorMood::All, &search_query, active_collection.as_deref(), &mut filtered_indices);
                                    }
                                    StateAction::SwitchSource => {
                                        switch_source_to = Some(cfg.source_mode.next());
                                    }
                                }
                            } else if download_rx.is_none() {
                                if !cfg.reduce_motion && open_spring.pos < 0.85 {
                                    reverse_open_on_close = true;
                                    open_spring.omega = OMEGA_CLOSE;
                                    open_spring.set_target(0.0);
                                } else {
                                    dismiss_spring.pos = cur_vis_alpha.clamp(0.05, 1.0);
                                    dismiss_spring.vel = 0.0;
                                    dismiss_spring.set_target(0.0);
                                }
                                request_close(
                                    PendingClose::Dismiss,
                                    &mut closing_since,
                                    &mut close_start_alpha,
                                    cur_vis_alpha,
                                    &mut pending_close,
                                    &mut last_predecoded_path,
                                );
                            }
                        } else if let Some(slot_i) = hit_test_slot(&drawn_slots, mx, my) {
                            is_searching = false;
                            let ds = &drawn_slots[slot_i];
                            if ds.pose.is_hero {
                                if download_rx.is_none() {
                                    let it = &all_items[ds.item_idx];
                                    if it.is_online {
                                        begin_online_download(
                                            it.wh_id.clone(),
                                            it.wh_full_url.clone(),
                                            cfg.wallhaven_download_folder.clone(),
                                            &mut download_rx,
                                            &mut download_status,
                                        );
                                    } else if it.is_we {
                                        let prev = if it.full_path.is_file() {
                                            Some(it.full_path.clone())
                                        } else {
                                            None
                                        };
                                        trigger_apply_we = Some(WeApplyReq {
                                        project_json: it.we_project_json.clone(),
                                        preview: prev,
                                        item_idx: Some(ds.item_idx),
                                        mon_override: None,
                                    });
                                    } else {
                                        match full_preview.on_select(
                                            cfg.feature_full_preview,
                                            ds.item_idx,
                                            it.full_path.clone(),
                                        ) {
                                            FullPreviewAction::EnteredPreview => {
                                                play_ui_sound(cfg.ui_sounds, UiSound::Tick);
                                                if cfg.reduce_motion {
                                                    peek_spring.snap(1.0);
                                                } else {
                                                    peek_spring.set_target(1.0);
                                                }
                                                start_predecode(
                                                    it.full_path.clone(),
                                                    &mut last_predecoded_path,
                                                    &predecode_gen,
                                                    &predecoded_new_slot,
                                                );
                                                bg_dirty = true;
                                            }
                                            FullPreviewAction::ConfirmApply => {
                                                trigger_apply_local =
                                                    Some((it.full_path.clone(), Some(ds.item_idx), None));
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                            } else {
                                let base_anchor = (scroll_spring.pos + 0.5).floor();
                                scroll_spring.set_target(base_anchor + ds.rel_step as f32);
                            }
                        } else if is_searching {
                            is_searching = false;
                        } else if download_rx.is_none() {
                            if !cfg.reduce_motion && open_spring.pos < 0.85 {
                                reverse_open_on_close = true;
                                open_spring.omega = OMEGA_CLOSE;
                                open_spring.set_target(0.0);
                            } else {
                                dismiss_spring.pos = cur_vis_alpha.clamp(0.05, 1.0);
                                dismiss_spring.vel = 0.0;
                                dismiss_spring.set_target(0.0);
                            }
                            request_close(
                                PendingClose::Dismiss,
                                &mut closing_since,
                                &mut close_start_alpha,
                                cur_vis_alpha,
                                &mut pending_close,
                                &mut last_predecoded_path,
                            );
                        }
                    }
                    PickerEvent::DoubleClick(mx, my) => {
                        drag_active = false;
                        if download_rx.is_none() {
                            if let Some(slot_i) = hit_test_slot(&drawn_slots, mx, my) {
                                let ds = &drawn_slots[slot_i];
                                let it = &all_items[ds.item_idx];
                                if it.is_online {
                                    begin_online_download(
                                        it.wh_id.clone(),
                                        it.wh_full_url.clone(),
                                        cfg.wallhaven_download_folder.clone(),
                                        &mut download_rx,
                                        &mut download_status,
                                    );
                                } else if it.is_we {
                                    let prev = if it.full_path.is_file() {
                                        Some(it.full_path.clone())
                                    } else {
                                        None
                                    };
                                    trigger_apply_we = Some(WeApplyReq {
                                        project_json: it.we_project_json.clone(),
                                        preview: prev,
                                        item_idx: Some(ds.item_idx),
                                        mon_override: None,
                                    });
                                } else {
                                    trigger_apply_local = Some((it.full_path.clone(), Some(ds.item_idx), None));
                                }
                            }
                        }
                    }
                    PickerEvent::Wheel(delta) => {
                        if cmd_palette_open {
                            let matches = filter_palette_commands(&cmd_palette_query, cfg.language);
                            if !matches.is_empty() {
                                if delta < 0 {
                                    cmd_palette_sel = (cmd_palette_sel + 1) % matches.len();
                                } else {
                                    cmd_palette_sel = (cmd_palette_sel + matches.len() - 1) % matches.len();
                                }
                                bg_dirty = true;
                            }
                        } else if !filtered_indices.is_empty() {
                            let notches = -(delta as f32 / 120.0);
                            scroll_spring.set_target((scroll_spring.target + notches).round());
                            if !cfg.reduce_motion {
                                scroll_spring.vel = (scroll_spring.vel + notches * 4.2).clamp(-20.0, 20.0);
                            }
                        }
                    }
                    PickerEvent::KeyUp(vk) => {
                        if vk == 0x20 && peek_active {
                            peek_active = false;
                            if cfg.reduce_motion {
                                peek_spring.snap(0.0);
                            } else {
                                peek_spring.set_target(0.0);
                            }
                        }
                    }
                    PickerEvent::KeyDown(vk, shift, ctrl, is_repeat) => {
                        if cfg.feature_command_palette && ctrl && matches!(vk, 0x4B | 0x50) {
                            if !is_repeat {
                                ignore_next_char = true;
                                cmd_palette_open = !cmd_palette_open;
                                cmd_palette_query.clear();
                                cmd_palette_sel = 0;
                                if cmd_palette_open {
                                    folders_open = false;
                                    is_searching = false;
                                }
                                bg_dirty = true;
                            }
                            continue;
                        }
                        if cmd_palette_open {
                            let matches = filter_palette_commands(&cmd_palette_query, cfg.language);
                            match vk {
                                0x1B => {
                                    cmd_palette_open = false;
                                    cmd_palette_query.clear();
                                    bg_dirty = true;
                                }
                                0x08 => {
                                    cmd_palette_query.pop();
                                    cmd_palette_sel = 0;
                                    bg_dirty = true;
                                }
                                0x28 | 0x09 if !shift => {
                                    if !matches.is_empty() {
                                        cmd_palette_sel = (cmd_palette_sel + 1) % matches.len();
                                        bg_dirty = true;
                                    }
                                }
                                0x26 | 0x09 => {
                                    if !matches.is_empty() {
                                        cmd_palette_sel = (cmd_palette_sel + matches.len() - 1) % matches.len();
                                        bg_dirty = true;
                                    }
                                }
                                0x0D => {
                                    if let Some(cmd) = matches.get(cmd_palette_sel.min(matches.len().saturating_sub(1))) {
                                        pending_palette_cmd = Some(cmd.id);
                                    }
                                    cmd_palette_open = false;
                                    cmd_palette_query.clear();
                                    bg_dirty = true;
                                }
                                _ => {}
                            }
                            continue;
                        }
                        match vk {
                        0x09 if !is_searching && cfg.source_mode == SourceMode::Local => {
                            if !is_repeat {
                                folders_open = !folders_open;
                                bg_dirty = true;
                            }
                        }
                        0x31..=0x39 if folders_open => {
                            let idx = (vk - 0x31) as usize;
                            if let Some(folder_path) = cfg.saved_folders.get(idx).cloned() {
                                folders_open = false;
                                if !cfg.wallpaper_folder.eq_ignore_ascii_case(&folder_path) {
                                    cfg.wallpaper_folder = folder_path.clone();
                                    queue_cfg_save(cfg, baseline_cfg);
                                    all_items.clear();
                                    filtered_indices.clear();
                                    scroll_spring.snap(0.0);
                                    load_state = LoadState::Loading;
                                    active_gen = start_source_load(cfg, None, wh_page, &source_gen, &src_tx);
                                    let short = std::path::Path::new(&folder_path)
                                        .file_name()
                                        .map(|s| s.to_string_lossy().into_owned())
                                        .unwrap_or(folder_path);
                                    toast_text = format!("Folder · {short}");
                                    toast_until = Instant::now() + Duration::from_millis(1200);
                                }
                            }
                        }
                        0x1B => {
                            if full_preview.on_escape() == FullPreviewAction::Restored {
                                if cfg.reduce_motion {
                                    peek_spring.snap(0.0);
                                } else {
                                    peek_spring.set_target(0.0);
                                }
                                bg_dirty = true;
                            } else if folders_open {
                                folders_open = false;
                            } else if peek_active || peek_spring.pos > 0.05 {
                                peek_active = false;
                                peek_spring.set_target(0.0);
                            } else if history_view {
                                history_view = false;
                                all_items.clear();
                                filtered_indices.clear();
                                scroll_spring.snap(0.0);
                                load_state = LoadState::Loading;
                                active_gen = start_source_load(cfg, None, wh_page, &source_gen, &src_tx);
                                toast_text = tr(cfg.language, "Back to folder", "العودة للمجلد").into();
                                toast_until = Instant::now() + Duration::from_millis(1100);
                            } else if is_searching || !search_query.is_empty() || active_mood != ColorMood::All || active_collection.is_some() {
                                is_searching = false;
                                search_query.clear();
                                active_mood = ColorMood::All;
                                active_collection = None;
                                rebuild_filter(&all_items, cfg, favorites_only, ColorMood::All, "", active_collection.as_deref(), &mut filtered_indices);
                            } else {
                                if !cfg.reduce_motion && open_spring.pos < 0.85 {
                                    reverse_open_on_close = true;
                                    open_spring.omega = OMEGA_CLOSE;
                                    open_spring.set_target(0.0);
                                } else {
                                    dismiss_spring.pos = cur_vis_alpha.clamp(0.05, 1.0);
                                    dismiss_spring.vel = 0.0;
                                    dismiss_spring.set_target(0.0);
                                }
                                request_close(
                                    PendingClose::Dismiss,
                                    &mut closing_since,
                                    &mut close_start_alpha,
                                    cur_vis_alpha,
                                    &mut pending_close,
                                    &mut last_predecoded_path,
                                );
                            }
                        }
                        0x20 if !is_searching && cfg.feature_peek => {
                            if !is_repeat && !filtered_indices.is_empty() && download_rx.is_none() {
                                peek_active = true;
                                if cfg.reduce_motion {
                                    peek_spring.snap(1.0);
                                } else {
                                    peek_spring.set_target(1.0);
                                }
                                let ci = wrap_mod(scroll_spring.target.round() as i32, filtered_indices.len());
                                let it = &all_items[filtered_indices[ci]];
                                if !it.is_online {
                                    start_predecode(
                                        it.full_path.clone(),
                                        &mut last_predecoded_path,
                                        &predecode_gen,
                                        &predecoded_new_slot,
                                    );
                                }
                            }
                        }
                        0x0D | 0x20 if !is_searching || vk == 0x0D => {
                            if peek_active {
                                peek_active = false;
                                peek_spring.snap(0.0);
                            }
                            if is_searching
                                && cfg.source_mode == SourceMode::Wallhaven
                                && !search_query.trim().is_empty()
                            {
                                let q = search_query.trim().to_string();
                                cfg.wallhaven_query = q.clone();
                                queue_cfg_save(cfg, baseline_cfg);
                                is_searching = false;
                                wh_page = 1;
                                all_items.clear();
                                filtered_indices.clear();
                                scroll_spring.snap(0.0);
                                load_state = LoadState::Loading;
                                active_gen = start_source_load(cfg, Some(q.clone()), wh_page, &source_gen, &src_tx);
                                toast_text = format!("Wallhaven · \"{q}\"");
                                toast_until = Instant::now() + Duration::from_millis(1400);
                            } else if !filtered_indices.is_empty() && download_rx.is_none() {
                                let ci = wrap_mod(scroll_spring.target.round() as i32, filtered_indices.len());
                                let item_idx = filtered_indices[ci];
                                let it = &all_items[item_idx];
                                if it.is_online {
                                    begin_online_download(
                                        it.wh_id.clone(),
                                        it.wh_full_url.clone(),
                                        cfg.wallhaven_download_folder.clone(),
                                        &mut download_rx,
                                        &mut download_status,
                                    );
                                } else if it.is_we {
                                    let prev = if it.full_path.is_file() {
                                        Some(it.full_path.clone())
                                    } else {
                                        None
                                    };
                                    trigger_apply_we = Some(WeApplyReq {
                                        project_json: it.we_project_json.clone(),
                                        preview: prev,
                                        item_idx: Some(item_idx),
                                        mon_override: None,
                                    });
                                } else {
                                    match full_preview.on_select(
                                        cfg.feature_full_preview,
                                        item_idx,
                                        it.full_path.clone(),
                                    ) {
                                        FullPreviewAction::EnteredPreview => {
                                            play_ui_sound(cfg.ui_sounds, UiSound::Tick);
                                            if cfg.reduce_motion {
                                                peek_spring.snap(1.0);
                                            } else {
                                                peek_spring.set_target(1.0);
                                            }
                                            start_predecode(
                                                it.full_path.clone(),
                                                &mut last_predecoded_path,
                                                &predecode_gen,
                                                &predecoded_new_slot,
                                            );
                                            bg_dirty = true;
                                        }
                                        FullPreviewAction::ConfirmApply => {
                                            trigger_apply_local =
                                                Some((it.full_path.clone(), Some(item_idx), None));
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                        0x08 if is_searching => {
                            if search_query.pop().is_none() {
                                is_searching = false;
                            }
                            rebuild_filter(&all_items, cfg, favorites_only, active_mood, &search_query, active_collection.as_deref(), &mut filtered_indices);
                            scroll_spring.snap(0.0);
                        }
                        0x27 | 0x28 | 0x44 if !is_searching || vk != 0x44 => {
                            if vk == 0x44 {
                                ignore_next_char = true;
                            }
                            if !filtered_indices.is_empty() {
                                scroll_spring.set_target(scroll_spring.target.round() + 1.0);
                            }
                        }
                        0x25 | 0x26 | 0x41 if !is_searching || vk != 0x41 => {
                            if vk == 0x41 {
                                ignore_next_char = true;
                            }
                            if !filtered_indices.is_empty() {
                                scroll_spring.set_target(scroll_spring.target.round() - 1.0);
                            }
                        }
                        0x21 if !filtered_indices.is_empty() => {
                            scroll_spring.set_target(scroll_spring.target.round() - 5.0);
                        }
                        0x22 if !filtered_indices.is_empty() => {
                            scroll_spring.set_target(scroll_spring.target.round() + 5.0);
                        }
                        0x24 if !filtered_indices.is_empty() => {
                            scroll_spring.set_target(0.0);
                        }
                        0x23 if !filtered_indices.is_empty() => {
                            scroll_spring.set_target((filtered_indices.len() - 1) as f32);
                        }
                        _ if !is_searching => match vk {
                            0x53 => {
                                ignore_next_char = true;
                                let style_slot = |st: PickerStyle| match st {
                                    PickerStyle::Coverflow => 0,
                                    PickerStyle::Cards => 1,
                                    PickerStyle::Orbit => 2,
                                    PickerStyle::Accordion => 3,
                                    PickerStyle::FilmRoll => 4,
                                    PickerStyle::RadialFan => 5,
                                };
                                style_scroll_memory[style_slot(cfg.picker_style)] =
                                    Some(scroll_spring.target.round());
                                prev_style = cfg.picker_style;
                                cfg.picker_style = if shift {
                                    cfg.picker_style.prev()
                                } else {
                                    cfg.picker_style.next()
                                };
                                if let Some(saved_pos) = style_scroll_memory[style_slot(cfg.picker_style)] {
                                    if !filtered_indices.is_empty() {
                                        if cfg.reduce_motion {
                                            scroll_spring.snap(saved_pos);
                                        } else {
                                            scroll_spring.set_target(saved_pos);
                                        }
                                    }
                                }
                                if cfg.reduce_motion {
                                    style_morph_spring.snap(1.0);
                                } else {
                                    style_morph_spring.pos = 0.0;
                                    style_morph_spring.vel = 0.0;
                                    style_morph_spring.set_target(1.0);
                                }
                                queue_cfg_save(cfg, baseline_cfg);
                                toast_text = format!(
                                    "{} · {}",
                                    tr(cfg.language, "Style", "التخطيط"),
                                    style_label(cfg.language, cfg.picker_style)
                                );
                                toast_until = Instant::now() + Duration::from_millis(1200);
                            }
                            0x54 => {
                                ignore_next_char = true;
                                cfg.transition = if shift {
                                    cfg.transition.prev()
                                } else {
                                    cfg.transition.next()
                                };
                                queue_cfg_save(cfg, baseline_cfg);
                                toast_text = format!(
                                    "{} · {}",
                                    tr(cfg.language, "Transition", "الانتقال"),
                                    transition_label(cfg.language, cfg.transition)
                                );
                                toast_until = Instant::now() + Duration::from_millis(1200);
                            }
                            0x57 => {
                                ignore_next_char = true;
                                let next = if shift {
                                    cfg.source_mode.prev()
                                } else {
                                    cfg.source_mode.next()
                                };
                                switch_source_to = Some(next);
                            }
                            // Wallhaven multi-page navigation: `]` / `N` = next batch, `[` / `P` = prev batch
                            0xDD | 0x4E if cfg.source_mode == SourceMode::Wallhaven => {
                                ignore_next_char = true;
                                wh_page = wh_page.saturating_add(1);
                                all_items.clear();
                                filtered_indices.clear();
                                scroll_spring.snap(0.0);
                                load_state = LoadState::Loading;
                                active_gen = start_source_load(cfg, None, wh_page, &source_gen, &src_tx);
                                toast_text = format!(
                                    "Wallhaven · {} {wh_page}",
                                    tr(cfg.language, "Page", "صفحة")
                                );
                                toast_until = Instant::now() + Duration::from_millis(1200);
                            }
                            0xDB | 0x50 if cfg.source_mode == SourceMode::Wallhaven && wh_page > 1 => {
                                ignore_next_char = true;
                                wh_page -= 1;
                                all_items.clear();
                                filtered_indices.clear();
                                scroll_spring.snap(0.0);
                                load_state = LoadState::Loading;
                                active_gen = start_source_load(cfg, None, wh_page, &source_gen, &src_tx);
                                toast_text = format!(
                                    "Wallhaven · {} {wh_page}",
                                    tr(cfg.language, "Page", "صفحة")
                                );
                                toast_until = Instant::now() + Duration::from_millis(1200);
                            }
                            // Wallpaper Engine custom HD thumbnail (`U` pick, `Shift+U` reset)
                            0x55 if cfg.source_mode == SourceMode::WallpaperEngine
                                && !filtered_indices.is_empty() =>
                            {
                                ignore_next_char = true;
                                let ci = wrap_mod(scroll_spring.target.round() as i32, filtered_indices.len());
                                let item_idx = filtered_indices[ci];
                                let we_id = all_items[item_idx].we_id.clone();
                                if shift {
                                    if cfg.we_custom_thumbs.remove(&we_id).is_some() {
                                        queue_cfg_save(cfg, baseline_cfg);
                                        load_state = LoadState::Loading;
                                        active_gen = start_source_load(cfg, None, wh_page, &source_gen, &src_tx);
                                        toast_text = tr(
                                            cfg.language,
                                            "Restored Steam preview",
                                            "تمت استعادة معاينة Steam",
                                        )
                                        .into();
                                        toast_until = Instant::now() + Duration::from_millis(1200);
                                    }
                                } else {
                                    let _ = ShowWindow(hwnd, SW_HIDE);
                                    let picked = rfd::FileDialog::new()
                                        .set_title("Choose custom HD preview image")
                                        .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp"])
                                        .pick_file();
                                    let _ = ShowWindow(hwnd, SW_SHOW);
                                    let _ = SetForegroundWindow(hwnd);
                                    if let Some(p) = picked {
                                        let p_str = p.to_string_lossy().into_owned();
                                        cfg.we_custom_thumbs.insert(we_id, p_str);
                                        queue_cfg_save(cfg, baseline_cfg);
                                        all_items[item_idx].full_path = p;
                                        all_items[item_idx].srv = None;
                                        all_items[item_idx].thumb_state = ThumbState::Unloaded;
                                        toast_text = tr(
                                            cfg.language,
                                            "Custom HD preview saved",
                                            "تم حفظ المعاينة المخصصة",
                                        )
                                        .into();
                                        toast_until = Instant::now() + Duration::from_millis(1200);
                                        bg_dirty = true;
                                    }
                                }
                            }
                            0x4F if cfg.source_mode == SourceMode::Wallhaven => {
                                ignore_next_char = true;
                                let idx = WH_SORTS
                                    .iter()
                                    .position(|&s| s == cfg.wallhaven_sorting)
                                    .unwrap_or(0);
                                cfg.wallhaven_sorting = WH_SORTS[(idx + 1) % WH_SORTS.len()].into();
                                queue_cfg_save(cfg, baseline_cfg);
                                wh_page = 1;
                                all_items.clear();
                                filtered_indices.clear();
                                scroll_spring.snap(0.0);
                                load_state = LoadState::Loading;
                                active_gen = start_source_load(cfg, None, wh_page, &source_gen, &src_tx);
                                toast_text = format!(
                                    "Wallhaven · {}",
                                    wh_sort_label(cfg.language, &cfg.wallhaven_sorting)
                                );
                                toast_until = Instant::now() + Duration::from_millis(1200);
                            }
                            0x4D if mon_count > 1 => {
                                ignore_next_char = true;
                                let mut next = cfg.target_monitor + 1;
                                if next >= mon_count as i32 {
                                    next = -1;
                                }
                                cfg.target_monitor = next;
                                queue_cfg_save(cfg, baseline_cfg);
                                toast_text = if next < 0 {
                                    tr(cfg.language, "Monitor · All", "الشاشة · الكل").into()
                                } else {
                                    format!("{} · {}", tr(cfg.language, "Monitor", "الشاشة"), next + 1)
                                };
                                toast_until = Instant::now() + Duration::from_millis(1200);
                            }
                            0x48 if cfg.feature_history && cfg.source_mode == SourceMode::Local => {
                                ignore_next_char = true;
                                if history_view {
                                    history_view = false;
                                    is_searching = false;
                                    search_query.clear();
                                    favorites_only = false;
                                    active_mood = ColorMood::All;
                                    active_collection = None;
                                    all_items.clear();
                                    filtered_indices.clear();
                                    scroll_spring.snap(0.0);
                                    load_state = LoadState::Loading;
                                    active_gen = start_source_load(cfg, None, wh_page, &source_gen, &src_tx);
                                    toast_text = tr(cfg.language, "Back to folder", "العودة للمجلد").into();
                                    toast_until = Instant::now() + Duration::from_millis(1100);
                                } else {
                                    let paths = existing_history_paths(&cfg.wallpaper_history);
                                    if paths.is_empty() {
                                        toast_text = tr(
                                            cfg.language,
                                            "No wallpaper history yet",
                                            "لا يوجد سجل خلفيات بعد",
                                        )
                                        .into();
                                        toast_until = Instant::now() + Duration::from_millis(1300);
                                    } else {
                                        history_view = true;
                                        is_searching = false;
                                        search_query.clear();
                                        favorites_only = false;
                                        active_mood = ColorMood::All;
                                        active_collection = None;
                                        active_gen = source_gen.fetch_add(1, Ordering::AcqRel) + 1;
                                        all_items.clear();
                                        for path in paths {
                                            let name = path
                                                .file_stem()
                                                .unwrap_or_default()
                                                .to_string_lossy()
                                                .into_owned();
                                            let name_lower = name.to_lowercase();
                                            all_items.push(PickerItem {
                                                name,
                                                name_lower,
                                                full_path: path,
                                                is_online: false,
                                                is_we: false,
                                                we_id: String::new(),
                                                we_project_json: PathBuf::new(),
                                                we_badge: "",
                                                wh_id: String::new(),
                                                wh_full_url: String::new(),
                                                resolution_label: String::new(),
                                                img_w: 16,
                                                img_h: 9,
                                                accent: preset_accent,
                                                srv: None,
                                                thumb_state: ThumbState::Unloaded,
                                                hd_state: HdState::Idle,
                                                hover_spring: Spring1D::new(0.0, OMEGA_HOVER),
                                            });
                                        }
                                        rebuild_filter(
                                            &all_items,
                                            cfg,
                                            false,
                                            ColorMood::All,
                                            "",
                                            None,
                                            &mut filtered_indices,
                                        );
                                        scroll_spring.snap(0.0);
                                        load_state = LoadState::Ready;
                                        toast_text = format!(
                                            "{} ({})",
                                            tr(cfg.language, "History", "السجل"),
                                            filtered_indices.len()
                                        );
                                        toast_until = Instant::now() + Duration::from_millis(1300);
                                        bg_dirty = true;
                                    }
                                }
                            }
                            0x47 if cfg.feature_collections
                                && matches!(cfg.source_mode, SourceMode::Local | SourceMode::WallpaperEngine) =>
                            {
                                ignore_next_char = true;
                                if cfg.collections.is_empty() {
                                    toast_text = tr(
                                        cfg.language,
                                        "Add collections in Settings -> Library",
                                        "أضف مجموعات من الإعدادات ← المكتبة",
                                    )
                                    .into();
                                    toast_until = Instant::now() + Duration::from_millis(1600);
                                } else if shift && !filtered_indices.is_empty() {
                                    let target_col = active_collection
                                        .clone()
                                        .unwrap_or_else(|| cfg.collections[0].clone());
                                    let ci = wrap_mod(scroll_spring.target.round() as i32, filtered_indices.len());
                                    let it = &all_items[filtered_indices[ci]];
                                    let p = if it.is_we {
                                        it.we_project_json.to_string_lossy().into_owned()
                                    } else {
                                        it.full_path.to_string_lossy().into_owned()
                                    };
                                    let added = cfg.toggle_wallpaper_tag(&p, &target_col);
                                    queue_cfg_save(cfg, baseline_cfg);
                                    toast_text = if added {
                                        format!("+#{target_col}")
                                    } else {
                                        format!("-#{target_col}")
                                    };
                                    toast_until = Instant::now() + Duration::from_millis(1200);
                                    if active_collection.is_some() {
                                        rebuild_filter(
                                            &all_items,
                                            cfg,
                                            favorites_only,
                                            active_mood,
                                            &search_query,
                                            active_collection.as_deref(),
                                            &mut filtered_indices,
                                        );
                                        if filtered_indices.is_empty() {
                                            scroll_spring.snap(0.0);
                                        } else {
                                            let clamped = scroll_spring
                                                .target
                                                .round()
                                                .clamp(0.0, (filtered_indices.len() - 1) as f32);
                                            scroll_spring.set_target(clamped);
                                        }
                                    }
                                } else {
                                    let next_col = match active_collection.as_deref() {
                                        None => Some(cfg.collections[0].clone()),
                                        Some(cur) => {
                                            let idx = cfg
                                                .collections
                                                .iter()
                                                .position(|c| c.eq_ignore_ascii_case(cur))
                                                .unwrap_or(0);
                                            cfg.collections.get(idx + 1).cloned()
                                        }
                                    };
                                    active_collection = next_col;
                                    rebuild_filter(
                                        &all_items,
                                        cfg,
                                        favorites_only,
                                        active_mood,
                                        &search_query,
                                        active_collection.as_deref(),
                                        &mut filtered_indices,
                                    );
                                    scroll_spring.snap(0.0);
                                    toast_text = match active_collection.as_deref() {
                                        Some(c) => format!("#{c} ({})", filtered_indices.len()),
                                        None => tr(cfg.language, "All collections", "كل المجموعات").into(),
                                    };
                                    toast_until = Instant::now() + Duration::from_millis(1300);
                                }
                            }
                            0x56 if matches!(cfg.source_mode, SourceMode::Local | SourceMode::WallpaperEngine)
                                && !filtered_indices.is_empty() =>
                            {
                                ignore_next_char = true;
                                let ci = wrap_mod(scroll_spring.target.round() as i32, filtered_indices.len());
                                let it = &all_items[filtered_indices[ci]];
                                let p = if it.is_we {
                                    it.we_project_json.to_string_lossy().into_owned()
                                } else {
                                    it.full_path.to_string_lossy().into_owned()
                                };
                                let now_fav = cfg.toggle_favorite_in_memory(&p);
                                queue_cfg_save(cfg, baseline_cfg);
                                toast_text = if now_fav {
                                    tr(cfg.language, "Added to favorites", "تمت الإضافة للمفضلة").into()
                                } else {
                                    tr(cfg.language, "Removed from favorites", "تمت الإزالة من المفضلة").into()
                                };
                                toast_until = Instant::now() + Duration::from_millis(1100);
                                if favorites_only {
                                    rebuild_filter(
                                        &all_items,
                                        cfg,
                                        favorites_only,
                                        active_mood,
                                        &search_query,
                                        active_collection.as_deref(), &mut filtered_indices,
                                    );
                                }
                            }
                            0x51 if matches!(cfg.source_mode, SourceMode::Local | SourceMode::WallpaperEngine) => {
                                ignore_next_char = true;
                                favorites_only = !favorites_only;
                                rebuild_filter(
                                    &all_items,
                                    cfg,
                                    favorites_only,
                                    active_mood,
                                    &search_query,
                                    active_collection.as_deref(), &mut filtered_indices,
                                );
                                if favorites_only && filtered_indices.is_empty() {
                                    favorites_only = false;
                                    rebuild_filter(
                                        &all_items,
                                        cfg,
                                        false,
                                        active_mood,
                                        &search_query,
                                        active_collection.as_deref(), &mut filtered_indices,
                                    );
                                    toast_text = tr(
                                        cfg.language,
                                        "No favorites yet (press V)",
                                        "لا توجد مفضلات بعد (اضغط V)",
                                    )
                                    .into();
                                } else {
                                    toast_text = if favorites_only {
                                        format!(
                                            "{} ({})",
                                            tr(cfg.language, "Favorites", "المفضلة"),
                                            filtered_indices.len()
                                        )
                                    } else {
                                        tr(cfg.language, "All wallpapers", "كل الخلفيات").into()
                                    };
                                }
                                toast_until = Instant::now() + Duration::from_millis(1200);
                            }
                            0x52 => {
                                ignore_next_char = true;
                                if matches!(load_state, LoadState::Error { .. }) {
                                    load_state = LoadState::Loading;
                                    active_gen = start_source_load(cfg, None, wh_page, &source_gen, &src_tx);
                                } else if cfg.feature_surprise_me && filtered_indices.len() > 1 {
                                    use rand::Rng;
                                    let n = filtered_indices.len();
                                    let mut rng = rand::thread_rng();
                                    // Distinct pick (1..n steps away) plus full laps so the spin
                                    // always travels at least 12 cards.
                                    let offset = rng.gen_range(1..n);
                                    let mut steps = offset;
                                    while steps < 12 {
                                        steps += n;
                                    }
                                    let base = scroll_spring.pos.round();
                                    let target = base + steps as f32;
                                    // Large libraries: start the spin 20 cards before the pick so it
                                    // never streaks through thousands of cards (stays readable).
                                    let spin_from = if steps > 28 { target - 20.0 } else { base };
                                    if cfg.reduce_motion {
                                        scroll_spring.snap(target);
                                        toast_text = "Surprise pick (Enter to apply)".into();
                                        toast_until = Instant::now() + Duration::from_millis(1400);
                                    } else {
                                        // v = omega * distance gives x(t) = x0 * e^(-omega t):
                                        // pure exponential momentum decay, zero overshoot.
                                        let dist = target - spin_from;
                                        scroll_spring.omega = SURPRISE_OMEGA;
                                        scroll_spring.pos = spin_from;
                                        scroll_spring.set_target(target);
                                        scroll_spring.vel = SURPRISE_OMEGA * dist;
                                        surprise_spinning = true;
                                    }
                                } else {
                                    dismiss_spring.pos = cur_vis_alpha.clamp(0.05, 1.0);
                                    dismiss_spring.vel = 0.0;
                                    dismiss_spring.set_target(0.0);
                                    request_close(
                                        PendingClose::Random,
                                        &mut closing_since,
                                        &mut close_start_alpha,
                                        cur_vis_alpha,
                                        &mut pending_close,
                                        &mut last_predecoded_path,
                                    );
                                }
                            }
                            0x5A if cfg.feature_undo && download_rx.is_none() => {
                                ignore_next_char = true;
                                if cfg.previous_wallpaper.is_empty() {
                                    toast_text = tr(
                                        cfg.language,
                                        "No previous wallpaper yet",
                                        "لا توجد خلفية سابقة بعد",
                                    )
                                    .into();
                                    toast_until = Instant::now() + Duration::from_millis(1200);
                                } else {
                                    let prev_p = PathBuf::from(&cfg.previous_wallpaper);
                                    let prev_idx = all_items.iter().position(|it| {
                                        !it.is_online
                                            && it.full_path
                                                .to_string_lossy()
                                                .eq_ignore_ascii_case(&cfg.previous_wallpaper)
                                    });
                                    if let Some(idx) = prev_idx {
                                        trigger_apply_local = Some((prev_p, Some(idx), None));
                                    } else {
                                        dismiss_spring.pos = cur_vis_alpha.clamp(0.05, 1.0);
                                        dismiss_spring.vel = 0.0;
                                        dismiss_spring.set_target(0.0);
                                        request_close(
                                            PendingClose::ApplyLocal(prev_p, None),
                                            &mut closing_since,
                                            &mut close_start_alpha,
                                            cur_vis_alpha,
                                            &mut pending_close,
                                            &mut last_predecoded_path,
                                        );
                                    }
                                    toast_text = tr(
                                        cfg.language,
                                        "Restoring previous wallpaper",
                                        "جاري استعادة الخلفية السابقة",
                                    )
                                    .into();
                                    toast_until = Instant::now() + Duration::from_millis(1200);
                                }
                            }
                            // Feature 3 (Monitor throw): keys 1 / 2 send selected card flying to that monitor only
                            0x31 | 0x32 | 0x61 | 0x62
                                if cfg.feature_monitor_throw
                                    && !filtered_indices.is_empty()
                                    && download_rx.is_none() =>
                            {
                                ignore_next_char = true;
                                let target_idx = if vk == 0x31 || vk == 0x61 { 0usize } else { 1usize };
                                if target_idx >= all_monitors.len() {
                                    toast_text = format!("Monitor {} not connected", target_idx + 1);
                                    toast_until = Instant::now() + Duration::from_millis(1200);
                                } else {
                                    let ci = wrap_mod(scroll_spring.target.round() as i32, filtered_indices.len());
                                    let item_idx = filtered_indices[ci];
                                    let it = &all_items[item_idx];
                                    if it.is_online {
                                        toast_text = "Download first with Enter, or throw local wallpapers".into();
                                        toast_until = Instant::now() + Duration::from_millis(1400);
                                    } else if it.is_we {
                                        let prev = if it.full_path.is_file() {
                                            Some(it.full_path.clone())
                                        } else {
                                            None
                                        };
                                        trigger_apply_we = Some(WeApplyReq {
                                            project_json: it.we_project_json.clone(),
                                            preview: prev,
                                            item_idx: Some(item_idx),
                                            mon_override: Some(target_idx as i32),
                                        });
                                        toast_text = format!("Wallpaper Engine -> Monitor {}", target_idx + 1);
                                        toast_until = Instant::now() + Duration::from_millis(1100);
                                    } else if Some(target_idx) == active_mon_idx {
                                        // Target is the active monitor: Expand ONLY onto this monitor!
                                        trigger_apply_local = Some((it.full_path.clone(), Some(item_idx), Some(target_idx as i32)));
                                        toast_text = format!("Monitor {}", target_idx + 1);
                                        toast_until = Instant::now() + Duration::from_millis(900);
                                    } else {
                                        // Target is a DIFFERENT monitor: fly the selected card off-screen toward
                                        // that monitor's real physical direction while crossfading ONLY that monitor!
                                        let tm = all_monitors[target_idx];
                                        let cur_cx = (mon.bounds.left + mon.bounds.right) as f32 * 0.5;
                                        let cur_cy = (mon.bounds.top + mon.bounds.bottom) as f32 * 0.5;
                                        let tgt_cx = (tm.bounds.left + tm.bounds.right) as f32 * 0.5;
                                        let tgt_cy = (tm.bounds.top + tm.bounds.bottom) as f32 * 0.5;
                                        let vx = tgt_cx - cur_cx;
                                        let vy = tgt_cy - cur_cy;
                                        let vlen = (vx * vx + vy * vy).sqrt().max(1.0);
                                        let start_pose = drawn_slots
                                            .iter()
                                            .find(|s| s.item_idx == item_idx)
                                            .map(|s| s.pose)
                                            .unwrap_or_else(|| {
                                                compute_style_pose(cfg.picker_style, cfg.card_edges, 0.0, cx, cy, wf, stage_avail_h, dpi, radius_card)
                                            });
                                        if !cfg.reduce_motion {
                                            let mut sp = Spring1D::new(0.0, OMEGA_OPEN);
                                            sp.set_target(1.0);
                                            throw_anim = Some(ThrowAnim {
                                                item_idx,
                                                start_pose,
                                                dir_x: vx / vlen,
                                                dir_y: vy / vlen,
                                                spring: sp,
                                            });
                                        }
                                        // Dispatch off-UI-thread single-monitor crossfade to target_idx only!
                                        let throw_path = it.full_path.clone();
                                        let pre_match = predecoded_new_slot.lock().ok().and_then(|g| {
                                            g.as_ref().and_then(|p| {
                                                if p.new_path.to_string_lossy().eq_ignore_ascii_case(&throw_path.to_string_lossy()) {
                                                    Some(p.new_img.clone())
                                                } else {
                                                    None
                                                }
                                            })
                                        });
                                        let _ = spawn_expand_desktop_handoff(ExpandHandoffRequest {
                                            active_monitor: mon,
                                            all_monitors: all_monitors.to_vec(),
                                            target_monitor: target_idx as i32,
                                            new_path: throw_path,
                                            new_img: pre_match,
                                            predecoded_old: None,
                                            reduce_motion: cfg.reduce_motion,
                                            transition: TransitionKind::Expand,
                                            duration_secs: 0.34,
                                            started_at: Instant::now(),
                                            card_origin: None,
                                            reveal_new: Arc::new(AtomicBool::new(true)),
                                            we_live_reveal_ms: None,
                                        });
                                        toast_text = format!("Sent to Monitor {}", target_idx + 1);
                                        toast_until = Instant::now() + Duration::from_millis(1200);
                                    }
                                }
                            }
                            0x43 => {
                                ignore_next_char = true;
                                dismiss_spring.pos = cur_vis_alpha.clamp(0.05, 1.0);
                                dismiss_spring.vel = 0.0;
                                dismiss_spring.set_target(0.0);
                                request_close(
                                    PendingClose::OpenSettings,
                                    &mut closing_since,
                                    &mut close_start_alpha,
                                    cur_vis_alpha,
                                    &mut pending_close,
                                    &mut last_predecoded_path,
                                );
                            }
                            0x46 if (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 => {
                                is_searching = true;
                                ignore_next_char = true;
                            }
                            0xBF => {
                                if shift {
                                    // '?' toggles quiet bottom hint bar live
                                    cfg.show_picker_hints = !cfg.show_picker_hints;
                                    queue_cfg_save(cfg, baseline_cfg);
                                    toast_text = if cfg.show_picker_hints {
                                        tr(cfg.language, "Hints · Shown", "التلميحات · ظاهرة").into()
                                    } else {
                                        tr(
                                            cfg.language,
                                            "Hints · Hidden (press ? to show)",
                                            "التلميحات · مخفية (اضغط ? للإظهار)",
                                        )
                                        .into()
                                    };
                                    toast_until = Instant::now() + Duration::from_millis(1200);
                                    ignore_next_char = true;
                                } else {
                                    is_searching = true;
                                    // Swallow the paired WM_CHAR ('/' on English or 'ظ' on Arabic) from this keystroke.
                                    ignore_next_char = true;
                                }
                            }
                            _ => {}
                        },
                        _ => {}
                    }
                    }
                    PickerEvent::Char(ch) if !ch.is_control() => {
                        if ignore_next_char {
                            ignore_next_char = false;
                            continue;
                        }
                        if cmd_palette_open {
                            cmd_palette_query.push(ch);
                            cmd_palette_sel = 0;
                            bg_dirty = true;
                            continue;
                        }
                        // Direct type-to-search:
                        // - If already searching, accept every character (English, Arabic, digits, spaces).
                        // - If not searching yet, any non-shortcut character (including ALL Arabic letters!)
                        //   immediately enters search mode and filters live without requiring a click or '/'.
                        let reserved_single = matches!(
                            ch.to_ascii_lowercase(),
                            ' ' | 'a' | 'd' | 's' | 't' | 'w' | 'o' | 'm' | 'v' | 'q' | 'r' | 'c' | 'z' | '1' | '2' | '/' | 'u' | 'n' | 'p' | '[' | ']'
                        );
                        if !is_searching {
                            if reserved_single || folders_open {
                                continue;
                            }
                            is_searching = true;
                        }
                        search_query.push(ch);
                        if matches!(cfg.source_mode, SourceMode::Local | SourceMode::WallpaperEngine) {
                            rebuild_filter(
                                &all_items,
                                cfg,
                                favorites_only,
                                active_mood,
                                &search_query,
                                active_collection.as_deref(), &mut filtered_indices,
                            );
                            scroll_spring.snap(0.0);
                        }
                    }
                    PickerEvent::DropFiles(paths) if cfg.feature_drag_drop => {
                        match classify_dropped_paths(&paths) {
                            Some(DropAction::Folder(dir)) => {
                                let dir_s = dir.to_string_lossy().into_owned();
                                cfg.source_mode = SourceMode::Local;
                                cfg.wallpaper_folder = dir_s.clone();
                                cfg.remember_folder(&dir_s);
                                queue_cfg_save(cfg, baseline_cfg);
                                history_view = false;
                                folders_open = false;
                                is_searching = false;
                                search_query.clear();
                                favorites_only = false;
                                active_mood = ColorMood::All;
                                active_collection = None;
                                all_items.clear();
                                filtered_indices.clear();
                                scroll_spring.snap(0.0);
                                load_state = LoadState::Loading;
                                active_gen = start_source_load(cfg, None, wh_page, &source_gen, &src_tx);
                                let short = dir
                                    .file_name()
                                    .map(|s| s.to_string_lossy().into_owned())
                                    .unwrap_or(dir_s);
                                toast_text = format!("{} · {short}", tr(cfg.language, "Loaded folder", "تم تحميل المجلد"));
                                toast_until = Instant::now() + Duration::from_millis(1500);
                                bg_dirty = true;
                            }
                            Some(DropAction::Image(img_path)) => {
                                if download_rx.is_none() {
                                    trigger_apply_local = Some((img_path, None, None));
                                }
                            }
                            None => {
                                toast_text = tr(
                                    cfg.language,
                                    "Drop a JPG, PNG, WebP, BMP image or a folder",
                                    "أسقط صورة JPG أو PNG أو WebP أو BMP أو مجلداً",
                                )
                                .into();
                                toast_until = Instant::now() + Duration::from_millis(1600);
                            }
                        }
                    }
                    _ => {}
                }
            }

            if let Some(cmd_id) = pending_palette_cmd {
                match cmd_id {
                    PaletteCommandId::NextLayout => {
                        prev_style = cfg.picker_style;
                        cfg.picker_style = cfg.picker_style.next();
                        if cfg.reduce_motion {
                            style_morph_spring.snap(1.0);
                        } else {
                            style_morph_spring.pos = 0.0;
                            style_morph_spring.vel = 0.0;
                            style_morph_spring.set_target(1.0);
                        }
                        queue_cfg_save(cfg, baseline_cfg);
                        toast_text = format!(
                            "{} · {}",
                            tr(cfg.language, "Style", "التخطيط"),
                            style_label(cfg.language, cfg.picker_style)
                        );
                        toast_until = Instant::now() + Duration::from_millis(1200);
                    }
                    PaletteCommandId::NextTransition => {
                        cfg.transition = cfg.transition.next();
                        queue_cfg_save(cfg, baseline_cfg);
                        toast_text = format!(
                            "{} · {}",
                            tr(cfg.language, "Transition", "الانتقال"),
                            transition_label(cfg.language, cfg.transition)
                        );
                        toast_until = Instant::now() + Duration::from_millis(1200);
                    }
                    PaletteCommandId::SourceLocal => switch_source_to = Some(SourceMode::Local),
                    PaletteCommandId::SourceWallhaven => switch_source_to = Some(SourceMode::Wallhaven),
                    PaletteCommandId::SourceWallpaperEngine => {
                        switch_source_to = Some(SourceMode::WallpaperEngine);
                    }
                    PaletteCommandId::FullPreviewCurrent => {
                        if !filtered_indices.is_empty() && download_rx.is_none() {
                            let ci = wrap_mod(scroll_spring.target.round() as i32, filtered_indices.len());
                            let idx = filtered_indices[ci];
                            let it = &all_items[idx];
                            if !it.is_online && !it.is_we {
                                full_preview = FullPreviewState::Previewing {
                                    item_idx: idx,
                                    path: it.full_path.clone(),
                                };
                                if cfg.reduce_motion {
                                    peek_spring.snap(1.0);
                                } else {
                                    peek_spring.set_target(1.0);
                                }
                                start_predecode(
                                    it.full_path.clone(),
                                    &mut last_predecoded_path,
                                    &predecode_gen,
                                    &predecoded_new_slot,
                                );
                                bg_dirty = true;
                            }
                        }
                    }
                    PaletteCommandId::SurpriseRandom => {
                        if filtered_indices.len() > 1 {
                            use rand::Rng;
                            let n = filtered_indices.len();
                            let mut rng = rand::thread_rng();
                            let mut steps = rng.gen_range(1..n);
                            while steps < 12 {
                                steps += n;
                            }
                            let base = scroll_spring.pos.round();
                            let target = base + steps as f32;
                            let spin_from = if steps > 28 { target - 20.0 } else { base };
                            if cfg.reduce_motion {
                                scroll_spring.snap(target);
                            } else {
                                let dist = target - spin_from;
                                scroll_spring.omega = SURPRISE_OMEGA;
                                scroll_spring.pos = spin_from;
                                scroll_spring.set_target(target);
                                scroll_spring.vel = SURPRISE_OMEGA * dist;
                                surprise_spinning = true;
                            }
                        }
                    }
                    PaletteCommandId::UndoWallpaper => {
                        if !cfg.previous_wallpaper.is_empty() && download_rx.is_none() {
                            let prev_p = PathBuf::from(&cfg.previous_wallpaper);
                            let prev_idx = all_items.iter().position(|it| {
                                !it.is_online
                                    && it.full_path
                                        .to_string_lossy()
                                        .eq_ignore_ascii_case(&cfg.previous_wallpaper)
                            });
                            if let Some(idx) = prev_idx {
                                trigger_apply_local = Some((prev_p, Some(idx), None));
                            } else {
                                request_close(
                                    PendingClose::ApplyLocal(prev_p, None),
                                    &mut closing_since,
                                    &mut close_start_alpha,
                                    cur_vis_alpha,
                                    &mut pending_close,
                                    &mut last_predecoded_path,
                                );
                            }
                        } else {
                            toast_text = tr(
                                cfg.language,
                                "No previous wallpaper yet",
                                "لا توجد خلفية سابقة بعد",
                            )
                            .into();
                            toast_until = Instant::now() + Duration::from_millis(1200);
                        }
                    }
                    PaletteCommandId::ToggleFavoriteCurrent => {
                        if matches!(cfg.source_mode, SourceMode::Local | SourceMode::WallpaperEngine)
                            && !filtered_indices.is_empty()
                        {
                            let ci = wrap_mod(scroll_spring.target.round() as i32, filtered_indices.len());
                            let it = &all_items[filtered_indices[ci]];
                            let p = if it.is_we {
                                it.we_project_json.to_string_lossy().into_owned()
                            } else {
                                it.full_path.to_string_lossy().into_owned()
                            };
                            let now_fav = cfg.toggle_favorite_in_memory(&p);
                            queue_cfg_save(cfg, baseline_cfg);
                            toast_text = if now_fav {
                                tr(cfg.language, "Added to favorites", "تمت الإضافة للمفضلة").into()
                            } else {
                                tr(cfg.language, "Removed from favorites", "تمت الإزالة من المفضلة").into()
                            };
                            toast_until = Instant::now() + Duration::from_millis(1100);
                        }
                    }
                    PaletteCommandId::ToggleFavoritesFilter => {
                        if matches!(cfg.source_mode, SourceMode::Local | SourceMode::WallpaperEngine) {
                            favorites_only = !favorites_only;
                            rebuild_filter(
                                &all_items,
                                cfg,
                                favorites_only,
                                active_mood,
                                &search_query,
                                active_collection.as_deref(),
                                &mut filtered_indices,
                            );
                            scroll_spring.snap(0.0);
                            toast_text = if favorites_only {
                                format!("{} ({})", tr(cfg.language, "Favorites", "المفضلة"), filtered_indices.len())
                            } else {
                                tr(cfg.language, "All wallpapers", "كل الخلفيات").into()
                            };
                            toast_until = Instant::now() + Duration::from_millis(1200);
                        }
                    }
                    PaletteCommandId::ToggleSavedFolders => {
                        if cfg.source_mode == SourceMode::Local {
                            folders_open = !folders_open;
                            bg_dirty = true;
                        }
                    }
                    PaletteCommandId::ExportPaletteJson => {
                        let target_wp = if !filtered_indices.is_empty() {
                            let ci = wrap_mod(scroll_spring.target.round() as i32, filtered_indices.len());
                            let it = &all_items[filtered_indices[ci]];
                            (!it.is_online && it.full_path.is_file()).then(|| it.full_path.clone())
                        } else {
                            None
                        }
                        .or_else(|| {
                            (!cfg.last_wallpaper.is_empty())
                                .then(|| PathBuf::from(&cfg.last_wallpaper))
                                .filter(|p| p.is_file())
                        });
                        if let Some(wp) = target_wp {
                            let out = AppConfig::cache_dir().join("tayf-palette.json");
                            std::thread::spawn(move || {
                                let _com = ComGuard::new();
                                if let Ok(pal) = crate::win_util::extract_palette_from_file(&wp) {
                                    let _ = crate::win_util::export_palette_json_to_path(&pal, &out);
                                }
                            });
                            toast_text = tr(
                                cfg.language,
                                "Palette exported to %LOCALAPPDATA%\\Tayf\\tayf-palette.json",
                                "تم تصدير لوحة الألوان إلى %LOCALAPPDATA%\\Tayf\\tayf-palette.json",
                            )
                            .into();
                        } else {
                            toast_text = tr(
                                cfg.language,
                                "Select a local wallpaper to export its palette",
                                "اختر خلفية محلية لتصدير ألوانها",
                            )
                            .into();
                        }
                        toast_until = Instant::now() + Duration::from_millis(1800);
                    }
                    PaletteCommandId::ToggleHints => {
                        cfg.show_picker_hints = !cfg.show_picker_hints;
                        queue_cfg_save(cfg, baseline_cfg);
                        bg_dirty = true;
                    }
                    PaletteCommandId::ToggleLanguage => {
                        cfg.language = if cfg.language.is_arabic() {
                            AppLanguage::English
                        } else {
                            AppLanguage::Arabic
                        };
                        queue_cfg_save(cfg, baseline_cfg);
                        clock_header = format_clock_header(cfg.language);
                        toast_text = if cfg.language.is_arabic() {
                            "اللغة · العربية".into()
                        } else {
                            "Language · English".into()
                        };
                        toast_until = Instant::now() + Duration::from_millis(1200);
                        bg_dirty = true;
                    }
                    PaletteCommandId::NextProfile => {
                        if !cfg.feature_profiles || cfg.profiles.is_empty() {
                            toast_text = tr(
                                cfg.language,
                                "Add profiles in Settings -> Appearance",
                                "أضف ملفات تعريف من الإعدادات ← المظهر",
                            )
                            .into();
                            toast_until = Instant::now() + Duration::from_millis(1600);
                        } else if let Some(prof_name) = cfg.cycle_next_profile() {
                            queue_cfg_save(cfg, baseline_cfg);
                            accent_spring.set_target(cfg.accent_preset.picker_rgba_f32());
                            history_view = false;
                            all_items.clear();
                            filtered_indices.clear();
                            scroll_spring.snap(0.0);
                            load_state = LoadState::Loading;
                            active_gen = start_source_load(cfg, None, wh_page, &source_gen, &src_tx);
                            toast_text = format!(
                                "{} · {prof_name}",
                                tr(cfg.language, "Profile", "ملف التعريف")
                            );
                            toast_until = Instant::now() + Duration::from_millis(1400);
                            bg_dirty = true;
                        }
                    }
                    PaletteCommandId::OpenSettings => {
                        request_close(
                            PendingClose::OpenSettings,
                            &mut closing_since,
                            &mut close_start_alpha,
                            cur_vis_alpha,
                            &mut pending_close,
                            &mut last_predecoded_path,
                        );
                    }
                }
            }

            if let Some((apply_path, clicked_item_idx, mon_override)) = trigger_apply_local {
                play_ui_sound(cfg.ui_sounds, UiSound::Apply);
                let effective_target = mon_override.unwrap_or(cfg.target_monitor);
                // EVERY transition (Expand, Ripple, Circle, Wave, Diagonal, Zoom, Burn, Random)
                // launches directly from the selected card's exact rect/tilt when active monitor is targeted!
                let unified_here =
                    effective_target < 0 || Some(effective_target as usize) == active_mon_idx;
                if unified_here {
                    start_predecode(apply_path.clone(), &mut last_predecoded_path, &predecode_gen, &predecoded_new_slot);
                    let chosen_slot = clicked_item_idx
                        .and_then(|idx| drawn_slots.iter().find(|s| s.item_idx == idx))
                        .or_else(|| drawn_slots.iter().find(|s| s.rel_step == 0));
                    let start_pose = chosen_slot.map(|s| s.pose).unwrap_or_else(|| {
                        compute_style_pose(cfg.picker_style, cfg.card_edges, 0.0, cx, cy, wf, stage_avail_h, dpi, radius_card)
                    });
                    let chosen_idx = chosen_slot.map(|s| s.item_idx).or(clicked_item_idx);
                    let resolved_tr = if cfg.transition == TransitionKind::Random {
                        use rand::Rng;
                        let mut rng = rand::thread_rng();
                        TransitionKind::CONCRETE[rng.gen_range(0..TransitionKind::CONCRETE.len())]
                    } else {
                        cfg.transition
                    };
                    let keep_hero_in_sides = !matches!(resolved_tr, TransitionKind::Expand | TransitionKind::Zoom);
                    let side_snapshots: Vec<(usize, CardPose, f32)> = drawn_slots
                        .iter()
                        .filter(|s| keep_hero_in_sides || Some(s.item_idx) != chosen_idx)
                        .map(|s| (s.item_idx, s.pose, s.offset))
                        .collect();
                    let tr_dur = if cfg.reduce_motion {
                        REDUCE_MOTION_DURATION_SECS
                    } else if resolved_tr == TransitionKind::Expand {
                        EXPAND_DURATION_SECS
                    } else {
                        cfg.duration_secs.clamp(0.25, 2.0)
                    };
                    let card_origin = CardOriginSpec {
                        center_uv: [
                            sub_origin_uv[0] + (start_pose.x / wf) * sub_size_uv[0],
                            sub_origin_uv[1] + (start_pose.y / hf) * sub_size_uv[1],
                        ],
                        half_uv: [
                            (start_pose.w * start_pose.scale * 0.5) / mon_w_f,
                            (start_pose.h * start_pose.scale * 0.5) / mon_h_f,
                        ],
                        skew_x: start_pose.skew_x,
                        rot_rad: start_pose.rot.to_radians(),
                        rad_uv: start_pose.corner_rad / mon_h_f,
                    };

                    // Grab predecoded full-res image IMMEDIATELY if ready (0ms disk I/O on UI thread!)
                    let mut full_srv = None;
                    let mut full_img_arc = None;
                    if let Ok(mut guard) = predecoded_new_slot.lock() {
                        if guard.as_ref().is_some_and(|p| {
                            p.new_path.to_string_lossy().eq_ignore_ascii_case(&apply_path.to_string_lossy())
                        }) {
                            if let Some(pre) = guard.take() {
                                if let Some(srv) = create_texture_srv(&dev, &pre.new_img) {
                                    full_srv = Some((srv, pre.new_img.width, pre.new_img.height));
                                }
                                full_img_arc = Some(pre.new_img);
                            }
                        }
                    }

                    expand_state = Some(ExpandState {
                        phase: if cfg.reduce_motion { ExpandPhase::WaitDesktop } else { ExpandPhase::Growing },
                        item_idx: chosen_idx,
                        path: apply_path,
                        target_monitor_override: mon_override,
                        transition: resolved_tr,
                        duration_secs: tr_dur,
                        card_origin,
                        start_pose,
                        started_at: Instant::now(),
                        progress_t: if cfg.reduce_motion { 1.0 } else { 0.0 },
                        reverse_spring: Spring1D::new(0.0, OMEGA_OPEN),
                        wait_started: if cfg.reduce_motion { Some(Instant::now()) } else { None },
                        soft_return_start: None,
                        full_srv,
                        full_img_arc,
                        handoff_spawned: false,
                        reveal_new: Arc::new(AtomicBool::new(cfg.reduce_motion)),
                        desktop_ready: None,
                        side_snapshots,
                        we_live_reveal_ms: None,
                    });
                } else {
                    dismiss_spring.pos = cur_vis_alpha.clamp(0.05, 1.0);
                    dismiss_spring.vel = 0.0;
                    dismiss_spring.set_target(0.0);
                    request_close(
                        PendingClose::ApplyLocal(apply_path, mon_override),
                        &mut closing_since,
                        &mut close_start_alpha,
                        cur_vis_alpha,
                        &mut pending_close,
                        &mut last_predecoded_path,
                    );
                }
            }

            if let Some(WeApplyReq {
                project_json: proj_json,
                preview: _preview_opt,
                item_idx: _clicked_item_idx,
                mon_override,
            }) = trigger_apply_we {
                let exe_opt = we_exe_detected
                    .clone()
                    .or_else(|| crate::wallpaper_engine::find_wallpaper_engine_exe(&cfg.we_exe_path));
                if let Some(exe) = exe_opt {
                    play_ui_sound(cfg.ui_sounds, UiSound::Apply);
                    // Launch True Live Reveal (cuts away the real static desktop wallpaper via GPU
                    // shader to reveal the LIVE 16:9 Wallpaper Engine scene — NEVER stretches 1:1
                    // square preview.jpg across the screen!).
                    let pre_old = predecoded_old_slot.lock().ok().and_then(|mut g| g.take());
                    spawn_we_live_reveal_async(
                        cfg.clone(),
                        exe,
                        proj_json,
                        active_mon_idx,
                        mon_override,
                        pre_old,
                    );
                    dismiss_spring.pos = cur_vis_alpha.clamp(0.05, 1.0);
                    dismiss_spring.vel = 0.0;
                    dismiss_spring.set_target(0.0);
                    request_close(
                        PendingClose::Dismiss,
                        &mut closing_since,
                        &mut close_start_alpha,
                        cur_vis_alpha,
                        &mut pending_close,
                        &mut last_predecoded_path,
                    );
                } else {
                    toast_text = tr(
                        cfg.language,
                        "Wallpaper Engine not found (check Settings)",
                        "لم يتم العثور على Wallpaper Engine (راجع الإعدادات)",
                    )
                    .into();
                    toast_until = Instant::now() + Duration::from_millis(1600);
                }
            }

            if let Some(new_source) = switch_source_to {
                cfg.source_mode = new_source;
                queue_cfg_save(cfg, baseline_cfg);
                folders_open = false;
                wh_page = 1;
                all_items.clear();
                filtered_indices.clear();
                search_query.clear();
                active_mood = ColorMood::All;
                favorites_only = false;
                scroll_spring.snap(0.0);
                download_rx = None;
                download_status = None;
                load_state = LoadState::Loading;
                active_gen = start_source_load(cfg, None, wh_page, &source_gen, &src_tx);
                toast_text = match new_source {
                    SourceMode::Local => format!(
                        "{} · {}",
                        tr(cfg.language, "Source", "المصدر"),
                        tr(cfg.language, "Local", "محلي")
                    ),
                    SourceMode::Wallhaven => format!(
                        "{} · Wallhaven ({})",
                        tr(cfg.language, "Source", "المصدر"),
                        wh_sort_label(cfg.language, &cfg.wallhaven_sorting)
                    ),
                    SourceMode::WallpaperEngine => format!(
                        "{} · Wallpaper Engine",
                        tr(cfg.language, "Source", "المصدر")
                    ),
                };
                toast_until = Instant::now() + Duration::from_millis(1200);
            }

            let now = Instant::now();
            let dt = if woke_from_idle {
                0.008
            } else {
                (now - last_frame).as_secs_f32().clamp(0.00025, 0.05)
            };
            last_frame = now;

            // Step shared motion springs for Open, Dismiss, Scroll, Style Morph, and Accent Color.
            let (p_open, dismiss_alpha) = if let Some(cs) = closing_since {
                if cfg.reduce_motion {
                    let ct = (cs.elapsed().as_secs_f32() / REDUCE_MOTION_DURATION_SECS).clamp(0.0, 1.0);
                    if ct >= 1.0 {
                        running = false;
                    }
                    (1.0, close_start_alpha * (1.0 - ease_out_cubic(ct)))
                } else if reverse_open_on_close {
                    open_spring.step(dt);
                    let po = open_spring.pos.clamp(0.0, 1.0);
                    if po <= 0.008 || cs.elapsed().as_secs_f32() > 0.35 {
                        running = false;
                    }
                    (po, 1.0)
                } else {
                    open_spring.step(dt);
                    dismiss_spring.step(dt);
                    let da = dismiss_spring.pos.clamp(0.0, 1.0);
                    if da <= 0.008 || cs.elapsed().as_secs_f32() > 0.30 {
                        running = false;
                    }
                    (open_spring.pos.clamp(0.0, 1.0), da)
                }
            } else if cfg.reduce_motion {
                let ot = (open_time.elapsed().as_secs_f32() / REDUCE_MOTION_DURATION_SECS).clamp(0.0, 1.0);
                (1.0, ease_out_cubic(ot))
            } else {
                open_spring.step(dt);
                (open_spring.pos.clamp(0.0, 1.0), 1.0)
            };
            let open_ease = ease_out_cubic(p_open) * dismiss_alpha;
            cur_vis_alpha = open_ease;

            if !drag_active && expand_state.is_none() {
                scroll_spring.step(dt);
            }
            let target_seg_r = match cfg.source_mode {
                SourceMode::Local => seg_local_rect,
                SourceMode::Wallhaven => seg_wh_rect,
                SourceMode::WallpaperEngine => seg_we_rect,
            };
            if cfg.reduce_motion {
                seg_pill_left.snap(target_seg_r.left);
                seg_pill_right.snap(target_seg_r.right);
            } else {
                seg_pill_left.set_target(target_seg_r.left);
                seg_pill_right.set_target(target_seg_r.right);
                seg_pill_left.step(dt);
                seg_pill_right.step(dt);
            }
            // Idle-zero redraw gate: if all motion is settled and nothing changed, skip GPU draw
            // & sleep cleanly until the next mouse/key event or background arrival (0% GPU idle!).
            let any_hover_active = drawn_slots
                .iter()
                .any(|s| all_items.get(s.item_idx).is_some_and(|it| !it.hover_spring.is_settled()));
            let seg_pill_moving = !seg_pill_left.is_settled() || !seg_pill_right.is_settled();
            let scene_active = bg_dirty
                || thumbs_pending
                || had_events
                || seg_pill_moving
                || drag_active
                || surprise_spinning
                || expand_state.is_some()
                || throw_anim.is_some()
                || closing_since.is_some()
                || download_rx.is_some()
                || now < toast_until
                || (cfg.reduce_motion && open_time.elapsed().as_secs_f32() < REDUCE_MOTION_DURATION_SECS + 0.02)
                || !open_spring.is_settled()
                || !scroll_spring.is_settled()
                || !style_morph_spring.is_settled()
                || !accent_spring.is_settled()
                || !peek_spring.is_settled()
                || !hero_tilt_x.is_settled()
                || !hero_tilt_y.is_settled()
                || !hero_sheen.is_settled()
                || any_hover_active;
            if scene_active {
                last_active_at = now;
            } else if last_active_at.elapsed() >= Duration::from_millis(180) {
                if let Some(m) = measure.as_deref_mut() {
                    if m.idle_started_at.is_none() {
                        m.idle_started_at = Some(now);
                    }
                }
                was_idle_sleeping = true;
                continue;
            }
            frames_rendered = frames_rendered.saturating_add(1);
            if surprise_spinning && (scroll_spring.pos - scroll_spring.target).abs() < 0.02 {
                surprise_spinning = false;
                scroll_spring.omega = OMEGA_SCROLL;
                if !filtered_indices.is_empty() {
                    let ci = wrap_mod(scroll_spring.target.round() as i32, filtered_indices.len());
                    let name = all_items[filtered_indices[ci]].name.clone();
                    toast_text = format!("Surprise · {name} (Enter to apply)");
                    toast_until = Instant::now() + Duration::from_millis(1800);
                }
            }
            let smooth_index = scroll_spring.pos;

            style_morph_spring.step(dt);
            let morph_t = style_morph_spring.pos.clamp(0.0, 1.0);

            peek_spring.step(dt);
            let peek_p = if expand_state.is_some() { 0.0 } else { peek_spring.pos.clamp(0.0, 1.0) };
            if peek_p > 0.01 && !filtered_indices.is_empty() {
                let ci = wrap_mod(scroll_spring.target.round() as i32, filtered_indices.len());
                let cur_idx = filtered_indices[ci];
                let cur_path = all_items[cur_idx].full_path.clone();
                if full_preview.is_active() {
                    full_preview.update_target(cur_idx, cur_path.clone());
                    start_predecode(
                        cur_path.clone(),
                        &mut last_predecoded_path,
                        &predecode_gen,
                        &predecoded_new_slot,
                    );
                }
                let needs_upload = peek_full_srv
                    .as_ref()
                    .map(|(p, _, _, _)| p != &cur_path)
                    .unwrap_or(true);
                if needs_upload {
                    if let Ok(guard) = predecoded_new_slot.lock() {
                        if let Some(pre) = guard.as_ref() {
                            if pre.new_path == cur_path {
                                if let Some(srv) = create_texture_srv(&dev, &pre.new_img) {
                                    peek_full_srv = Some((
                                        cur_path,
                                        srv,
                                        pre.new_img.width,
                                        pre.new_img.height,
                                    ));
                                }
                            }
                        }
                    }
                }
            } else if peek_p <= 0.001 && peek_full_srv.is_some() {
                peek_full_srv = None;
            }

            // Continuous accent color interpolation across fractional scroll position.
            let count = filtered_indices.len();
            let target_accent = if count > 0 && cfg.dynamic_accent {
                let lo_i = smooth_index.floor() as i32;
                let frac = (smooth_index - lo_i as f32).clamp(0.0, 1.0);
                let c0 = all_items[filtered_indices[wrap_mod(lo_i, count)]].accent;
                let c1 = all_items[filtered_indices[wrap_mod(lo_i + 1, count)]].accent;
                [
                    c0[0] + (c1[0] - c0[0]) * frac,
                    c0[1] + (c1[1] - c0[1]) * frac,
                    c0[2] + (c1[2] - c0[2]) * frac,
                    1.0,
                ]
            } else {
                preset_accent
            };
            accent_spring.set_target(target_accent);
            accent_spring.step(dt);
            let cur_accent = accent_spring.rgba();

            // Advance Expand state machine if active (zero disk I/O on UI thread).
            let mut expand_finished_reversing = false;
            if let Some(ref mut exp) = expand_state {
                // Poll predecode slot non-blockingly if full-res image wasn't ready at 0 ms.
                if exp.full_img_arc.is_none() {
                    if let Ok(mut guard) = predecoded_new_slot.lock() {
                        if guard.as_ref().is_some_and(|p| {
                            p.new_path.to_string_lossy().eq_ignore_ascii_case(&exp.path.to_string_lossy())
                        }) {
                            if let Some(pre) = guard.take() {
                                if let Some(srv) = create_texture_srv(&dev, &pre.new_img) {
                                    exp.full_srv = Some((srv, pre.new_img.width, pre.new_img.height));
                                }
                                exp.full_img_arc = Some(pre.new_img);
                            }
                        }
                    }
                }

                match exp.phase {
                    ExpandPhase::Growing => {
                        exp.progress_t = (exp.started_at.elapsed().as_secs_f32() / exp.duration_secs).clamp(0.0, 1.0);
                        // Spawn synchronized Progman desktop-layer transition IMMEDIATELY on Frame 0
                        // (t = 0.0) so the area BEHIND the transparent taskbar transforms in 100%
                        // pixel-perfect lockstep with the work-area Picker overlay!
                        if !exp.handoff_spawned {
                            let pre_old = predecoded_old_slot.lock().ok().and_then(|g| g.as_ref().cloned());
                            exp.desktop_ready = spawn_expand_desktop_handoff(ExpandHandoffRequest {
                                active_monitor: mon,
                                all_monitors: all_monitors.to_vec(),
                                target_monitor: exp.target_monitor_override.unwrap_or(cfg.target_monitor),
                                new_path: exp.path.clone(),
                                new_img: exp.full_img_arc.clone(),
                                predecoded_old: pre_old,
                                reduce_motion: cfg.reduce_motion,
                                transition: exp.transition,
                                duration_secs: exp.duration_secs,
                                started_at: exp.started_at,
                                card_origin: Some(exp.card_origin),
                                reveal_new: exp.reveal_new.clone(),
                                we_live_reveal_ms: exp.we_live_reveal_ms,
                            });
                            exp.handoff_spawned = true;
                        }
                        if exp.progress_t >= 0.98 {
                            exp.reveal_new.store(true, Ordering::Release);
                        }
                        if exp.progress_t >= 1.0 {
                            exp.reveal_new.store(true, Ordering::Release);
                            exp.phase = ExpandPhase::WaitDesktop;
                            exp.wait_started = Some(Instant::now());
                        }
                    }
                    ExpandPhase::Reversing => {
                        exp.reverse_spring.step(dt);
                        if exp.reverse_spring.pos <= 0.008 {
                            expand_finished_reversing = true;
                        }
                    }
                    ExpandPhase::WaitDesktop => {
                        exp.reveal_new.store(true, Ordering::Release);
                        if !exp.handoff_spawned {
                            let pre_old = predecoded_old_slot.lock().ok().and_then(|g| g.as_ref().cloned());
                            exp.desktop_ready = spawn_expand_desktop_handoff(ExpandHandoffRequest {
                                active_monitor: mon,
                                all_monitors: all_monitors.to_vec(),
                                target_monitor: exp.target_monitor_override.unwrap_or(cfg.target_monitor),
                                new_path: exp.path.clone(),
                                new_img: exp.full_img_arc.clone(),
                                predecoded_old: pre_old,
                                reduce_motion: cfg.reduce_motion,
                                transition: exp.transition,
                                duration_secs: exp.duration_secs,
                                started_at: exp.started_at,
                                card_origin: Some(exp.card_origin),
                                reveal_new: exp.reveal_new.clone(),
                                we_live_reveal_ms: exp.we_live_reveal_ms,
                            });
                            exp.handoff_spawned = true;
                        }
                        let ready = exp.handoff_spawned
                            && exp.desktop_ready.as_ref().map(|f| f.load(Ordering::Acquire)).unwrap_or(true);
                        let timed_out = exp.wait_started.is_some_and(|w| w.elapsed() >= Duration::from_millis(450));
                        if ready || timed_out {
                            exp.phase = ExpandPhase::SoftReturn;
                            exp.soft_return_start = Some(Instant::now());
                        }
                    }
                    ExpandPhase::SoftReturn => {
                        let sr_dur = if cfg.reduce_motion {
                            REDUCE_MOTION_DURATION_SECS
                        } else {
                            0.10
                        };
                        let st = exp
                            .soft_return_start
                            .map(|s| (s.elapsed().as_secs_f32() / sr_dur).clamp(0.0, 1.0))
                            .unwrap_or(1.0);
                        if st >= 1.0 {
                            running = false;
                        }
                    }
                }
            }
            if expand_finished_reversing {
                expand_state = None;
            }

            if let Some(ref mut ta) = throw_anim {
                ta.spring.step(dt);
                if ta.spring.pos >= 0.985 {
                    throw_anim = None;
                }
            }

            // Build carousel poses (with Open shrink + outward stagger, continuous poses, and smooth hover lift).
            drawn_slots.clear();
            let full_open_pose = CardPose {
                x: wf * 0.5,
                y: hf * 0.5,
                w: wf,
                h: hf,
                scale: 1.0,
                rot: 0.0,
                skew_x: 0.0,
                tilt_y: 0.0,
                corner_rad: 0.0,
                border_px: 0.0,
                opacity: 1.0,
                depth_dim: 1.0,
                z: 260,
                is_hero: true,
                hero_weight: 1.0,
            };

            if count > 0 && expand_state.is_none() {
                let vis_count = visible_slot_count(cfg.picker_style, count).max(
                    if morph_t < 0.99 {
                        visible_slot_count(prev_style, count)
                    } else {
                        0
                    },
                );
                let base_anchor = (smooth_index + 0.5).floor() as i32;
                let frac = smooth_index - base_anchor as f32;

                // Pre-determine hovered side card cleanly for smooth spring lift
                let mut hovered_item: Option<(usize, i32)> = None;
                if !drag_active && closing_since.is_none() && !cfg.reduce_motion {
                    for s in 0..vis_count {
                        let rel = slot_to_rel_step(s);
                        if count < vis_count && rel.unsigned_abs() as usize > count / 2 {
                            continue;
                        }
                        let f_idx = wrap_mod(base_anchor + rel, count);
                        let item_idx = filtered_indices[f_idx];
                        let offset = rel as f32 - frac;
                        let p = compute_style_pose(
                            cfg.picker_style,
                            cfg.card_edges,
                            offset,
                            cx,
                            cy,
                            wf,
                            stage_avail_h,
                            dpi,
                            radius_card,
                        );
                        if !p.is_hero {
                            let hw = p.w * p.scale * 0.5;
                            let hh = p.h * p.scale * 0.5;
                            let dx = mouse_x - p.x - (mouse_y - p.y) * p.skew_x;
                            let dy = mouse_y - p.y;
                            if dx.abs() <= hw
                                && dy.abs() <= hh
                                && hovered_item.map(|(_, z)| p.z >= z).unwrap_or(true)
                            {
                                hovered_item = Some((item_idx, p.z));
                            }
                        }
                    }
                }
                let hovered_idx = hovered_item.map(|(idx, _)| idx);

                for s in 0..vis_count {
                    let rel = slot_to_rel_step(s);
                    if count < vis_count && rel.unsigned_abs() as usize > count / 2 {
                        continue;
                    }
                    let f_idx = wrap_mod(base_anchor + rel, count);
                    let item_idx = filtered_indices[f_idx];
                    let offset = rel as f32 - frac;

                    let cur_pose = compute_style_pose(
                        cfg.picker_style,
                        cfg.card_edges,
                        offset,
                        cx,
                        cy,
                        wf,
                        stage_avail_h,
                        dpi,
                        radius_card,
                    );
                    let mut pose = if morph_t < 0.999 && prev_style != cfg.picker_style {
                        let old_pose = compute_style_pose(
                            prev_style,
                            cfg.card_edges,
                            offset,
                            cx,
                            cy,
                            wf,
                            stage_avail_h,
                            dpi,
                            radius_card,
                        );
                        CardPose::lerp(old_pose, cur_pose, morph_t)
                    } else {
                        cur_pose
                    };

                    // Signature Moment 1 (OPEN):
                    // - When the center card IS the user's actual live desktop wallpaper (Local mode,
                    //   WE not covering it), shrink it seamlessly from full screen into the center card.
                    // - Otherwise (Wallpaper Engine, Wallhaven, or a folder without the current desktop
                    //   wallpaper), NEVER fake a full-screen zoom-out of a different image: lift in calmly!
                    let use_fullscreen_zoom_open =
                        cfg.source_mode == SourceMode::Local && open_focused_current_wp && !we_running_on_open;
                    if !cfg.reduce_motion && p_open < 0.999 {
                        if rel == 0 {
                            if use_fullscreen_zoom_open {
                                pose = CardPose::lerp(full_open_pose, pose, p_open);
                                let entry_a = ease_out_cubic((p_open / 0.18).min(1.0));
                                pose.opacity *= entry_a;
                            } else {
                                let lift_ease = ease_out_cubic(p_open);
                                pose.scale *= 0.90 + 0.10 * lift_ease;
                                pose.y += (16.0 * dpi) * (1.0 - lift_ease);
                                pose.opacity *= ease_out_cubic((p_open / 0.55).min(1.0));
                            }
                            pose.z = 260;
                        } else {
                            let k = rel.unsigned_abs() as f32;
                            let stagger = ((k - 1.0) * 0.055).min(0.28);
                            let side_p = ((p_open - stagger) / (1.0 - stagger)).clamp(0.0, 1.0);
                            let side_ease = ease_out_cubic(side_p);
                            pose.x = cx + (pose.x - cx) * (0.28 + 0.72 * side_ease);
                            pose.scale *= 0.84 + 0.16 * side_ease;
                            pose.opacity *= side_ease;
                            pose.z = pose.z.min(210);
                        }
                    }

                    // Quiet hover lift driven by shared critically damped spring (no pop!)
                    let target_h = if hovered_idx == Some(item_idx) && !pose.is_hero { 1.0 } else { 0.0 };
                    let h_sp = &mut all_items[item_idx].hover_spring;
                    h_sp.set_target(target_h);
                    h_sp.step(dt);
                    let h_lift = if cfg.reduce_motion { 0.0 } else { h_sp.pos.clamp(0.0, 1.0) };
                    if h_lift > 0.001 && peek_p < 0.05 {
                        pose.scale *= 1.0 + 0.028 * h_lift;
                        pose.y -= (2.5 * ui_s).min(3.0) * h_lift;
                        pose.depth_dim = (pose.depth_dim + 0.14 * h_lift).min(1.0);
                        pose.opacity = (pose.opacity + 0.12 * h_lift).min(1.0);
                    }

                    // Feature 1 (Peek): smoothly expand center card to full screen while side cards drift & fade.
                    if peek_p > 0.002 {
                        if rel == 0 {
                            pose = CardPose::lerp(pose, full_open_pose, peek_p);
                            pose.z = 270;
                        } else {
                            let drift_dir = if pose.x < cx { -1.0 } else { 1.0 };
                            pose.x += drift_dir * (85.0 * dpi) * peek_p;
                            pose.opacity *= (1.0 - peek_p * 1.35).clamp(0.0, 1.0);
                        }
                    }

                    drawn_slots.push(DrawnSlot { pose, item_idx, rel_step: rel, offset });
                }
            }

            drawn_slots.sort_by_key(|s| s.pose.z);

            let clear = [0.0f32, 0.0, 0.0, 0.0];
            ctx.ClearRenderTargetView(&rtv, &clear);

            let vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: wf,
                Height: hf,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            ctx.RSSetViewports(Some(&[vp]));
            ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            ctx.OMSetBlendState(&blend, None, 0xFFFFFFFF);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            ctx.VSSetShader(&vs, None);
            ctx.PSSetShader(&ps, None);
            ctx.PSSetSamplers(0, Some(&[Some(sampler.clone())]));
            ctx.VSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(cb.clone())]));

            // Compute unified backdrop & chrome visibility alphas across Open, Dismiss, and Expand.
            let (backdrop_alpha, chrome_alpha) = if let Some(ref exp) = expand_state {
                match exp.phase {
                    ExpandPhase::Growing => {
                        let bg_a = 1.0 - ease_out_cubic((exp.progress_t / 0.64).clamp(0.0, 1.0));
                        let ch_a = 1.0 - ease_out_cubic((exp.progress_t / 0.36).clamp(0.0, 1.0));
                        (bg_a, ch_a)
                    }
                    ExpandPhase::Reversing => {
                        let rb = exp.reverse_spring.pos.clamp(0.0, 1.0);
                        (1.0 - ease_out_cubic(rb * 0.85), 1.0 - ease_out_cubic((rb * 1.4).min(1.0)))
                    }
                    ExpandPhase::WaitDesktop | ExpandPhase::SoftReturn => (0.0, 0.0),
                }
            } else {
                let use_fs_zoom_now =
                    cfg.source_mode == SourceMode::Local && open_focused_current_wp && !we_running_on_open;
                let ch_open = if cfg.reduce_motion {
                    1.0
                } else if use_fs_zoom_now {
                    // Delay chrome entry slightly until the shrinking current wallpaper clears header/footer
                    ease_out_cubic(((p_open - 0.36) / 0.64).clamp(0.0, 1.0))
                } else {
                    ease_out_cubic(((p_open - 0.08) / 0.92).clamp(0.0, 1.0))
                };
                let peek_hide = (1.0 - peek_p * 1.45).clamp(0.0, 1.0);
                (open_ease * peek_hide, ch_open * dismiss_alpha * peek_hide)
            };

            // Unified solid/dimmed theme-aware backdrop pass (skipped once Expand reaches WaitDesktop / SoftReturn!)
            if backdrop_alpha > 0.002 {
                let bg_cb = CardCB {
                    viewport_size: [wf, hf],
                    center_px: [wf * 0.5, hf * 0.5],
                    half_size_px: [wf * 0.5, hf * 0.5],
                    uv_scale: [1.0, 1.0],
                    rotation_rad: 0.0,
                    skew_x: 0.0,
                    tilt_y: 0.0,
                    corner_rad_px: 0.0,
                    opacity: chrome_theme.backdrop_alpha * backdrop_alpha,
                    border_px: 0.0,
                    depth_dim: 1.0,
                    shadow_strength: 0.0,
                    border_color: [
                        chrome_theme.backdrop_rgb[0],
                        chrome_theme.backdrop_rgb[1],
                        chrome_theme.backdrop_rgb[2],
                        1.0,
                    ],
                    pass_mode: 1.0,
                    backdrop_dim: 0.0,
                    uv_offset: [0.0, 0.0],
                    wp_pos_mode: 0.0,
                    light_pos_norm: [0.0, 0.0],
                    sheen_strength: 0.0,
                };
                ctx.UpdateSubresource(&cb, 0, None, &bg_cb as *const _ as *const _, 0, 0);
                ctx.PSSetShaderResources(0, Some(&[Some(dummy_srv.clone())]));
                ctx.Draw(4, 0);
            }

            // Card Pass: either Signature Moment 3 (Expand) or Carousel (Open / Scroll / Hover).
            let is_clean_edges = cfg.card_edges == CardEdges::Clean;
            if let Some(ref exp) = expand_state {
                // 3a. Side cards drift outward and fade smoothly (still ~45% visible at 150 ms, gone by 280 ms).
                let side_t = match exp.phase {
                    ExpandPhase::Growing => (exp.progress_t / 0.56).clamp(0.0, 1.0),
                    ExpandPhase::Reversing => (exp.reverse_spring.pos.clamp(0.0, 1.0) * 1.4).clamp(0.0, 1.0),
                    ExpandPhase::WaitDesktop | ExpandPhase::SoftReturn => 1.0,
                };
                let side_smooth = side_t * side_t * (3.0 - 2.0 * side_t);
                let side_alpha = 1.0 - side_smooth;
                if side_alpha > 0.005 {
                    for &(item_idx, sp, off) in &exp.side_snapshots {
                        if let Some(it) = all_items.get(item_idx) {
                            let drift_dir = if sp.x < exp.start_pose.x { -1.0 } else { 1.0 };
                            let dist_w = 0.75 + 0.25 * off.abs().min(4.0);
                            let drift_x = drift_dir * (110.0 * dpi * dist_w) * ease_out_cubic(side_t);
                            let sc = sp.scale * (1.0 - 0.08 * side_smooth);
                            let hw = (sp.w * sc * 0.5).max(8.0);
                            let hh = (sp.h * sc * 0.5).max(8.0);
                            let (tex_srv, uv_sc) = if let Some(ref srv) = it.srv {
                                (srv.clone(), uv_scale_uniform_to_fill((hw * 2.0) as u32, (hh * 2.0) as u32, it.img_w, it.img_h))
                            } else {
                                (placeholder_srv.clone(), [1.0, 1.0])
                            };
                            let slack_x = ((1.0 - uv_sc[0]) * 0.5).max(0.0);
                            let parallax_x = (-off * 0.042).clamp(-slack_x * 0.82, slack_x * 0.82) * side_alpha;
                            let card_cb = CardCB {
                                viewport_size: [wf, hf],
                                center_px: [sp.x + drift_x, sp.y],
                                half_size_px: [hw, hh],
                                uv_scale: uv_sc,
                                rotation_rad: sp.rot.to_radians(),
                                skew_x: sp.skew_x,
                                tilt_y: sp.tilt_y,
                                corner_rad_px: sp.corner_rad,
                                opacity: sp.opacity * side_alpha,
                                border_px: sp.border_px * side_alpha,
                                depth_dim: sp.depth_dim,
                                shadow_strength: (if is_clean_edges { 0.09 } else { 0.22 }) * side_alpha,
                                border_color: [chrome_theme.border.0, chrome_theme.border.1, chrome_theme.border.2, 0.45],
                                pass_mode: 0.0,
                                backdrop_dim: 0.0,
                                uv_offset: [parallax_x, 0.0],
                                wp_pos_mode: 0.0,
                                light_pos_norm: [0.0, 0.0],
                            sheen_strength: 0.0,
                            };
                            ctx.UpdateSubresource(&cb, 0, None, &card_cb as *const _ as *const _, 0, 0);
                            ctx.PSSetShaderResources(0, Some(&[Some(tex_srv)]));
                            ctx.Draw(4, 0);
                        }
                    }
                }

                // 3b. Unified Card-Origin Transition Shader (ALL 7 effects start from exact selected card,
                // strictly bounded to `mon.work` so it NEVER draws over the taskbar, while Progman runs
                // the identical shader in lockstep underneath the transparent taskbar!).
                let tr_eased = match exp.phase {
                    ExpandPhase::Growing => {
                        if exp.transition == TransitionKind::Expand {
                            expand_bezier(exp.progress_t)
                        } else {
                            ease_out_cubic(exp.progress_t)
                        }
                    }
                    ExpandPhase::Reversing => exp.reverse_spring.pos.clamp(0.0, 1.0),
                    ExpandPhase::WaitDesktop | ExpandPhase::SoftReturn => 1.0,
                };
                let hero_opacity = if exp.phase == ExpandPhase::SoftReturn {
                    let sr_dur = if cfg.reduce_motion {
                        REDUCE_MOTION_DURATION_SECS
                    } else {
                        0.10
                    };
                    let st = exp
                        .soft_return_start
                        .map(|s| (s.elapsed().as_secs_f32() / sr_dur).clamp(0.0, 1.0))
                        .unwrap_or(1.0);
                    let smooth_st = st * st * (3.0 - 2.0 * st);
                    1.0 - smooth_st
                } else {
                    1.0
                };

                if hero_opacity > 0.002 {
                    let (tex_srv, tex_w, tex_h) = if let Some((ref srv, tw, th)) = exp.full_srv {
                        (srv.clone(), tw, th)
                    } else if let Some(it) = exp.item_idx.and_then(|i| all_items.get(i)) {
                        if let Some(ref srv) = it.srv {
                            (srv.clone(), it.img_w, it.img_h)
                        } else {
                            (placeholder_srv.clone(), 1, 1)
                        }
                    } else {
                        (placeholder_srv.clone(), 1, 1)
                    };
                    let new_uv_full = uv_scale_uniform_to_fill(
                        mon.width() as u32,
                        mon.height() as u32,
                        tex_w,
                        tex_h,
                    );
                    let mode_f = if cfg.reduce_motion {
                        7.0
                    } else {
                        (exp.transition as u32) as f32
                    };
                    let tcb = TransitionCB::from_card(
                        tr_eased,
                        mode_f,
                        mon_aspect,
                        [1.0, 1.0],
                        new_uv_full,
                        exp.card_origin,
                        true,
                        hero_opacity,
                        sub_origin_uv,
                        sub_size_uv,
                    );
                    ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                    ctx.VSSetShader(&trans_vs, None);
                    ctx.PSSetShader(&trans_ps, None);
                    ctx.PSSetConstantBuffers(0, Some(&[Some(trans_cb.clone())]));
                    ctx.UpdateSubresource(&trans_cb, 0, None, &tcb as *const _ as *const _, 0, 0);
                    ctx.PSSetShaderResources(0, Some(&[Some(dummy_srv.clone()), Some(tex_srv)]));
                    ctx.Draw(3, 0);
                    // Restore card shader pipeline state for any remaining draws (e.g. ThrowAnim)
                    ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
                    ctx.VSSetShader(&vs, None);
                    ctx.PSSetShader(&ps, None);
                    ctx.PSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
                }

                // Feature 3 (Monitor Throw): flying card ghost gliding smoothly toward target monitor bezel
                if let Some(ref ta) = throw_anim {
                    if let Some(it) = all_items.get(ta.item_idx) {
                        let tp = ta.spring.pos.clamp(0.0, 1.0);
                        let fly_x = ta.start_pose.x + ta.dir_x * (wf * 0.68) * tp;
                        let fly_y = ta.start_pose.y + ta.dir_y * (hf * 0.35) * tp - (28.0 * dpi) * (tp * std::f32::consts::PI).sin();
                        let fly_sc = ta.start_pose.scale * (1.06 - 0.18 * tp);
                        let hw = (ta.start_pose.w * fly_sc * 0.5).max(8.0);
                        let hh = (ta.start_pose.h * fly_sc * 0.5).max(8.0);
                        let (tex_srv, uv_sc) = if let Some(ref srv) = it.srv {
                            (srv.clone(), uv_scale_uniform_to_fill((hw * 2.0) as u32, (hh * 2.0) as u32, it.img_w, it.img_h))
                        } else {
                            (placeholder_srv.clone(), [1.0, 1.0])
                        };
                        let fly_cb = CardCB {
                            viewport_size: [wf, hf],
                            center_px: [fly_x, fly_y],
                            half_size_px: [hw, hh],
                            uv_scale: uv_sc,
                            rotation_rad: (ta.dir_x * 6.5 * tp).to_radians(),
                            skew_x: ta.start_pose.skew_x * (1.0 - tp),
                            tilt_y: 0.0,
                            corner_rad_px: ta.start_pose.corner_rad,
                            opacity: (1.0 - tp * tp).clamp(0.0, 1.0),
                            border_px: ta.start_pose.border_px,
                            depth_dim: 1.0,
                            shadow_strength: 0.24 * (1.0 - tp),
                            border_color: [cur_accent[0], cur_accent[1], cur_accent[2], 0.85],
                            pass_mode: 0.0,
                            backdrop_dim: 0.0,
                            uv_offset: [0.0, 0.0],
                            wp_pos_mode: 0.0,
                            light_pos_norm: [0.0, 0.0],
                            sheen_strength: 0.0,
                        };
                        ctx.UpdateSubresource(&cb, 0, None, &fly_cb as *const _ as *const _, 0, 0);
                        ctx.PSSetShaderResources(0, Some(&[Some(tex_srv)]));
                        ctx.Draw(4, 0);
                    }
                }
            } else {
                // During the first ~1 ms while local directory scan finishes, shrink the live
                // current wallpaper ONLY if it actually lives in the active local folder and WE isn't covering it.
                if drawn_slots.is_empty()
                    && matches!(load_state, LoadState::Loading)
                    && expected_local_wp_in_folder
                    && !cfg.reduce_motion
                    && p_open < 0.99
                {
                    if let Some((ref sharp_srv, sw, sh, _, _)) = sharp_backdrop {
                        let hero_pose = compute_style_pose(
                            cfg.picker_style,
                            cfg.card_edges,
                            0.0,
                            cx,
                            cy,
                            wf,
                            stage_avail_h,
                            dpi,
                            radius_card,
                        );
                        let p = CardPose::lerp(full_open_pose, hero_pose, p_open);
                        let entry_a = ease_out_cubic((p_open / 0.18).min(1.0)) * dismiss_alpha;
                        let hw = (p.w * p.scale * 0.5).max(8.0);
                        let hh = (p.h * p.scale * 0.5).max(8.0);
                        let uv_sc = uv_scale_uniform_to_fill((hw * 2.0) as u32, (hh * 2.0) as u32, sw, sh);
                        let card_cb = CardCB {
                            viewport_size: [wf, hf],
                            center_px: [p.x, p.y],
                            half_size_px: [hw, hh],
                            uv_scale: uv_sc,
                            rotation_rad: 0.0,
                            skew_x: p.skew_x,
                            tilt_y: 0.0,
                            corner_rad_px: p.corner_rad,
                            opacity: entry_a,
                            border_px: p.border_px,
                            depth_dim: 1.0,
                            shadow_strength: if is_clean_edges { 0.18 } else { 0.38 },
                            border_color: [cur_accent[0], cur_accent[1], cur_accent[2], 0.78],
                            pass_mode: 0.0,
                            backdrop_dim: 0.0,
                            uv_offset: [0.0, 0.0],
                            wp_pos_mode: 0.0,
                            light_pos_norm: [0.0, 0.0],
                            sheen_strength: 0.0,
                        };
                        ctx.UpdateSubresource(&cb, 0, None, &card_cb as *const _ as *const _, 0, 0);
                        ctx.PSSetShaderResources(0, Some(&[Some(sharp_srv.clone())]));
                        ctx.Draw(4, 0);
                    }
                }

                // Normal Carousel Card Pass: center-cropped + subtle internal parallax + continuous shadow/border.
                let dismiss_scale = if closing_since.is_some() && !reverse_open_on_close && !cfg.reduce_motion {
                    0.95 + 0.05 * dismiss_alpha
                } else {
                    1.0
                };
                for ds in &drawn_slots {
                    let it = &all_items[ds.item_idx];
                    let p = ds.pose;
                    let final_scale = p.scale * dismiss_scale;
                    let half_w = (p.w * final_scale * 0.5).max(8.0);
                    let half_h = (p.h * final_scale * 0.5).max(8.0);

                    let (tex_srv, uv_sc) = if ds.rel_step == 0 && peek_p > 0.05 {
                        if let Some((ref pp, ref psrv, pw, ph)) = peek_full_srv {
                            if *pp == it.full_path {
                                let uv = uv_scale_uniform_to_fill((half_w * 2.0) as u32, (half_h * 2.0) as u32, pw, ph);
                                (psrv.clone(), uv)
                            } else if let Some(ref srv) = it.srv {
                                let uv = uv_scale_uniform_to_fill((half_w * 2.0) as u32, (half_h * 2.0) as u32, it.img_w, it.img_h);
                                (srv.clone(), uv)
                            } else {
                                (placeholder_srv.clone(), [1.0, 1.0])
                            }
                        } else if let Some(ref srv) = it.srv {
                            let uv = uv_scale_uniform_to_fill((half_w * 2.0) as u32, (half_h * 2.0) as u32, it.img_w, it.img_h);
                            (srv.clone(), uv)
                        } else {
                            (placeholder_srv.clone(), [1.0, 1.0])
                        }
                    } else if ds.rel_step == 0
                        && !cfg.reduce_motion
                        && cfg.source_mode == SourceMode::Local
                        && open_focused_current_wp
                        && !we_running_on_open
                        && it.srv.is_none()
                    {
                        // Center card IS the current desktop wallpaper: show `sharp_backdrop` while its
                        // thumbnail uploads so Frame 1-2 never flash a blank card or swap to a wrong image!
                        if let Some((ref sharp_srv, sw, sh, _, _)) = sharp_backdrop {
                            let uv = uv_scale_uniform_to_fill((half_w * 2.0) as u32, (half_h * 2.0) as u32, sw, sh);
                            (sharp_srv.clone(), uv)
                        } else {
                            (placeholder_srv.clone(), [1.0, 1.0])
                        }
                    } else if let Some(ref srv) = it.srv {
                        let uv = uv_scale_uniform_to_fill(
                            (half_w * 2.0) as u32,
                            (half_h * 2.0) as u32,
                            it.img_w,
                            it.img_h,
                        );
                        (srv.clone(), uv)
                    } else {
                        (placeholder_srv.clone(), [1.0, 1.0])
                    };

                    // Subtle internal parallax inside cropped cards (zero when centered or reduce_motion).
                    let slack_x = ((1.0 - uv_sc[0]) * 0.5).max(0.0);
                    let parallax_x = if !cfg.reduce_motion {
                        (-ds.offset * 0.042).clamp(-slack_x * 0.82, slack_x * 0.82) * p_open
                    } else {
                        0.0
                    };

                    let hw_blend = p.hero_weight;
                    let border_col = if p.border_px <= 0.05 {
                        [0.0; 4]
                    } else {
                        let br = chrome_theme.border.0 + (cur_accent[0] - chrome_theme.border.0) * hw_blend;
                        let bg = chrome_theme.border.1 + (cur_accent[1] - chrome_theme.border.1) * hw_blend;
                        let bb = chrome_theme.border.2 + (cur_accent[2] - chrome_theme.border.2) * hw_blend;
                        let ba = 0.45 + (0.78 - 0.45) * hw_blend;
                        [br, bg, bb, ba]
                    };

                    let shadow_strength = (if is_clean_edges {
                        0.09 + (0.18 - 0.09) * hw_blend
                    } else {
                        0.22 + (0.38 - 0.22) * hw_blend
                    }) * (1.0 - peek_p);

                    let (mut tilt_y_val, mut rot_deg, mut center_y_val, light_pos, sheen_val) =
                        (p.tilt_y, p.rot, p.y, [0.0_f32, 0.0_f32], 0.0_f32);
                    if ds.rel_step == 0 && p.hero_weight > 0.5 && peek_p < 0.05 {
                        let polish_on = cfg.subtle_card_polish
                            && !cfg.reduce_motion
                            && !drag_active
                            && closing_since.is_none()
                            && expand_state.is_none();
                        let (tx, ty, ts) = if polish_on {
                            let dx = (mouse_x - p.x) / half_w.max(1.0);
                            let dy = (mouse_y - p.y) / half_h.max(1.0);
                            if dx.abs() <= 1.0 && dy.abs() <= 1.0 {
                                (dx.clamp(-1.0, 1.0), dy.clamp(-1.0, 1.0), 1.0)
                            } else {
                                (0.0, 0.0, 0.0)
                            }
                        } else {
                            (0.0, 0.0, 0.0)
                        };
                        hero_tilt_x.set_target(tx);
                        hero_tilt_y.set_target(ty);
                        hero_sheen.set_target(ts);
                        hero_tilt_x.step(dt);
                        hero_tilt_y.step(dt);
                        hero_sheen.step(dt);
                        let sh = hero_sheen.pos.clamp(0.0, 1.0);
                        if sh > 0.001 {
                            tilt_y_val += hero_tilt_x.pos * 0.14 * sh;
                            rot_deg += hero_tilt_x.pos * hero_tilt_y.pos * 0.85 * sh;
                            center_y_val -= 1.8 * ui_s * sh;
                        }
                        let card_cb = CardCB {
                            viewport_size: [wf, hf],
                            center_px: [p.x, center_y_val],
                            half_size_px: [half_w, half_h],
                            uv_scale: uv_sc,
                            rotation_rad: rot_deg.to_radians(),
                            skew_x: p.skew_x,
                            tilt_y: tilt_y_val,
                            corner_rad_px: p.corner_rad,
                            opacity: p.opacity * dismiss_alpha,
                            border_px: p.border_px,
                            depth_dim: p.depth_dim,
                            shadow_strength,
                            border_color: border_col,
                            pass_mode: 0.0,
                            backdrop_dim: 0.0,
                            uv_offset: [parallax_x, 0.0],
                            wp_pos_mode: 0.0,
                            light_pos_norm: [hero_tilt_x.pos, hero_tilt_y.pos],
                            sheen_strength: 0.068 * sh,
                        };
                        ctx.UpdateSubresource(&cb, 0, None, &card_cb as *const _ as *const _, 0, 0);
                        ctx.PSSetShaderResources(0, Some(&[Some(tex_srv)]));
                        ctx.Draw(4, 0);
                        continue;
                    }

                    let card_cb = CardCB {
                        viewport_size: [wf, hf],
                        center_px: [p.x, center_y_val],
                        half_size_px: [half_w, half_h],
                        uv_scale: uv_sc,
                        rotation_rad: rot_deg.to_radians(),
                        skew_x: p.skew_x,
                        tilt_y: tilt_y_val,
                        corner_rad_px: p.corner_rad,
                        opacity: p.opacity * dismiss_alpha,
                        border_px: p.border_px,
                        depth_dim: p.depth_dim,
                        shadow_strength,
                        border_color: border_col,
                        pass_mode: 0.0,
                        backdrop_dim: 0.0,
                        uv_offset: [parallax_x, 0.0],
                        wp_pos_mode: 0.0,
                        light_pos_norm: light_pos,
                        sheen_strength: sheen_val,
                    };
                    ctx.UpdateSubresource(&cb, 0, None, &card_cb as *const _ as *const _, 0, 0);
                    ctx.PSSetShaderResources(0, Some(&[Some(tex_srv)]));
                    ctx.Draw(4, 0);
                }

                // Feature 3 (Monitor Throw): flying card ghost gliding smoothly toward target monitor bezel
                if let Some(ref ta) = throw_anim {
                    if let Some(it) = all_items.get(ta.item_idx) {
                        let tp = ta.spring.pos.clamp(0.0, 1.0);
                        let fly_x = ta.start_pose.x + ta.dir_x * (wf * 0.68) * tp;
                        let fly_y = ta.start_pose.y + ta.dir_y * (hf * 0.35) * tp - (28.0 * dpi) * (tp * std::f32::consts::PI).sin();
                        let fly_sc = ta.start_pose.scale * (1.06 - 0.18 * tp);
                        let hw = (ta.start_pose.w * fly_sc * 0.5).max(8.0);
                        let hh = (ta.start_pose.h * fly_sc * 0.5).max(8.0);
                        let (tex_srv, uv_sc) = if let Some(ref srv) = it.srv {
                            (srv.clone(), uv_scale_uniform_to_fill((hw * 2.0) as u32, (hh * 2.0) as u32, it.img_w, it.img_h))
                        } else {
                            (placeholder_srv.clone(), [1.0, 1.0])
                        };
                        let fly_cb = CardCB {
                            viewport_size: [wf, hf],
                            center_px: [fly_x, fly_y],
                            half_size_px: [hw, hh],
                            uv_scale: uv_sc,
                            rotation_rad: (ta.dir_x * 6.5 * tp).to_radians(),
                            skew_x: ta.start_pose.skew_x * (1.0 - tp),
                            tilt_y: 0.0,
                            corner_rad_px: ta.start_pose.corner_rad,
                            opacity: (1.0 - tp * tp).clamp(0.0, 1.0),
                            border_px: ta.start_pose.border_px,
                            depth_dim: 1.0,
                            shadow_strength: 0.24 * (1.0 - tp),
                            border_color: [cur_accent[0], cur_accent[1], cur_accent[2], 0.85],
                            pass_mode: 0.0,
                            backdrop_dim: 0.0,
                            uv_offset: [0.0, 0.0],
                            wp_pos_mode: 0.0,
                            light_pos_norm: [0.0, 0.0],
                            sheen_strength: 0.0,
                        };
                        ctx.UpdateSubresource(&cb, 0, None, &fly_cb as *const _ as *const _, 0, 0);
                        ctx.PSSetShaderResources(0, Some(&[Some(tex_srv)]));
                        ctx.Draw(4, 0);
                    }
                }
            }

            ctx.OMSetRenderTargets(None, None);
            ctx.Flush();

            // Direct2D / DirectWrite crisp chrome pass (skipped completely once Expand fades chrome out).
            if chrome_alpha > 0.01 {
            let shadow_strength = chrome_theme.shadow_alpha;
            let open_ease = chrome_alpha;
            brush_surface.SetColor(&D2D1_COLOR_F { r: chrome_theme.surface.0, g: chrome_theme.surface.1, b: chrome_theme.surface.2, a: chrome_theme.surface_alpha * open_ease });
            brush_border.SetColor(&D2D1_COLOR_F { r: chrome_theme.border.0, g: chrome_theme.border.1, b: chrome_theme.border.2, a: chrome_theme.border_alpha * open_ease });
            brush_text.SetColor(&D2D1_COLOR_F { r: chrome_theme.text.0, g: chrome_theme.text.1, b: chrome_theme.text.2, a: 0.98 * open_ease });
            brush_muted.SetColor(&D2D1_COLOR_F { r: chrome_theme.muted.0, g: chrome_theme.muted.1, b: chrome_theme.muted.2, a: 0.92 * open_ease });
            brush_accent.SetColor(&D2D1_COLOR_F { r: cur_accent[0], g: cur_accent[1], b: cur_accent[2], a: 0.90 * open_ease });
            brush_accent_fill.SetColor(&D2D1_COLOR_F { r: cur_accent[0], g: cur_accent[1], b: cur_accent[2], a: 0.24 * open_ease });
            brush_hover_fill.SetColor(&D2D1_COLOR_F { r: chrome_theme.hover_rgb.0, g: chrome_theme.hover_rgb.1, b: chrome_theme.hover_rgb.2, a: chrome_theme.hover_alpha * open_ease });

            d2d_rt.BeginDraw();

            // 0a. Clear, calm accent focus indicator capsule centered below the focused hero card.
            if let Some(hero) = drawn_slots.iter().find(|s| s.rel_step == 0 && s.pose.opacity > 0.35) {
                let p = hero.pose;
                let fs = p.scale * (0.95 + 0.05 * open_ease);
                let pill_w = (36.0 * ui_s).min(p.w * fs * 0.28).max(20.0 * ui_s);
                let pill_h = 3.5 * ui_s;
                let py = p.y + p.h * fs * 0.5 + 10.0 * ui_s;
                if py + pill_h < bottom_meta_rect.top - 4.0 * ui_s {
                    let fr = D2D_RECT_F {
                        left: p.x - pill_w * 0.5,
                        top: py,
                        right: p.x + pill_w * 0.5,
                        bottom: py + pill_h,
                    };
                    let frr = D2D1_ROUNDED_RECT {
                        rect: fr,
                        radiusX: pill_h * 0.5,
                        radiusY: pill_h * 0.5,
                    };
                    d2d_rt.FillRoundedRectangle(&frr, &brush_accent);
                }
            }

            // 0b. Clear favorite star marker badge on every visible favorited card (subtle top-right pill).
            let star_u16: Vec<u16> = "★".encode_utf16().collect();
            for ds in &drawn_slots {
                let it = &all_items[ds.item_idx];
                if it.is_online || ds.pose.opacity < 0.22 {
                    continue;
                }
                let fav_key = if it.is_we {
                    it.we_project_json.to_string_lossy()
                } else {
                    it.full_path.to_string_lossy()
                };
                if !cfg.is_favorite(&fav_key) {
                    continue;
                }
                let p = ds.pose;
                let fs = p.scale * (0.95 + 0.05 * open_ease);
                let hw = p.w * fs * 0.5;
                let hh = p.h * fs * 0.5;
                let badge_r = (12.0 * ui_s * fs.clamp(0.70, 1.0)).max(8.0);
                let pad_in = 10.0 * ui_s * fs.clamp(0.75, 1.0);
                let bx = p.x + hw - pad_in - badge_r - hh * p.skew_x * 0.72;
                let by = p.y - hh + pad_in + badge_r;
                let a = (p.opacity * open_ease).clamp(0.0, 1.0);
                brush_shadow.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.42 * a });
                d2d_rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: bx, y: by + 1.5 * ui_s },
                        radiusX: badge_r + 1.0 * ui_s,
                        radiusY: badge_r + 1.0 * ui_s,
                    },
                    &brush_shadow,
                );
                brush_surface.SetColor(&D2D1_COLOR_F { r: chrome_theme.surface.0, g: chrome_theme.surface.1, b: chrome_theme.surface.2, a: 0.86 * a });
                d2d_rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: bx, y: by },
                        radiusX: badge_r,
                        radiusY: badge_r,
                    },
                    &brush_surface,
                );
                brush_star.SetColor(&D2D1_COLOR_F { r: 0.96, g: 0.79, b: 0.42, a: 0.98 * a });
                let sr = D2D_RECT_F {
                    left: bx - badge_r,
                    top: by - badge_r - 0.5 * ui_s,
                    right: bx + badge_r,
                    bottom: by + badge_r,
                };
                d2d_rt.DrawText(
                    &star_u16,
                    &fmt_hint_key,
                    &sr,
                    &brush_star,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            brush_surface.SetColor(&D2D1_COLOR_F { r: chrome_theme.surface.0, g: chrome_theme.surface.1, b: chrome_theme.surface.2, a: chrome_theme.surface_alpha * open_ease });

            // 1. Centered top clock header: large spaced day name, date, time with soft shadow.
            let day_w: Vec<u16> = clock_header.0.encode_utf16().collect();
            let date_w: Vec<u16> = clock_header.1.encode_utf16().collect();
            let time_w: Vec<u16> = clock_header.2.encode_utf16().collect();
            draw_text_soft_shadow(
                &d2d_rt,
                &day_w,
                &fmt_day,
                day_rect,
                &brush_text,
                &brush_shadow,
                ui_s,
                shadow_strength * open_ease,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
            draw_text_soft_shadow(
                &d2d_rt,
                &date_w,
                &fmt_date,
                date_rect,
                &brush_text,
                &brush_shadow,
                ui_s * 0.85,
                shadow_strength * open_ease,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
            draw_text_soft_shadow(
                &d2d_rt,
                &time_w,
                &fmt_time,
                time_rect,
                &brush_text,
                &brush_shadow,
                ui_s * 0.82,
                shadow_strength * 0.92 * open_ease,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );

            // 2. Clickable search box under the clock (soft shadow so it lifts cleanly off bright wallpapers).
            let ctrl_rad = (10.0 * ui_s).min(radius_ctrl);
            draw_rounded_soft_shadow(&d2d_rt, search_rect, ctrl_rad, &brush_shadow, ui_s, shadow_strength * 0.65 * open_ease);
            let search_rr = D2D1_ROUNDED_RECT { rect: search_rect, radiusX: ctrl_rad, radiusY: ctrl_rad };
            d2d_rt.FillRoundedRectangle(&search_rr, &brush_surface);
            if !is_searching && rect_contains(search_rect, mouse_x, mouse_y) {
                d2d_rt.FillRoundedRectangle(&search_rr, &brush_hover_fill);
            }
            d2d_rt.DrawRoundedRectangle(
                &search_rr,
                if is_searching { &brush_accent } else { &brush_border },
                if is_searching { 1.4 * ui_s } else { 1.0 * ui_s },
                None,
            );
            draw_top_specular_line(&d2d_rt, search_rect, ctrl_rad, &brush_hover_fill, ui_s);
            let search_display = if is_searching {
                format!("{search_query}|")
            } else if !search_query.is_empty() {
                search_query.clone()
            } else if cfg.source_mode == SourceMode::Wallhaven {
                tr(cfg.language, "Search Wallhaven... (Enter)", "ابحث في Wallhaven... (Enter)").into()
            } else {
                tr(cfg.language, "Search wallpapers...", "ابحث في الخلفيات...").into()
            };
            let search_inner = D2D_RECT_F {
                left: search_rect.left + 14.0 * ui_s,
                top: search_rect.top,
                right: if !search_query.is_empty() {
                    search_clear_rect.left - 4.0 * ui_s
                } else {
                    search_rect.right - 14.0 * ui_s
                },
                bottom: search_rect.bottom,
            };
            let search_w_u16: Vec<u16> = search_display.encode_utf16().collect();
            d2d_rt.DrawText(
                &search_w_u16,
                &fmt_search,
                &search_inner,
                if is_searching || !search_query.is_empty() { &brush_text } else { &brush_muted },
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            if !search_query.is_empty() {
                let clr_rr = D2D1_ROUNDED_RECT {
                    rect: search_clear_rect,
                    radiusX: 6.0 * ui_s,
                    radiusY: 6.0 * ui_s,
                };
                if rect_contains(search_clear_rect, mouse_x, mouse_y) {
                    d2d_rt.FillRoundedRectangle(&clr_rr, &brush_hover_fill);
                }
                let x_u16: Vec<u16> = "×".encode_utf16().collect();
                d2d_rt.DrawText(
                    &x_u16,
                    &fmt_seg,
                    &search_clear_rect,
                    if rect_contains(search_clear_rect, mouse_x, mouse_y) { &brush_text } else { &brush_muted },
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }

            // 2a. Clickable Wallhaven Page Pill (`‹ P1 ›`, left of search box, symmetric with mood dots).
            if cfg.source_mode == SourceMode::Wallhaven && show_wh_page_pill {
                let wp_rad = mood_pill_h * 0.5;
                draw_rounded_soft_shadow(&d2d_rt, wh_pill_rect, wp_rad, &brush_shadow, ui_s, shadow_strength * 0.55 * open_ease);
                let wp_rr = D2D1_ROUNDED_RECT { rect: wh_pill_rect, radiusX: wp_rad, radiusY: wp_rad };
                d2d_rt.FillRoundedRectangle(&wp_rr, &brush_surface);
                d2d_rt.DrawRoundedRectangle(&wp_rr, &brush_border, 1.0 * ui_s, None);
                draw_top_specular_line(&d2d_rt, wh_pill_rect, wp_rad, &brush_hover_fill, ui_s);

                if wh_page > 1 && rect_contains(wh_prev_rect, mouse_x, mouse_y) {
                    let hrr = D2D1_ROUNDED_RECT { rect: wh_prev_rect, radiusX: wp_rad, radiusY: wp_rad };
                    d2d_rt.FillRoundedRectangle(&hrr, &brush_hover_fill);
                }
                if rect_contains(wh_next_rect, mouse_x, mouse_y) {
                    let hrr = D2D1_ROUNDED_RECT { rect: wh_next_rect, radiusX: wp_rad, radiusY: wp_rad };
                    d2d_rt.FillRoundedRectangle(&hrr, &brush_hover_fill);
                }
                let prev_u16: Vec<u16> = "‹".encode_utf16().collect();
                let next_u16: Vec<u16> = "›".encode_utf16().collect();
                let pg_u16: Vec<u16> = format!("P{wh_page}").encode_utf16().collect();
                let pg_mid = D2D_RECT_F {
                    left: wh_prev_rect.right,
                    top: wh_pill_rect.top,
                    right: wh_next_rect.left,
                    bottom: wh_pill_rect.bottom,
                };
                d2d_rt.DrawText(
                    &prev_u16,
                    &fmt_seg,
                    &wh_prev_rect,
                    if wh_page > 1 { &brush_text } else { &brush_muted },
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
                d2d_rt.DrawText(
                    &pg_u16,
                    &fmt_seg,
                    &pg_mid,
                    &brush_text,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
                d2d_rt.DrawText(
                    &next_u16,
                    &fmt_seg,
                    &wh_next_rect,
                    &brush_text,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }

            // 2b. Minimal Color Mood filter dots (quiet pill beside search box, zero overlap).
            if show_mood_dots {
                let mood_rad = mood_pill_h * 0.5;
                draw_rounded_soft_shadow(&d2d_rt, mood_pill_rect, mood_rad, &brush_shadow, ui_s, shadow_strength * 0.55 * open_ease);
                let mood_rr = D2D1_ROUNDED_RECT { rect: mood_pill_rect, radiusX: mood_rad, radiusY: mood_rad };
                d2d_rt.FillRoundedRectangle(&mood_rr, &brush_surface);
                d2d_rt.DrawRoundedRectangle(&mood_rr, &brush_border, 1.0 * ui_s, None);
                draw_top_specular_line(&d2d_rt, mood_pill_rect, mood_rad, &brush_hover_fill, ui_s);
                for dot in &mood_dot_centers {
                    let (m, dx, dy, (dr, dg, db)) = (dot.mood, dot.x, dot.y, dot.rgb);
                    let selected = active_mood == m;
                    let hovered = ((mouse_x - dx).powi(2) + (mouse_y - dy).powi(2)).sqrt() <= mood_dot_r + 4.0 * ui_s;
                    let r = if selected { mood_dot_r * 1.15 } else if hovered { mood_dot_r * 1.08 } else { mood_dot_r * 0.88 };
                    let ell = D2D1_ELLIPSE { point: D2D_POINT_2F { x: dx, y: dy }, radiusX: r, radiusY: r };
                    if m == ColorMood::All {
                        d2d_rt.DrawEllipse(&ell, if selected { &brush_text } else { &brush_muted }, if selected { 1.8 * ui_s } else { 1.3 * ui_s }, None);
                    } else {
                        brush_star.SetColor(&D2D1_COLOR_F { r: dr, g: dg, b: db, a: (if selected || hovered { 0.98 } else { 0.72 }) * open_ease });
                        d2d_rt.FillEllipse(&ell, &brush_star);
                        if selected {
                            let ring = D2D1_ELLIPSE { point: D2D_POINT_2F { x: dx, y: dy }, radiusX: r + 2.5 * ui_s, radiusY: r + 2.5 * ui_s };
                            d2d_rt.DrawEllipse(&ring, &brush_text, 1.3 * ui_s, None);
                        }
                    }
                }
                brush_star.SetColor(&D2D1_COLOR_F { r: 0.96, g: 0.79, b: 0.42, a: 0.98 * open_ease });
            }

            // 3. Clickable Multi-Monitor Pill (when 2+ monitors) + Local / Wallhaven toggle (top-right).
            if show_mon_pill {
                draw_rounded_soft_shadow(&d2d_rt, mon_pill_rect, ctrl_rad, &brush_shadow, ui_s, shadow_strength * 0.60 * open_ease);
                let mon_rr = D2D1_ROUNDED_RECT { rect: mon_pill_rect, radiusX: ctrl_rad, radiusY: ctrl_rad };
                let (single_selected, mon_lbl) = if cfg.source_mode == SourceMode::WallpaperEngine
                    && cfg.we_monitor_mode != WeMonitorMode::FollowGlobal
                {
                    match cfg.we_monitor_mode {
                        WeMonitorMode::All => (false, tr(cfg.language, "All", "الكل").to_string()),
                        WeMonitorMode::ActiveMonitor => (true, tr(cfg.language, "Cur", "نشط").to_string()),
                        WeMonitorMode::PrimaryOnly => (true, tr(cfg.language, "Main", "رئيسي").to_string()),
                        WeMonitorMode::FollowGlobal => (false, tr(cfg.language, "All", "الكل").to_string()),
                    }
                } else if cfg.target_monitor < 0 {
                    (false, tr(cfg.language, "All", "الكل").to_string())
                } else {
                    (true, format!("M{}", cfg.target_monitor + 1))
                };
                d2d_rt.FillRoundedRectangle(&mon_rr, if single_selected { &brush_accent_fill } else { &brush_surface });
                if rect_contains(mon_pill_rect, mouse_x, mouse_y) {
                    d2d_rt.FillRoundedRectangle(&mon_rr, &brush_hover_fill);
                }
                d2d_rt.DrawRoundedRectangle(
                    &mon_rr,
                    if single_selected { &brush_accent } else { &brush_border },
                    1.0 * ui_s,
                    None,
                );
                draw_top_specular_line(&d2d_rt, mon_pill_rect, ctrl_rad, &brush_hover_fill, ui_s);
                let mon_u16: Vec<u16> = mon_lbl.encode_utf16().collect();
                d2d_rt.DrawText(
                    &mon_u16,
                    &fmt_seg,
                    &mon_pill_rect,
                    if single_selected { &brush_text } else { &brush_muted },
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            draw_rounded_soft_shadow(&d2d_rt, seg_outer, ctrl_rad, &brush_shadow, ui_s, shadow_strength * 0.65 * open_ease);
            let seg_rr = D2D1_ROUNDED_RECT { rect: seg_outer, radiusX: ctrl_rad, radiusY: ctrl_rad };
            d2d_rt.FillRoundedRectangle(&seg_rr, &brush_surface);
            d2d_rt.DrawRoundedRectangle(&seg_rr, &brush_border, 1.0 * ui_s, None);
            draw_top_specular_line(&d2d_rt, seg_outer, ctrl_rad, &brush_hover_fill, ui_s);
            let inner_rad = (ctrl_rad - 2.0 * ui_s).max(4.0);
            if cfg.source_mode != SourceMode::Local && rect_contains(seg_local_rect, mouse_x, mouse_y) {
                let hover_rr = D2D1_ROUNDED_RECT { rect: seg_local_rect, radiusX: inner_rad, radiusY: inner_rad };
                d2d_rt.FillRoundedRectangle(&hover_rr, &brush_hover_fill);
            } else if cfg.source_mode != SourceMode::Wallhaven && rect_contains(seg_wh_rect, mouse_x, mouse_y) {
                let hover_rr = D2D1_ROUNDED_RECT { rect: seg_wh_rect, radiusX: inner_rad, radiusY: inner_rad };
                d2d_rt.FillRoundedRectangle(&hover_rr, &brush_hover_fill);
            } else if cfg.source_mode != SourceMode::WallpaperEngine && rect_contains(seg_we_rect, mouse_x, mouse_y) {
                let hover_rr = D2D1_ROUNDED_RECT { rect: seg_we_rect, radiusX: inner_rad, radiusY: inner_rad };
                d2d_rt.FillRoundedRectangle(&hover_rr, &brush_hover_fill);
            }
            let active_seg_rect = D2D_RECT_F {
                left: seg_pill_left.pos,
                top: seg_local_rect.top,
                right: seg_pill_right.pos,
                bottom: seg_local_rect.bottom,
            };
            let active_seg_rr = D2D1_ROUNDED_RECT {
                rect: active_seg_rect,
                radiusX: inner_rad,
                radiusY: inner_rad,
            };
            d2d_rt.FillRoundedRectangle(&active_seg_rr, &brush_accent_fill);
            d2d_rt.DrawRoundedRectangle(&active_seg_rr, &brush_accent, 1.0 * ui_s, None);

            let local_u16: Vec<u16> = tr(cfg.language, "Local", "محلي").encode_utf16().collect();
            let wh_u16: Vec<u16> = "Wallhaven".encode_utf16().collect();
            let we_u16: Vec<u16> = "WE".encode_utf16().collect();
            d2d_rt.DrawText(
                &local_u16,
                &fmt_seg,
                &seg_local_rect,
                if cfg.source_mode == SourceMode::Local { &brush_text } else { &brush_muted },
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            d2d_rt.DrawText(
                &wh_u16,
                &fmt_seg,
                &seg_wh_rect,
                if cfg.source_mode == SourceMode::Wallhaven { &brush_text } else { &brush_muted },
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            d2d_rt.DrawText(
                &we_u16,
                &fmt_seg,
                &seg_we_rect,
                if cfg.source_mode == SourceMode::WallpaperEngine { &brush_text } else { &brush_muted },
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            // 4. Unified friendly Loading / Empty / Error state card when count == 0.
            state_btn_hit = None;
            if count == 0 {
                let lang = cfg.language;
                let (st_title, st_sub, st_btn_label, st_action): (&str, String, &str, StateAction) = match &load_state {
                    LoadState::Loading => (
                        tr(lang, "Loading your wallpapers", "جاري تحميل الخلفيات"),
                        match cfg.source_mode {
                            SourceMode::Local => tr(lang, "Scanning your local wallpaper folder...", "جاري فحص مجلد الخلفيات المحلي...").into(),
                            SourceMode::Wallhaven => format!(
                                "{} ({} · {} {wh_page})...",
                                tr(lang, "Connecting to Wallhaven", "جاري الاتصال بـ Wallhaven"),
                                wh_sort_label(lang, &cfg.wallhaven_sorting),
                                tr(lang, "Page", "صفحة")
                            ),
                            SourceMode::WallpaperEngine => tr(lang, "Scanning Steam Workshop Wallpaper Engine library...", "جاري فحص مكتبة Steam Workshop...").into(),
                        },
                        match cfg.source_mode {
                            SourceMode::Local => tr(lang, "Browse Wallhaven", "تصفح Wallhaven"),
                            SourceMode::Wallhaven => "Wallpaper Engine",
                            SourceMode::WallpaperEngine => tr(lang, "Back to Local", "العودة للمحلي"),
                        },
                        StateAction::SwitchSource,
                    ),
                    LoadState::Error { message, missing_folder } => (
                        if *missing_folder {
                            tr(lang, "Wallpaper folder not found", "لم يتم العثور على مجلد الخلفيات")
                        } else {
                            tr(lang, "Couldn't load wallpapers", "تعذر تحميل الخلفيات")
                        },
                        message.clone(),
                        if *missing_folder {
                            tr(lang, "Open Settings", "فتح الإعدادات")
                        } else {
                            tr(lang, "Try Again", "إعادة المحاولة")
                        },
                        if *missing_folder { StateAction::OpenSettings } else { StateAction::Retry },
                    ),
                    LoadState::Empty | LoadState::Ready => {
                        if !search_query.is_empty() {
                            (
                                tr(lang, "No matching wallpapers", "لا توجد خلفيات مطابقة"),
                                if lang.is_arabic() {
                                    format!("لا توجد نتائج لـ \"{}\". جرب اسما آخر أو امسح البحث.", search_query)
                                } else {
                                    format!("Nothing matched \"{}\". Try another name or clear search.", search_query)
                                },
                                tr(lang, "Clear Search", "مسح البحث"),
                                StateAction::ClearSearch,
                            )
                        } else if active_mood != ColorMood::All {
                            (
                                tr(lang, "No matching color mood", "لا توجد خلفيات بهذا اللون"),
                                if lang.is_arabic() {
                                    "لا توجد خلفيات محملة تطابق هذا اللون.".into()
                                } else {
                                    format!("No loaded wallpapers matched the {} mood.", active_mood.name())
                                },
                                tr(lang, "Show All Colors", "إظهار كل الألوان"),
                                StateAction::ClearMood,
                            )
                        } else if favorites_only {
                            (
                                tr(lang, "No favorites yet", "لا توجد مفضلات بعد"),
                                tr(lang, "Press V on any wallpaper to save it to your favorites.", "اضغط V على أي خلفية لحفظها في المفضلة.").into(),
                                tr(lang, "Show All Wallpapers", "عرض كل الخلفيات"),
                                StateAction::ClearFavorites,
                            )
                        } else if cfg.source_mode == SourceMode::Local {
                            (
                                tr(lang, "This folder has no images yet", "هذا المجلد لا يحتوي صورا بعد"),
                                tr(lang, "Pick a folder with JPG, PNG, or WebP images in Settings.", "اختر مجلدا يحتوي على صور JPG أو PNG أو WebP من الإعدادات.").into(),
                                tr(lang, "Open Settings", "فتح الإعدادات"),
                                StateAction::OpenSettings,
                            )
                        } else if cfg.source_mode == SourceMode::WallpaperEngine {
                            (
                                tr(lang, "No Wallpaper Engine items found", "لم يتم العثور على خلفيات Wallpaper Engine"),
                                tr(lang, "Subscribe to Steam Workshop wallpapers or enable built-in defaults in Settings.", "اشترك بخلفيات في Steam Workshop أو فعل الخلفيات الافتراضية من الإعدادات.").into(),
                                tr(lang, "Open Settings", "فتح الإعدادات"),
                                StateAction::OpenSettings,
                            )
                        } else {
                            (
                                tr(lang, "No Wallhaven results", "لا توجد نتائج من Wallhaven"),
                                tr(lang, "No wallpapers matched the current Wallhaven filters.", "لا توجد خلفيات مطابقة لتصفية Wallhaven الحالية.").into(),
                                tr(lang, "Try Again", "إعادة المحاولة"),
                                StateAction::Retry,
                            )
                        }
                    }
                };

                let card_w = (440.0 * ui_s).min(wf - 48.0 * ui_s);
                let card_h = (186.0 * ui_s).min(stage_avail_h * 0.90);
                let card_r = D2D_RECT_F {
                    left: cx - card_w * 0.5,
                    top: cy - card_h * 0.5,
                    right: cx + card_w * 0.5,
                    bottom: cy + card_h * 0.5,
                };
                let state_rad = (16.0 * ui_s).min(radius_card);
                draw_rounded_soft_shadow(&d2d_rt, card_r, state_rad, &brush_shadow, ui_s, shadow_strength * 0.75 * open_ease);
                let card_rr = D2D1_ROUNDED_RECT { rect: card_r, radiusX: state_rad, radiusY: state_rad };
                d2d_rt.FillRoundedRectangle(&card_rr, &brush_surface);
                d2d_rt.DrawRoundedRectangle(&card_rr, &brush_border, 1.0 * ui_s, None);

                let title_r = D2D_RECT_F {
                    left: card_r.left + 20.0 * ui_s,
                    top: card_r.top + 20.0 * ui_s,
                    right: card_r.right - 20.0 * ui_s,
                    bottom: card_r.top + 46.0 * ui_s,
                };
                let sub_r = D2D_RECT_F {
                    left: card_r.left + 24.0 * ui_s,
                    top: card_r.top + 50.0 * ui_s,
                    right: card_r.right - 24.0 * ui_s,
                    bottom: (card_r.bottom - 72.0 * ui_s).max(card_r.top + 74.0 * ui_s),
                };
                let t_u16: Vec<u16> = st_title.encode_utf16().collect();
                d2d_rt.DrawText(&t_u16, &fmt_title, &title_r, &brush_text, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                if let Some((sub_layout, _)) = create_text_layout(
                    &dwrite,
                    &fmt_body,
                    &st_sub,
                    sub_r.right - sub_r.left,
                    sub_r.bottom - sub_r.top,
                    true,
                ) {
                    d2d_rt.DrawTextLayout(
                        D2D_POINT_2F { x: sub_r.left, y: sub_r.top },
                        &sub_layout,
                        &brush_muted,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    );
                }

                let btn_w = 188.0 * ui_s;
                let btn_h = (44.0 * ui_s).min(card_h * 0.30);
                let btn_r = D2D_RECT_F {
                    left: cx - btn_w * 0.5,
                    top: card_r.bottom - btn_h - 18.0 * ui_s,
                    right: cx + btn_w * 0.5,
                    bottom: card_r.bottom - 18.0 * ui_s,
                };
                let btn_rr = D2D1_ROUNDED_RECT { rect: btn_r, radiusX: ctrl_rad, radiusY: ctrl_rad };
                d2d_rt.FillRoundedRectangle(&btn_rr, &brush_accent_fill);
                if rect_contains(btn_r, mouse_x, mouse_y) {
                    d2d_rt.FillRoundedRectangle(&btn_rr, &brush_hover_fill);
                }
                d2d_rt.DrawRoundedRectangle(&btn_rr, &brush_accent, 1.1 * ui_s, None);
                let b_u16: Vec<u16> = st_btn_label.encode_utf16().collect();
                d2d_rt.DrawText(&b_u16, &fmt_body, &btn_r, &brush_text, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                state_btn_hit = Some((btn_r, st_action));
            }

            // 5. Quiet bottom metadata (name, position, resolution) or download progress, with soft shadow.
            let meta_h = bottom_meta_rect.bottom - bottom_meta_rect.top;
            if let Some(ref dl) = download_status {
                if let Some((dl_layout, m)) = create_text_layout(&dwrite, &fmt_body, dl, wf - 64.0 * ui_s, meta_h, false) {
                    let pill_w = (m.width + 36.0 * ui_s).clamp(180.0 * ui_s, wf - 48.0 * ui_s);
                    let pill_r = D2D_RECT_F {
                        left: cx - pill_w * 0.5,
                        top: bottom_meta_rect.top - 2.0 * ui_s,
                        right: cx + pill_w * 0.5,
                        bottom: bottom_meta_rect.bottom + 2.0 * ui_s,
                    };
                    draw_rounded_soft_shadow(&d2d_rt, pill_r, ctrl_rad, &brush_shadow, ui_s, shadow_strength * 0.65 * open_ease);
                    let rr = D2D1_ROUNDED_RECT { rect: pill_r, radiusX: ctrl_rad, radiusY: ctrl_rad };
                    d2d_rt.FillRoundedRectangle(&rr, &brush_surface);
                    d2d_rt.DrawRoundedRectangle(&rr, &brush_accent, 1.0 * ui_s, None);
                    let _ = dl_layout.SetMaxWidth(pill_w - 20.0 * ui_s);
                    let _ = dl_layout.SetMaxHeight(pill_r.bottom - pill_r.top);
                    d2d_rt.DrawTextLayout(
                        D2D_POINT_2F { x: pill_r.left + 10.0 * ui_s, y: pill_r.top },
                        &dl_layout,
                        &brush_text,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    );
                }
            } else if count > 0 {
                let ci = wrap_mod(scroll_spring.target.round() as i32, count);
                let it = &all_items[filtered_indices[ci]];
                let fav_key = if it.is_we {
                    it.we_project_json.to_string_lossy()
                } else {
                    it.full_path.to_string_lossy()
                };
                let star = if !it.is_online && cfg.is_favorite(&fav_key) {
                    "★ "
                } else {
                    ""
                };
                let tag_suffix = if !it.is_online && cfg.feature_collections {
                    let tags = cfg.tags_for_wallpaper(&fav_key);
                    if tags.is_empty() {
                        String::new()
                    } else {
                        format!(
                            "   ·   {}",
                            tags.iter()
                                .take(3)
                                .map(|t| format!("#{t}"))
                                .collect::<Vec<_>>()
                                .join(" ")
                        )
                    }
                } else {
                    String::new()
                };
                let mut meta_line = if it.is_online {
                    format!(
                        "{}{}   ·   {} / {}   ·   {}   ·   {} {}  ([ / ])",
                        star,
                        it.name,
                        ci + 1,
                        count,
                        it.resolution_label,
                        tr(cfg.language, "Page", "صفحة"),
                        wh_page
                    )
                } else if it.is_we {
                    format!(
                        "{}{}   ·   {}   ·   {} / {}   ·   {}",
                        star,
                        it.name,
                        it.we_badge,
                        ci + 1,
                        count,
                        tr(cfg.language, "U: Custom Preview", "U: معاينة مخصصة")
                    )
                } else if it.resolution_label.is_empty() {
                    format!("{}{}   ·   {} / {}", star, it.name, ci + 1, count)
                } else {
                    format!("{}{}   ·   {} / {}   ·   {}", star, it.name, ci + 1, count, it.resolution_label)
                };
                if !tag_suffix.is_empty() {
                    meta_line.push_str(&tag_suffix);
                }
                let meta_layout_opt = if cached_meta.as_ref().is_some_and(|(s, _)| s == &meta_line) {
                    cached_meta.as_ref().map(|(_, l)| l.clone())
                } else {
                    create_text_layout(
                        &dwrite,
                        &fmt_body,
                        &meta_line,
                        bottom_meta_rect.right - bottom_meta_rect.left,
                        meta_h,
                        false,
                    )
                    .map(|(l, _)| {
                        cached_meta = Some((meta_line.clone(), l.clone()));
                        l
                    })
                };
                if let Some(meta_layout) = meta_layout_opt {
                    draw_layout_soft_shadow(
                        &d2d_rt,
                        &meta_layout,
                        D2D_POINT_2F { x: bottom_meta_rect.left, y: bottom_meta_rect.top },
                        &brush_text,
                        &brush_shadow,
                        ui_s * 0.85,
                        shadow_strength * open_ease,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    );
                }
            }

            // 5b. Quiet live-accent library progress hair (2 px capsule gliding smoothly at 180 Hz).
            if count > 1 && download_status.is_none() {
                let track_w = (128.0 * ui_s).min(wf * 0.32);
                let track_h = (2.4 * ui_s).max(2.0);
                let track_y = bottom_meta_rect.bottom + (bottom_hints_rect.top - bottom_meta_rect.bottom) * 0.48 - track_h * 0.5;
                let track_r = D2D_RECT_F {
                    left: cx - track_w * 0.5,
                    top: track_y,
                    right: cx + track_w * 0.5,
                    bottom: track_y + track_h,
                };
                let trr = D2D1_ROUNDED_RECT { rect: track_r, radiusX: track_h * 0.5, radiusY: track_h * 0.5 };
                d2d_rt.FillRoundedRectangle(&trr, &brush_hover_fill);
                let norm = (scroll_spring.pos.rem_euclid(count as f32)) / (count as f32);
                let thumb_w = (track_w / (count as f32)).clamp(14.0 * ui_s, track_w * 0.42);
                let tx = track_r.left + norm * (track_w - thumb_w);
                let thumb_r = D2D_RECT_F {
                    left: tx,
                    top: track_y,
                    right: tx + thumb_w,
                    bottom: track_y + track_h,
                };
                let hrr = D2D1_ROUNDED_RECT { rect: thumb_r, radiusX: track_h * 0.5, radiusY: track_h * 0.5 };
                d2d_rt.FillRoundedRectangle(&hrr, &brush_accent);
            }

            // 6. Source-aware bottom keycap hint bar (toggleable with `?`, 0 allocations/frame!).
            if cfg.show_picker_hints {
            let active_hints = match cfg.source_mode {
                SourceMode::Local => &hints_local,
                SourceMode::Wallhaven => &hints_wh,
                SourceMode::WallpaperEngine => &hints_we,
            };
            let key_label_gap = 7.0 * ui_s;
            let item_gap = 20.0 * ui_s;
            let mut x_cur = (cx - active_hints.total_w * 0.5).max(16.0 * ui_s);
            let cap_r_px = 7.0 * ui_s;
            for kc in &active_hints.items {
                if x_cur + kc.kw + key_label_gap + kc.lw > wf - 16.0 * ui_s {
                    break;
                }
                let kr = D2D_RECT_F {
                    left: x_cur,
                    top: bottom_hints_rect.top,
                    right: x_cur + kc.kw,
                    bottom: bottom_hints_rect.bottom,
                };
                draw_rounded_soft_shadow(&d2d_rt, kr, cap_r_px, &brush_shadow, ui_s * 0.85, shadow_strength * 0.55 * open_ease);
                let krr = D2D1_ROUNDED_RECT { rect: kr, radiusX: cap_r_px, radiusY: cap_r_px };
                d2d_rt.FillRoundedRectangle(&krr, &brush_surface);
                d2d_rt.DrawRoundedRectangle(&krr, &brush_border, 1.0 * ui_s, None);
                draw_top_specular_line(&d2d_rt, kr, cap_r_px, &brush_hover_fill, ui_s);
                d2d_rt.DrawTextLayout(
                    D2D_POINT_2F { x: kr.left, y: kr.top },
                    &kc.kl,
                    &brush_text,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                );

                draw_layout_soft_shadow(
                    &d2d_rt,
                    &kc.ll,
                    D2D_POINT_2F { x: kr.right + key_label_gap, y: kr.top },
                    &brush_text,
                    &brush_shadow,
                    ui_s * 0.85,
                    shadow_strength * open_ease,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
                x_cur += kc.kw + key_label_gap + kc.lw + item_gap;
            }
            }

            // 6b. Calm skippable 3-step bilingual (EN/AR, RTL-aware) first-run guide card.
            intro_next_rect = D2D_RECT_F::default();
            intro_skip_rect = D2D_RECT_F::default();
            if let Some((ititle, ibody, inext)) = first_run_guide_step(intro_step, cfg.language) {
                if !folders_open {
                    let is_rtl = cfg.language.is_arabic();
                    let iw = (388.0 * ui_s).min(wf - 32.0 * ui_s);
                    let ih = 136.0 * ui_s;
                    let ir_left = if is_rtl {
                        24.0 * ui_s
                    } else {
                        wf - iw - 24.0 * ui_s
                    };
                    let ir = D2D_RECT_F {
                        left: ir_left,
                        top: bottom_meta_rect.top - ih - 14.0 * ui_s,
                        right: ir_left + iw,
                        bottom: bottom_meta_rect.top - 14.0 * ui_s,
                    };
                    let irad = (14.0 * ui_s).min(radius_card);
                    draw_rounded_soft_shadow(&d2d_rt, ir, irad, &brush_shadow, ui_s, shadow_strength * 0.78 * open_ease);
                    let irr = D2D1_ROUNDED_RECT { rect: ir, radiusX: irad, radiusY: irad };
                    d2d_rt.FillRoundedRectangle(&irr, &brush_surface);
                    d2d_rt.DrawRoundedRectangle(&irr, &brush_accent, 1.1 * ui_s, None);
                    draw_top_specular_line(&d2d_rt, ir, irad, &brush_hover_fill, ui_s);

                    let title_rect = D2D_RECT_F {
                        left: ir.left + 16.0 * ui_s,
                        top: ir.top + 12.0 * ui_s,
                        right: ir.right - 16.0 * ui_s,
                        bottom: ir.top + 36.0 * ui_s,
                    };
                    let body_rect = D2D_RECT_F {
                        left: ir.left + 16.0 * ui_s,
                        top: ir.top + 38.0 * ui_s,
                        right: ir.right - 16.0 * ui_s,
                        bottom: ir.bottom - 44.0 * ui_s,
                    };
                    let step_badge = format!("{ititle}  ({intro_step} / {FIRST_RUN_GUIDE_STEPS})");
                    let tt: Vec<u16> = step_badge.encode_utf16().collect();
                    d2d_rt.DrawText(&tt, &fmt_title, &title_rect, &brush_text, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                    if let Some((bl, _)) = create_text_layout(&dwrite, &fmt_body, ibody, body_rect.right - body_rect.left, body_rect.bottom - body_rect.top, true) {
                        d2d_rt.DrawTextLayout(D2D_POINT_2F { x: body_rect.left, y: body_rect.top }, &bl, &brush_muted, D2D1_DRAW_TEXT_OPTIONS_CLIP);
                    }

                    // Step indicator dots (bottom-left in LTR, bottom-right in Arabic RTL).
                    let btn_h = 28.0 * ui_s;
                    let btn_top = ir.bottom - btn_h - 10.0 * ui_s;
                    let dot_cy = btn_top + btn_h * 0.5;
                    let dot_h = 5.0 * ui_s;
                    let dot_gap = 6.0 * ui_s;
                    let mut dot_cursor = if is_rtl { ir.right - 16.0 * ui_s } else { ir.left + 16.0 * ui_s };
                    for s in 1..=FIRST_RUN_GUIDE_STEPS {
                        let active = s == intro_step;
                        let dw = if active { 16.0 * ui_s } else { 5.0 * ui_s };
                        let dr = if is_rtl {
                            let r = D2D_RECT_F {
                                left: dot_cursor - dw,
                                top: dot_cy - dot_h * 0.5,
                                right: dot_cursor,
                                bottom: dot_cy + dot_h * 0.5,
                            };
                            dot_cursor -= dw + dot_gap;
                            r
                        } else {
                            let r = D2D_RECT_F {
                                left: dot_cursor,
                                top: dot_cy - dot_h * 0.5,
                                right: dot_cursor + dw,
                                bottom: dot_cy + dot_h * 0.5,
                            };
                            dot_cursor += dw + dot_gap;
                            r
                        };
                        let drr = D2D1_ROUNDED_RECT { rect: dr, radiusX: dot_h * 0.5, radiusY: dot_h * 0.5 };
                        d2d_rt.FillRoundedRectangle(&drr, if active { &brush_accent } else { &brush_border });
                    }

                    // Action buttons mirrored cleanly for Arabic RTL.
                    let next_w = 74.0 * ui_s;
                    let skip_w = 58.0 * ui_s;
                    if is_rtl {
                        intro_next_rect = D2D_RECT_F {
                            left: ir.left + 14.0 * ui_s,
                            top: btn_top,
                            right: ir.left + 14.0 * ui_s + next_w,
                            bottom: btn_top + btn_h,
                        };
                        intro_skip_rect = D2D_RECT_F {
                            left: intro_next_rect.right + 8.0 * ui_s,
                            top: btn_top,
                            right: intro_next_rect.right + 8.0 * ui_s + skip_w,
                            bottom: btn_top + btn_h,
                        };
                    } else {
                        intro_next_rect = D2D_RECT_F {
                            left: ir.right - 14.0 * ui_s - next_w,
                            top: btn_top,
                            right: ir.right - 14.0 * ui_s,
                            bottom: btn_top + btn_h,
                        };
                        intro_skip_rect = D2D_RECT_F {
                            left: intro_next_rect.left - 8.0 * ui_s - skip_w,
                            top: btn_top,
                            right: intro_next_rect.left - 8.0 * ui_s,
                            bottom: btn_top + btn_h,
                        };
                    }
                    let nrr = D2D1_ROUNDED_RECT { rect: intro_next_rect, radiusX: 7.0 * ui_s, radiusY: 7.0 * ui_s };
                    d2d_rt.FillRoundedRectangle(&nrr, &brush_accent_fill);
                    if rect_contains(intro_next_rect, mouse_x, mouse_y) {
                        d2d_rt.FillRoundedRectangle(&nrr, &brush_hover_fill);
                    }
                    d2d_rt.DrawRoundedRectangle(&nrr, &brush_accent, 1.0 * ui_s, None);
                    let nu: Vec<u16> = inext.encode_utf16().collect();
                    d2d_rt.DrawText(&nu, &fmt_seg, &intro_next_rect, &brush_text, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);

                    if rect_contains(intro_skip_rect, mouse_x, mouse_y) {
                        let srr = D2D1_ROUNDED_RECT { rect: intro_skip_rect, radiusX: 7.0 * ui_s, radiusY: 7.0 * ui_s };
                        d2d_rt.FillRoundedRectangle(&srr, &brush_hover_fill);
                    }
                    let su: Vec<u16> = crate::i18n::tr(cfg.language, "Skip", "تخطي").encode_utf16().collect();
                    d2d_rt.DrawText(&su, &fmt_seg, &intro_skip_rect, &brush_muted, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                }
            }

            // 7b. Saved Folders Quick Switcher overlay (Tab in Local mode, keys 1-9 or click).
            folder_row_hits.clear();
            if folders_open && cfg.source_mode == SourceMode::Local {
                let row_h = 34.0 * ui_s;
                let n_rows = cfg.saved_folders.len().min(9);
                let panel_w = (360.0 * ui_s).min(wf - 48.0 * ui_s);
                let header_h = 36.0 * ui_s;
                let pad_y = 10.0 * ui_s;
                let panel_h = header_h + (n_rows.max(1) as f32) * row_h + pad_y * 2.0;
                let panel_r = D2D_RECT_F {
                    left: cx - panel_w * 0.5,
                    top: (search_rect.bottom + 14.0 * ui_s).min(hf - panel_h - 24.0 * ui_s),
                    right: cx + panel_w * 0.5,
                    bottom: (search_rect.bottom + 14.0 * ui_s).min(hf - panel_h - 24.0 * ui_s) + panel_h,
                };
                draw_rounded_soft_shadow(&d2d_rt, panel_r, ctrl_rad, &brush_shadow, ui_s, shadow_strength * 0.85 * open_ease);
                let prr = D2D1_ROUNDED_RECT { rect: panel_r, radiusX: ctrl_rad, radiusY: ctrl_rad };
                d2d_rt.FillRoundedRectangle(&prr, &brush_surface);
                d2d_rt.DrawRoundedRectangle(&prr, &brush_border, 1.0 * ui_s, None);
                draw_top_specular_line(&d2d_rt, panel_r, ctrl_rad, &brush_hover_fill, ui_s);

                let hdr_r = D2D_RECT_F {
                    left: panel_r.left + 14.0 * ui_s,
                    top: panel_r.top + 8.0 * ui_s,
                    right: panel_r.right - 14.0 * ui_s,
                    bottom: panel_r.top + header_h,
                };
                let hdr_u16: Vec<u16> = tr(
                    cfg.language,
                    "Saved folders  (1-9 or click · Tab to close)",
                    "المجلدات المحفوظة  (1-9 أو اضغط · Tab للإغلاق)",
                )
                .encode_utf16()
                .collect();
                d2d_rt.DrawText(
                    &hdr_u16,
                    &fmt_search,
                    &hdr_r,
                    &brush_muted,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
                for (idx, folder) in cfg.saved_folders.iter().take(9).enumerate() {
                    let top = panel_r.top + header_h + pad_y * 0.5 + (idx as f32) * row_h;
                    let rr_rect = D2D_RECT_F {
                        left: panel_r.left + 8.0 * ui_s,
                        top,
                        right: panel_r.right - 8.0 * ui_s,
                        bottom: top + row_h - 3.0 * ui_s,
                    };
                    let is_cur = folder.eq_ignore_ascii_case(&cfg.wallpaper_folder);
                    let row_rr = D2D1_ROUNDED_RECT {
                        rect: rr_rect,
                        radiusX: 7.0 * ui_s,
                        radiusY: 7.0 * ui_s,
                    };
                    if is_cur {
                        d2d_rt.FillRoundedRectangle(&row_rr, &brush_accent_fill);
                        d2d_rt.DrawRoundedRectangle(&row_rr, &brush_accent, 0.9 * ui_s, None);
                    } else if rect_contains(rr_rect, mouse_x, mouse_y) {
                        d2d_rt.FillRoundedRectangle(&row_rr, &brush_hover_fill);
                    }
                    let short = std::path::Path::new(folder)
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| folder.clone());
                    let lbl = if is_cur {
                        format!("{} · {}  ({})", idx + 1, short, tr(cfg.language, "active", "نشط"))
                    } else {
                        format!("{} · {}", idx + 1, short)
                    };
                    let tr = D2D_RECT_F {
                        left: rr_rect.left + 10.0 * ui_s,
                        top: rr_rect.top,
                        right: rr_rect.right - 10.0 * ui_s,
                        bottom: rr_rect.bottom,
                    };
                    let u16s: Vec<u16> = lbl.encode_utf16().collect();
                    d2d_rt.DrawText(
                        &u16s,
                        &fmt_search,
                        &tr,
                        if is_cur { &brush_text } else { &brush_muted },
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                    folder_row_hits.push((rr_rect, folder.clone()));
                }
            }

            // 7c. Opt-in Command Palette modal (`Ctrl+K` / `Ctrl+P`, OFF by default).
            cmd_palette_hits.clear();
            cmd_palette_panel_rect = D2D_RECT_F::default();
            if cmd_palette_open {
                let matches = filter_palette_commands(&cmd_palette_query, cfg.language);
                if !matches.is_empty() && cmd_palette_sel >= matches.len() {
                    cmd_palette_sel = matches.len() - 1;
                }
                let vis_rows = matches.len().clamp(1, 7);
                let row_h = 36.0 * ui_s;
                let input_h = 44.0 * ui_s;
                let pad = 12.0 * ui_s;
                let panel_w = (468.0 * ui_s).min(wf - 40.0 * ui_s);
                let panel_h = input_h + (vis_rows as f32) * row_h + pad * 2.0 + 6.0 * ui_s;
                let panel_top = (search_rect.bottom + 18.0 * ui_s).min(hf - panel_h - 24.0 * ui_s).max(20.0 * ui_s);
                let panel_r = D2D_RECT_F {
                    left: cx - panel_w * 0.5,
                    top: panel_top,
                    right: cx + panel_w * 0.5,
                    bottom: panel_top + panel_h,
                };
                cmd_palette_panel_rect = panel_r;
                let prad = (14.0 * ui_s).min(radius_card);
                draw_rounded_soft_shadow(&d2d_rt, panel_r, prad, &brush_shadow, ui_s, shadow_strength * 0.92 * open_ease);
                let prr = D2D1_ROUNDED_RECT { rect: panel_r, radiusX: prad, radiusY: prad };
                d2d_rt.FillRoundedRectangle(&prr, &brush_surface);
                d2d_rt.DrawRoundedRectangle(&prr, &brush_accent, 1.2 * ui_s, None);
                draw_top_specular_line(&d2d_rt, panel_r, prad, &brush_hover_fill, ui_s);

                // Input row
                let input_r = D2D_RECT_F {
                    left: panel_r.left + pad,
                    top: panel_r.top + pad * 0.65,
                    right: panel_r.right - pad,
                    bottom: panel_r.top + pad * 0.65 + input_h - 6.0 * ui_s,
                };
                let irr = D2D1_ROUNDED_RECT { rect: input_r, radiusX: 9.0 * ui_s, radiusY: 9.0 * ui_s };
                d2d_rt.FillRoundedRectangle(&irr, &brush_hover_fill);
                d2d_rt.DrawRoundedRectangle(&irr, &brush_border, 1.0 * ui_s, None);

                let q_text = if cmd_palette_query.is_empty() {
                    tr(
                        cfg.language,
                        "Type a command... (Up/Down, Enter, Esc)",
                        "اكتب أمراً... (↑↓، Enter، Esc)",
                    )
                    .to_string()
                } else {
                    format!("{cmd_palette_query}|")
                };
                let q_inner = D2D_RECT_F {
                    left: input_r.left + 12.0 * ui_s,
                    top: input_r.top,
                    right: input_r.right - 64.0 * ui_s,
                    bottom: input_r.bottom,
                };
                let q_u16: Vec<u16> = q_text.encode_utf16().collect();
                d2d_rt.DrawText(
                    &q_u16,
                    &fmt_search,
                    &q_inner,
                    if cmd_palette_query.is_empty() { &brush_muted } else { &brush_text },
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
                let badge_r = D2D_RECT_F {
                    left: input_r.right - 56.0 * ui_s,
                    top: input_r.top + 6.0 * ui_s,
                    right: input_r.right - 8.0 * ui_s,
                    bottom: input_r.bottom - 6.0 * ui_s,
                };
                let badge_u16: Vec<u16> = "Ctrl+K".encode_utf16().collect();
                d2d_rt.DrawText(&badge_u16, &fmt_hint_key, &badge_r, &brush_accent, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);

                let list_top = input_r.bottom + 8.0 * ui_s;
                if matches.is_empty() {
                    let empty_r = D2D_RECT_F {
                        left: panel_r.left + pad,
                        top: list_top,
                        right: panel_r.right - pad,
                        bottom: list_top + row_h,
                    };
                    let eu16: Vec<u16> = tr(cfg.language, "No matching commands", "لا توجد أوامر مطابقة").encode_utf16().collect();
                    d2d_rt.DrawText(&eu16, &fmt_seg, &empty_r, &brush_muted, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                } else {
                    let start_idx = if cmd_palette_sel >= vis_rows {
                        cmd_palette_sel + 1 - vis_rows
                    } else {
                        0
                    };
                    for (slot_i, cmd) in matches.iter().skip(start_idx).take(vis_rows).enumerate() {
                        let abs_idx = start_idx + slot_i;
                        let ry = list_top + (slot_i as f32) * row_h;
                        let rr_rect = D2D_RECT_F {
                            left: panel_r.left + pad,
                            top: ry,
                            right: panel_r.right - pad,
                            bottom: ry + row_h - 3.0 * ui_s,
                        };
                        let is_sel = abs_idx == cmd_palette_sel;
                        let row_rr = D2D1_ROUNDED_RECT { rect: rr_rect, radiusX: 8.0 * ui_s, radiusY: 8.0 * ui_s };
                        if is_sel {
                            d2d_rt.FillRoundedRectangle(&row_rr, &brush_accent_fill);
                            d2d_rt.DrawRoundedRectangle(&row_rr, &brush_accent, 0.9 * ui_s, None);
                        } else if rect_contains(rr_rect, mouse_x, mouse_y) {
                            d2d_rt.FillRoundedRectangle(&row_rr, &brush_hover_fill);
                        }
                        let title = if cfg.language.is_arabic() { cmd.title_ar } else { cmd.title_en };
                        let title_r = D2D_RECT_F {
                            left: rr_rect.left + 12.0 * ui_s,
                            top: rr_rect.top,
                            right: rr_rect.right - 68.0 * ui_s,
                            bottom: rr_rect.bottom,
                        };
                        let tu16: Vec<u16> = title.encode_utf16().collect();
                        d2d_rt.DrawText(
                            &tu16,
                            &fmt_search,
                            &title_r,
                            if is_sel { &brush_text } else { &brush_muted },
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                        if !cmd.shortcut.is_empty() {
                            let sc_r = D2D_RECT_F {
                                left: rr_rect.right - 60.0 * ui_s,
                                top: rr_rect.top + 4.0 * ui_s,
                                right: rr_rect.right - 8.0 * ui_s,
                                bottom: rr_rect.bottom - 4.0 * ui_s,
                            };
                            let sc_rr = D2D1_ROUNDED_RECT { rect: sc_r, radiusX: 6.0 * ui_s, radiusY: 6.0 * ui_s };
                            d2d_rt.DrawRoundedRectangle(&sc_rr, &brush_border, 0.9 * ui_s, None);
                            let su16: Vec<u16> = cmd.shortcut.encode_utf16().collect();
                            d2d_rt.DrawText(&su16, &fmt_hint_key, &sc_r, &brush_muted, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                        }
                        cmd_palette_hits.push((rr_rect, cmd.id));
                    }
                }
            }

            // 7. Quiet transient toast (top-left, never covers clock or search box).
            if now < toast_until && !toast_text.is_empty() {
                let max_toast_w = (day_rect.left - 44.0 * ui_s).clamp(160.0 * ui_s, wf * 0.36);
                if let Some((tl, tm)) = create_text_layout(
                    &dwrite,
                    &fmt_body,
                    &toast_text,
                    max_toast_w,
                    34.0 * ui_s,
                    false,
                ) {
                    let tw = (tm.width + 28.0 * ui_s).min(max_toast_w + 16.0 * ui_s);
                    let tr = D2D_RECT_F {
                        left: 24.0 * ui_s,
                        top: seg_outer.top,
                        right: 24.0 * ui_s + tw,
                        bottom: seg_outer.top + (seg_outer.bottom - seg_outer.top),
                    };
                    draw_rounded_soft_shadow(&d2d_rt, tr, ctrl_rad, &brush_shadow, ui_s, shadow_strength * 0.60 * open_ease);
                    let trr = D2D1_ROUNDED_RECT { rect: tr, radiusX: ctrl_rad, radiusY: ctrl_rad };
                    d2d_rt.FillRoundedRectangle(&trr, &brush_surface);
                    d2d_rt.DrawRoundedRectangle(&trr, &brush_border, 1.0 * ui_s, None);
                    let _ = tl.SetMaxWidth(tw);
                    let _ = tl.SetMaxHeight(tr.bottom - tr.top);
                    d2d_rt.DrawTextLayout(
                        D2D_POINT_2F { x: tr.left, y: tr.top },
                        &tl,
                        &brush_text,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    );
                }
            }

            // Update native Windows hand cursor state cleanly whenever hovering interactive chrome or cards.
            let is_hover_clickable = (show_mon_pill && rect_contains(mon_pill_rect, mouse_x, mouse_y))
                || rect_contains(seg_outer, mouse_x, mouse_y)
                || rect_contains(search_rect, mouse_x, mouse_y)
                || (show_mood_dots && rect_contains(mood_pill_rect, mouse_x, mouse_y))
                || (cfg.source_mode == SourceMode::Wallhaven
                    && show_wh_page_pill
                    && (rect_contains(wh_prev_rect, mouse_x, mouse_y)
                        || rect_contains(wh_next_rect, mouse_x, mouse_y)))
                || (intro_step > 0
                    && (rect_contains(intro_next_rect, mouse_x, mouse_y)
                        || rect_contains(intro_skip_rect, mouse_x, mouse_y)))
                || (folders_open && folder_row_hits.iter().any(|(r, _)| rect_contains(*r, mouse_x, mouse_y)))
                || (cmd_palette_open && cmd_palette_hits.iter().any(|(r, _)| rect_contains(*r, mouse_x, mouse_y)))
                || state_btn_hit.is_some_and(|(r, _)| rect_contains(r, mouse_x, mouse_y))
                || hit_test_slot(&drawn_slots, mouse_x, mouse_y).is_some();
            let prev_hand = shared.hover_clickable.swap(is_hover_clickable, Ordering::Relaxed);
            if prev_hand != is_hover_clickable {
                if let Ok(cur) = LoadCursorW(None, if is_hover_clickable { IDC_HAND } else { IDC_ARROW }) {
                    SetCursor(cur);
                }
            }

            if d2d_rt.EndDraw(None, None).is_err() {
                if let Ok(new_rt) = d2d_factory.CreateDxgiSurfaceRenderTarget(&dxgi_surface, &rt_props) {
                    if let Some((s, b, t, m, a, af, sh, hf_b, st)) = make_brushes(&new_rt) {
                        d2d_rt = new_rt;
                        brush_surface = s;
                        brush_border = b;
                        brush_text = t;
                        brush_muted = m;
                        brush_accent = a;
                        brush_accent_fill = af;
                        brush_shadow = sh;
                        brush_hover_fill = hf_b;
                        brush_star = st;
                    }
                }
            }
            } // end if chrome_alpha > 0.01

            // Opt-in Full Preview action bar (`Enter · Apply` / `Esc · Restore`), drawn above the full-screen preview.
            full_preview_apply_rect = D2D_RECT_F::default();
            full_preview_restore_rect = D2D_RECT_F::default();
            if full_preview.is_active() && peek_p > 0.25 && expand_state.is_none() {
                let bar_a = ((peek_p - 0.25) / 0.55).clamp(0.0, 1.0) * dismiss_alpha;
                let bar_w = (368.0 * ui_s).min(wf - 32.0 * ui_s);
                let bar_h = 46.0 * ui_s;
                let bar_r = D2D_RECT_F {
                    left: cx - bar_w * 0.5,
                    top: hf - bar_h - 24.0 * ui_s,
                    right: cx + bar_w * 0.5,
                    bottom: hf - 24.0 * ui_s,
                };
                let bar_rad = 14.0 * ui_s;
                let btn_gap = 10.0 * ui_s;
                let btn_pad = 8.0 * ui_s;
                let btn_w = (bar_w - btn_pad * 2.0 - btn_gap) * 0.5;
                let btn_h = bar_h - btn_pad * 2.0;
                full_preview_apply_rect = D2D_RECT_F {
                    left: bar_r.left + btn_pad,
                    top: bar_r.top + btn_pad,
                    right: bar_r.left + btn_pad + btn_w,
                    bottom: bar_r.top + btn_pad + btn_h,
                };
                full_preview_restore_rect = D2D_RECT_F {
                    left: full_preview_apply_rect.right + btn_gap,
                    top: bar_r.top + btn_pad,
                    right: bar_r.right - btn_pad,
                    bottom: bar_r.top + btn_pad + btn_h,
                };

                brush_surface.SetColor(&D2D1_COLOR_F {
                    r: chrome_theme.surface.0,
                    g: chrome_theme.surface.1,
                    b: chrome_theme.surface.2,
                    a: 0.92 * bar_a,
                });
                brush_border.SetColor(&D2D1_COLOR_F {
                    r: chrome_theme.border.0,
                    g: chrome_theme.border.1,
                    b: chrome_theme.border.2,
                    a: chrome_theme.border_alpha * bar_a,
                });
                brush_text.SetColor(&D2D1_COLOR_F {
                    r: chrome_theme.text.0,
                    g: chrome_theme.text.1,
                    b: chrome_theme.text.2,
                    a: 0.98 * bar_a,
                });
                brush_muted.SetColor(&D2D1_COLOR_F {
                    r: chrome_theme.muted.0,
                    g: chrome_theme.muted.1,
                    b: chrome_theme.muted.2,
                    a: 0.94 * bar_a,
                });
                brush_accent.SetColor(&D2D1_COLOR_F {
                    r: cur_accent[0],
                    g: cur_accent[1],
                    b: cur_accent[2],
                    a: 0.94 * bar_a,
                });
                brush_accent_fill.SetColor(&D2D1_COLOR_F {
                    r: cur_accent[0],
                    g: cur_accent[1],
                    b: cur_accent[2],
                    a: 0.28 * bar_a,
                });
                brush_hover_fill.SetColor(&D2D1_COLOR_F {
                    r: chrome_theme.hover_rgb.0,
                    g: chrome_theme.hover_rgb.1,
                    b: chrome_theme.hover_rgb.2,
                    a: chrome_theme.hover_alpha * bar_a,
                });

                d2d_rt.BeginDraw();
                draw_rounded_soft_shadow(&d2d_rt, bar_r, bar_rad, &brush_shadow, ui_s, chrome_theme.shadow_alpha * 0.85 * bar_a);
                let bar_rr = D2D1_ROUNDED_RECT { rect: bar_r, radiusX: bar_rad, radiusY: bar_rad };
                d2d_rt.FillRoundedRectangle(&bar_rr, &brush_surface);
                d2d_rt.DrawRoundedRectangle(&bar_rr, &brush_border, 1.0 * ui_s, None);

                let apply_rr = D2D1_ROUNDED_RECT { rect: full_preview_apply_rect, radiusX: 9.0 * ui_s, radiusY: 9.0 * ui_s };
                d2d_rt.FillRoundedRectangle(&apply_rr, &brush_accent_fill);
                if rect_contains(full_preview_apply_rect, mouse_x, mouse_y) {
                    d2d_rt.FillRoundedRectangle(&apply_rr, &brush_hover_fill);
                }
                d2d_rt.DrawRoundedRectangle(&apply_rr, &brush_accent, 1.1 * ui_s, None);
                let apply_lbl: Vec<u16> = tr(cfg.language, "Enter · Apply", "Enter · تطبيق").encode_utf16().collect();
                d2d_rt.DrawText(&apply_lbl, &fmt_seg, &full_preview_apply_rect, &brush_text, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);

                let restore_rr = D2D1_ROUNDED_RECT { rect: full_preview_restore_rect, radiusX: 9.0 * ui_s, radiusY: 9.0 * ui_s };
                if rect_contains(full_preview_restore_rect, mouse_x, mouse_y) {
                    d2d_rt.FillRoundedRectangle(&restore_rr, &brush_hover_fill);
                }
                d2d_rt.DrawRoundedRectangle(&restore_rr, &brush_border, 1.0 * ui_s, None);
                let restore_lbl: Vec<u16> = tr(cfg.language, "Esc · Restore", "Esc · استعادة").encode_utf16().collect();
                d2d_rt.DrawText(&restore_lbl, &fmt_seg, &full_preview_restore_rect, &brush_muted, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                let _ = d2d_rt.EndDraw(None, None);
            }
            let hr = swap.Present(0, DXGI_PRESENT(0));
            let presented_now = Instant::now();
            if let Some(m) = measure.as_deref_mut() {
                if !woke_from_idle {
                    if let Some(prev) = last_presented_at {
                        let d_ms = presented_now.duration_since(prev).as_secs_f64() * 1000.0;
                        if d_ms < 100.0 {
                            m.active_frame_deltas_ms.push(d_ms);
                        }
                    }
                    m.cpu_render_ms
                        .push(frame_cpu_start.elapsed().as_secs_f64() * 1000.0);
                }
            }
            last_presented_at = Some(presented_now);
            if hr == DXGI_ERROR_DEVICE_REMOVED || hr == DXGI_ERROR_DEVICE_RESET {
                device_lost = true;
                running = false;
            }
        }
        if let Some(m) = measure {
            let (ws, pm) = crate::win_util::current_memory_mb();
            m.working_set_mb = ws;
            m.private_commit_mb = pm;
            if let Some(ist) = m.idle_started_at {
                m.idle_duration_ms = ist.elapsed().as_secs_f64() * 1000.0;
            }
        }

        // Cancel background workers cleanly before releasing picker resources.
        // Drop `cfg_save_tx` without blocking UI exit on disk `sync_all()`; the detached saver
        // finishes its single coalesced write safely under `ConfigLockGuard`.
        source_gen.fetch_add(1, Ordering::AcqRel);
        predecode_gen.fetch_add(1, Ordering::AcqRel);
        drop(predecode_tx);
        thumb_queue.close();
        if let Some((ref wh_hd_queue, _)) = wh_hd_workers {
            wh_hd_queue.close();
        }
        drop(cfg_save_tx);
        let _ = ShowWindow(hwnd, SW_HIDE);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = DestroyWindow(hwnd);

        // Drop every texture, brush, format, swapchain, D2D RT, DComp, and shader resource BEFORE
        // parking the clean D3D11 device warm for 5 minutes (ensures zero leaked swapchain VRAM).
        drop(peek_full_srv);
        drop(cached_meta);
        drop(hints_local);
        drop(hints_wh);
        drop(hints_we);
        drop(expand_state);
        drop(sharp_backdrop);
        drop(all_items);
        drop(brush_surface);
        drop(brush_border);
        drop(brush_text);
        drop(brush_muted);
        drop(brush_accent);
        drop(brush_accent_fill);
        drop(brush_shadow);
        drop(brush_hover_fill);
        drop(brush_star);
        drop(fmt_day);
        drop(fmt_date);
        drop(fmt_time);
        drop(fmt_title);
        drop(fmt_body);
        drop(fmt_search);
        drop(fmt_seg);
        drop(fmt_hint_key);
        drop(fmt_hint_lbl);
        drop(dwrite);
        drop(d2d_rt);
        drop(dxgi_surface);
        drop(d2d_factory);
        drop(rtv);
        drop(back);
        drop(dcomp_visual);
        drop(dcomp_target);
        drop(dcomp);
        drop(frame_waitable);
        drop(swap);
        drop(dummy_srv);
        drop(placeholder_srv);
        drop(cb);
        drop(trans_cb);
        drop(blend);
        drop(sampler);
        drop(ps);
        drop(vs);
        drop(trans_ps);
        drop(trans_vs);

        if device_lost {
            release_cached_picker_factories();
            drop(ctx);
            drop(factory);
            drop(dev);
            return PickerExitAction::None;
        }

        let pre_new = predecoded_new_slot.lock().ok().and_then(|mut g| g.take());
        let pre_old = predecoded_old_slot.lock().ok().and_then(|mut g| g.take());

        match pending_close {
            Some(PendingClose::ApplyLocal(path, target_monitor_override)) => PickerExitAction::ApplyLocal {
                path,
                target_monitor_override,
                d3d: (dev, ctx, factory),
                predecoded_new: pre_new,
                predecoded_old: pre_old,
            },
            Some(PendingClose::Random) => {
                park_warm_d3d11(dev, ctx, factory);
                PickerExitAction::Random
            }
            Some(PendingClose::OpenSettings) => {
                park_warm_d3d11(dev, ctx, factory);
                PickerExitAction::OpenSettings
            }
            Some(PendingClose::Dismiss) | None => {
                park_warm_d3d11(dev, ctx, factory);
                PickerExitAction::None
            }
        }
    }
}

fn wrap_mod(val: i32, m: usize) -> usize {
    if m == 0 {
        return 0;
    }
    let m = m as i32;
    (((val % m) + m) % m) as usize
}

fn slot_to_rel_step(slot: usize) -> i32 {
    if slot == 0 {
        return 0;
    }
    let k = slot.div_ceil(2) as i32;
    if slot % 2 == 1 { k } else { -k }
}

fn visible_slot_count(style: PickerStyle, count: usize) -> usize {
    let desired = match style {
        PickerStyle::Coverflow | PickerStyle::Accordion => 11,
        PickerStyle::RadialFan => 9,
        PickerStyle::Orbit | PickerStyle::FilmRoll => 7,
        PickerStyle::Cards => 5,
    };
    POOL_SIZE.min(desired).min(count.max(1))
}

struct PickerLayout {
    scale: f32,
    cx: f32,
    cy: f32,
    day_px: f32,
    date_px: f32,
    time_px: f32,
    search_px: f32,
    seg_px: f32,
    meta_px: f32,
    hint_key_px: f32,
    hint_lbl_px: f32,
    day_rect: D2D_RECT_F,
    date_rect: D2D_RECT_F,
    time_rect: D2D_RECT_F,
    search_rect: D2D_RECT_F,
    seg_outer: D2D_RECT_F,
    seg_local_rect: D2D_RECT_F,
    seg_wh_rect: D2D_RECT_F,
    seg_we_rect: D2D_RECT_F,
    bottom_meta_rect: D2D_RECT_F,
    bottom_hints_rect: D2D_RECT_F,
    stage_top: f32,
    stage_bottom: f32,
    stage_avail_h: f32,
}

/// Computes strictly non-overlapping responsive layout rects inside a monitor's safe work area.
fn compute_picker_layout(wf: f32, hf: f32, dpi: f32) -> PickerLayout {
    compute_picker_layout_in_work(0.0, 0.0, wf, hf, dpi)
}

fn compute_picker_layout_in_work(
    ox: f32,
    oy: f32,
    wf: f32,
    hf: f32,
    dpi: f32,
) -> PickerLayout {
    let dpi = dpi.max(0.75);
    let v_fit = (hf / (820.0 * dpi)).clamp(0.45, 1.0);
    let h_fit = (wf / (1120.0 * dpi)).clamp(0.55, 1.0);
    let s = dpi * v_fit;
    let hs = dpi * h_fit.min(v_fit);

    let cx = ox + wf * 0.5;
    let header_top = oy + (hf * 0.042).clamp(12.0 * s, 60.0 * dpi);

    // Top-right clickable Local / Wallhaven / WE segmented toggle
    let seg_h = (36.0 * hs).clamp(26.0, 44.0 * dpi);
    let seg_local_w = (68.0 * hs).clamp(48.0, 96.0 * dpi);
    let seg_wh_w = (96.0 * hs).clamp(68.0, 134.0 * dpi);
    let seg_we_w = (50.0 * hs).clamp(38.0, 74.0 * dpi);
    let seg_pad = (3.0 * hs).max(2.0);
    let seg_total_w = seg_local_w + seg_wh_w + seg_we_w + seg_pad * 2.0;
    let seg_right = ox + wf - (24.0 * hs).max(12.0);
    let seg_top = oy + ((header_top - oy) * 0.72).clamp(12.0 * hs, 28.0 * dpi);
    let seg_outer = D2D_RECT_F {
        left: seg_right - seg_total_w,
        top: seg_top,
        right: seg_right,
        bottom: seg_top + seg_h,
    };
    let seg_local_rect = D2D_RECT_F {
        left: seg_outer.left + seg_pad,
        top: seg_outer.top + seg_pad,
        right: seg_outer.left + seg_pad + seg_local_w,
        bottom: seg_outer.bottom - seg_pad,
    };
    let seg_wh_rect = D2D_RECT_F {
        left: seg_local_rect.right,
        top: seg_outer.top + seg_pad,
        right: seg_local_rect.right + seg_wh_w,
        bottom: seg_outer.bottom - seg_pad,
    };
    let seg_we_rect = D2D_RECT_F {
        left: seg_wh_rect.right,
        top: seg_outer.top + seg_pad,
        right: seg_outer.right - seg_pad,
        bottom: seg_outer.bottom - seg_pad,
    };

    // Centered clock header clamped horizontally so it never touches the top-right toggle
    let max_day_half_w = ((seg_outer.left - cx) - 16.0 * hs).max(100.0);
    let day_half_w = (320.0 * hs).min(max_day_half_w);
    let day_px = (36.0 * s).clamp(18.0, hf * 0.048);
    let date_px = (12.0 * s).clamp(10.0, 22.0);
    let time_px = (11.5 * s).clamp(9.5, 20.0);

    let day_h = (day_px * 1.26).ceil();
    let day_rect = D2D_RECT_F {
        left: cx - day_half_w,
        top: header_top,
        right: cx + day_half_w,
        bottom: header_top + day_h,
    };
    let date_top = day_rect.bottom + 2.0 * s;
    let date_h = (date_px * 1.48).ceil();
    let date_rect = D2D_RECT_F {
        left: cx - (180.0 * hs).min(day_half_w),
        top: date_top,
        right: cx + (180.0 * hs).min(day_half_w),
        bottom: date_top + date_h,
    };
    let time_top = date_rect.bottom + 1.0 * s;
    let time_h = (time_px * 1.45).ceil();
    let time_rect = D2D_RECT_F {
        left: date_rect.left,
        top: time_top,
        right: date_rect.right,
        bottom: time_top + time_h,
    };

    let search_w = (320.0 * hs).min(wf * 0.42).max(180.0);
    let search_h = (38.0 * s).clamp(28.0, 48.0 * dpi);
    let search_top = time_rect.bottom + (12.0 * s).max(6.0);
    let search_rect = D2D_RECT_F {
        left: cx - search_w * 0.5,
        top: search_top,
        right: cx + search_w * 0.5,
        bottom: search_top + search_h,
    };

    // Larger, calm bottom keycap hint bar + metadata line above it (strictly above taskbar!)
    let hint_lbl_px = (13.0 * s).clamp(10.5, 22.0);
    let hint_key_px = (12.0 * s).clamp(10.0, 20.0);
    let meta_px = (13.5 * s).clamp(11.0, 24.0);
    let search_px = (13.0 * s).clamp(10.5, 22.0);
    let seg_px = (12.0 * hs).clamp(10.0, 20.0);

    let bottom_pad = (16.0 * s).clamp(8.0, 26.0 * dpi);
    let hint_cap_h = (26.0 * s).clamp(20.0, 36.0 * dpi);
    let bottom_hints_rect = D2D_RECT_F {
        left: ox + 16.0 * s,
        top: oy + hf - bottom_pad - hint_cap_h,
        right: ox + wf - 16.0 * s,
        bottom: oy + hf - bottom_pad,
    };
    let meta_gap = (10.0 * s).max(6.0);
    let meta_h = (24.0 * s).clamp(18.0, 34.0 * dpi);
    let bottom_meta_rect = D2D_RECT_F {
        left: ox + 48.0 * s,
        top: bottom_hints_rect.top - meta_gap - meta_h,
        right: ox + wf - 48.0 * s,
        bottom: bottom_hints_rect.top - meta_gap,
    };

    // Strictly bounded card stage between search box and bottom metadata
    let stage_gap = (16.0 * s).clamp(10.0, 24.0 * dpi);
    let stage_top = search_rect.bottom + stage_gap;
    let stage_bottom = bottom_meta_rect.top - stage_gap;
    let stage_avail_h = (stage_bottom - stage_top).max(80.0);
    let cy = (stage_top + stage_bottom) * 0.5;

    PickerLayout {
        scale: s,
        cx,
        cy,
        day_px,
        date_px,
        time_px,
        search_px,
        seg_px,
        meta_px,
        hint_key_px,
        hint_lbl_px,
        day_rect,
        date_rect,
        time_rect,
        search_rect,
        seg_outer,
        seg_local_rect,
        seg_wh_rect,
        seg_we_rect,
        bottom_meta_rect,
        bottom_hints_rect,
        stage_top,
        stage_bottom,
        stage_avail_h,
    }
}

/// Multi-tap soft text shadow so light typography stays crisp on bright undimmed wallpapers.
#[allow(clippy::too_many_arguments)]
unsafe fn draw_text_soft_shadow(
    rt: &ID2D1RenderTarget,
    text: &[u16],
    fmt: &IDWriteTextFormat,
    rect: D2D_RECT_F,
    fg: &ID2D1SolidColorBrush,
    shadow: &ID2D1SolidColorBrush,
    scale: f32,
    strength: f32,
    opts: windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS,
) {
    let taps: [(f32, f32, f32); 5] = [
        (0.0, 2.2 * scale, 0.34),
        (-1.1 * scale, 1.1 * scale, 0.24),
        (1.1 * scale, 1.1 * scale, 0.24),
        (0.0, -0.7 * scale, 0.16),
        (0.0, 1.0 * scale, 0.42),
    ];
    for (dx, dy, w) in taps {
        shadow.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: (strength * w).clamp(0.0, 0.85) });
        let r = D2D_RECT_F {
            left: rect.left + dx,
            top: rect.top + dy,
            right: rect.right + dx,
            bottom: rect.bottom + dy,
        };
        rt.DrawText(text, fmt, &r, shadow, opts, DWRITE_MEASURING_MODE_NATURAL);
    }
    rt.DrawText(text, fmt, &rect, fg, opts, DWRITE_MEASURING_MODE_NATURAL);
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_layout_soft_shadow(
    rt: &ID2D1RenderTarget,
    layout: &IDWriteTextLayout,
    origin: D2D_POINT_2F,
    fg: &ID2D1SolidColorBrush,
    shadow: &ID2D1SolidColorBrush,
    scale: f32,
    strength: f32,
    opts: windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS,
) {
    let taps: [(f32, f32, f32); 5] = [
        (0.0, 2.0 * scale, 0.34),
        (-scale, scale, 0.24),
        (scale, scale, 0.24),
        (0.0, -0.6 * scale, 0.16),
        (0.0, 0.9 * scale, 0.42),
    ];
    for (dx, dy, w) in taps {
        shadow.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: (strength * w).clamp(0.0, 0.85) });
        rt.DrawTextLayout(D2D_POINT_2F { x: origin.x + dx, y: origin.y + dy }, layout, shadow, opts);
    }
    rt.DrawTextLayout(origin, layout, fg, opts);
}

/// Soft layered drop shadow beneath floating glass pills (search box, source switch, keycaps).
/// Raycast-inspired 1 px top-edge inset specular highlight simulating physical machined dark glass.
unsafe fn draw_top_specular_line(
    rt: &ID2D1RenderTarget,
    rect: D2D_RECT_F,
    radius: f32,
    brush: &ID2D1SolidColorBrush,
    scale: f32,
) {
    let inset = (radius * 0.72).max(4.0 * scale);
    if rect.right - rect.left <= inset * 2.0 + 4.0 {
        return;
    }
    let y = rect.top + 1.0 * scale;
    rt.DrawLine(
        D2D_POINT_2F { x: rect.left + inset, y },
        D2D_POINT_2F { x: rect.right - inset, y },
        brush,
        (1.0 * scale).max(1.0),
        None,
    );
}

unsafe fn draw_rounded_soft_shadow(
    rt: &ID2D1RenderTarget,
    rect: D2D_RECT_F,
    radius: f32,
    shadow: &ID2D1SolidColorBrush,
    scale: f32,
    strength: f32,
) {
    let layers: [(f32, f32, f32); 2] = [
        (3.0 * scale, 3.0 * scale, 0.22),
        (1.2 * scale, 1.6 * scale, 0.34),
    ];
    for (spread, dy, w) in layers {
        shadow.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: (strength * w).clamp(0.0, 0.65) });
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.left - spread,
                top: rect.top - spread * 0.4 + dy,
                right: rect.right + spread,
                bottom: rect.bottom + spread + dy,
            },
            radiusX: radius + spread * 0.5,
            radiusY: radius + spread * 0.5,
        };
        rt.FillRoundedRectangle(&rr, shadow);
    }
}

/// Verifies zero overlap between header (day/date/time/search/toggle), cards, and bottom chrome
/// across all styles, card edge modes, and common resolutions / DPIs.
pub fn self_test_picker_layout() -> Result<(), String> {
    let cases: [(f32, f32, f32); 12] = [
        (1280.0, 720.0, 1.0),
        (1280.0, 720.0, 1.25),
        (1280.0, 720.0, 1.5),
        (1280.0, 720.0, 2.0),
        (1366.0, 768.0, 1.25),
        (1680.0, 1050.0, 1.0),
        (1920.0, 1080.0, 1.0),
        (1920.0, 1080.0, 1.5),
        (1920.0, 1080.0, 2.0),
        (2560.0, 1440.0, 1.0),
        (2560.0, 1440.0, 1.5),
        (3840.0, 2160.0, 2.0),
    ];
    let styles = [PickerStyle::Coverflow, PickerStyle::Cards, PickerStyle::Orbit];
    let edges_list = [CardEdges::Clean, CardEdges::Framed];

    for (wf, hf, dpi) in cases {
        let lay = compute_picker_layout(wf, hf, dpi);
        if !(lay.day_rect.bottom <= lay.date_rect.top
            && lay.date_rect.bottom <= lay.time_rect.top
            && lay.time_rect.bottom < lay.search_rect.top
            && lay.search_rect.bottom < lay.stage_top
            && lay.stage_top < lay.stage_bottom
            && lay.stage_bottom < lay.bottom_meta_rect.top
            && lay.bottom_meta_rect.bottom < lay.bottom_hints_rect.top
            && lay.bottom_hints_rect.bottom < hf)
        {
            return Err(format!("Chrome vertical ordering invalid at {wf}x{hf} @{dpi}x"));
        }
        if lay.day_rect.right >= lay.seg_outer.left {
            return Err(format!(
                "Day header overlapped Local/Wallhaven switch at {wf}x{hf} @{dpi}x (day_r={:.1}, seg_l={:.1})",
                lay.day_rect.right, lay.seg_outer.left
            ));
        }

        for style in styles {
            for edges in edges_list {
                for off in -5..=5 {
                    let mut p = compute_style_pose(
                        style,
                        edges,
                        off as f32,
                        lay.cx,
                        lay.cy,
                        wf,
                        lay.stage_avail_h,
                        dpi,
                        16.0 * dpi,
                    );
                    if !p.is_hero {
                        p.scale *= 1.03; // worst-case hover expansion
                    }
                    let card_top = p.y - p.h * p.scale * 0.5;
                    let card_bottom = p.y + p.h * p.scale * 0.5;
                    if card_top < lay.search_rect.bottom + 4.0 {
                        return Err(format!(
                            "Card overlapped search box at {wf}x{hf} @{dpi}x ({style:?}/{edges:?}/off={off}: card_top={card_top:.1}, search_bottom={:.1})",
                            lay.search_rect.bottom
                        ));
                    }
                    if card_bottom > lay.bottom_meta_rect.top - 4.0 {
                        return Err(format!(
                            "Card overlapped bottom text at {wf}x{hf} @{dpi}x ({style:?}/{edges:?}/off={off}: card_bottom={card_bottom:.1}, meta_top={:.1})",
                            lay.bottom_meta_rect.top
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn compute_style_pose(
    style: PickerStyle,
    edges: CardEdges,
    offset: f32,
    cx: f32,
    cy: f32,
    stage_w: f32,
    stage_avail_h: f32,
    dpi: f32,
    radius_card: f32,
) -> CardPose {
    let abs_off = offset.abs();
    let focus = (-(offset * offset) * 2.4).exp();
    let is_hero = abs_off < 0.48;
    let hw_raw = (1.0 - abs_off / 0.85).clamp(0.0, 1.0);
    let hero_weight = hw_raw * hw_raw * (3.0 - 2.0 * hw_raw);
    let is_clean = edges == CardEdges::Clean;
    // Strict vertical cap so cards NEVER touch the search box or bottom metadata at any DPI/resolution.
    let max_card_h = (stage_avail_h * 0.90).max(48.0);

    match style {
        // Default: Clean = upright square borderless cards (center slightly taller, ~5 per side fading outward);
        // Framed = slanted rounded cards with subtle accent border on center hero.
        PickerStyle::Coverflow => {
            let hero_h = (stage_avail_h * 0.85).min(560.0 * dpi).min(max_card_h);
            let hero_w = if is_clean {
                (hero_h * 0.54).min(stage_w * 0.142).max(52.0)
            } else {
                (hero_h * 0.56).min(stage_w * 0.148).max(54.0)
            };
            let step_x = if is_clean {
                (stage_w * 0.84 / 10.6).min(hero_w * 0.82)
            } else {
                (stage_w * 0.84 / 10.6).min(hero_w * 0.76)
            };
            let scale = if is_clean {
                (0.90 - abs_off * 0.056 + 0.10 * focus).clamp(0.58, 1.0)
            } else {
                (0.91 - abs_off * 0.068 + 0.09 * focus).clamp(0.54, 1.0)
            };
            let op = if is_clean {
                (1.0 - (abs_off - 1.8).max(0.0) * 0.24).clamp(0.14, 1.0)
            } else {
                (1.0 - (abs_off - 2.2).max(0.0) * 0.23).clamp(0.18, 1.0)
            };
            CardPose {
                x: cx + offset * step_x,
                y: cy,
                w: hero_w,
                h: hero_h,
                scale,
                rot: 0.0,
                skew_x: if is_clean { 0.0 } else { -0.15 },
                tilt_y: 0.0,
                corner_rad: if is_clean { 0.0 } else { radius_card },
                border_px: if is_clean { 0.0 } else { 1.8 * dpi * hero_weight },
                opacity: op,
                depth_dim: if is_clean {
                    (0.46 + 0.54 * (-abs_off * 0.28).exp()).clamp(0.36, 1.0)
                } else {
                    (0.34 + 0.66 * (-abs_off * 0.34).exp()).clamp(0.28, 1.0)
                },
                z: 220 - (abs_off * 30.0) as i32,
                is_hero,
                hero_weight,
            }
        }
        // Cards: centered 16:9 hero with two smaller fading cards each side.
        PickerStyle::Cards => {
            let max_w_from_h = max_card_h * (16.0 / 9.0);
            let hero_w = (stage_w * 0.44)
                .min(stage_avail_h * 0.86 * (16.0 / 9.0))
                .min(max_w_from_h)
                .max(80.0);
            let hero_h = (hero_w * (9.0 / 16.0)).min(max_card_h);
            let step_x = hero_w * 0.54;
            let scale = (0.78 - abs_off * 0.10 + 0.22 * focus).clamp(0.46, 1.0);
            let op = (1.0 - abs_off * 0.32).clamp(0.16, 1.0);
            CardPose {
                x: cx + offset * step_x,
                y: cy,
                w: hero_w,
                h: hero_h,
                scale,
                rot: 0.0,
                skew_x: 0.0,
                tilt_y: 0.0,
                corner_rad: if is_clean { 0.0 } else { radius_card },
                border_px: if is_clean { 0.0 } else { (0.8 + 1.0 * hero_weight) * dpi },
                opacity: op,
                depth_dim: (0.52 + 0.48 * focus).clamp(0.45, 1.0),
                z: 220 - (abs_off * 30.0) as i32,
                is_hero,
                hero_weight,
            }
        }
        // Orbit: upright cards arranged on a subtle arc, clean without any neon glass frame.
        PickerStyle::Orbit => {
            let hero_h = (stage_avail_h * 0.88).min(580.0 * dpi).min(max_card_h);
            let hero_w = (hero_h * 0.54).min(stage_w * 0.175).max(56.0);
            let theta = offset * 0.56;
            let cos_t = theta.cos().max(0.0);
            let sin_t = theta.sin();
            let scale = (0.68 + 0.32 * cos_t.powf(0.85)).clamp(0.60, 1.0);
            let op = if abs_off < 1.35 {
                (1.0 - abs_off * 0.08).clamp(0.80, 1.0)
            } else {
                (1.0 - (abs_off - 1.0) * 0.58).clamp(0.0, 0.80)
            };
            CardPose {
                x: cx + sin_t * (hero_w * 1.62),
                y: cy,
                w: hero_w,
                h: hero_h,
                scale,
                rot: 0.0,
                skew_x: 0.0,
                tilt_y: 0.0,
                corner_rad: if is_clean { 0.0 } else { radius_card },
                border_px: if is_clean { 0.0 } else { 1.8 * dpi * hero_weight },
                opacity: op,
                depth_dim: (0.46 + 0.54 * cos_t.powf(1.25)).clamp(0.42, 1.0),
                z: 200 - (abs_off * 40.0) as i32,
                is_hero,
                hero_weight,
            }
        }
        // Accordion: slender vertical slices; the focused slice unfolds wide while siblings fold cleanly.
        PickerStyle::Accordion => {
            let hero_h = (stage_avail_h * 0.86).min(560.0 * dpi).min(max_card_h);
            let open_w = (stage_w * 0.34).min(hero_h * 1.48).max(110.0);
            let slim_w = (stage_w * 0.048).clamp(30.0 * dpi, 72.0 * dpi);
            let gap = (8.0 * dpi).clamp(4.0, 12.0);
            let expand_f = (-(offset * offset) * 2.6).exp();
            let w = slim_w + (open_w - slim_w) * expand_f;
            // Smooth continuous cumulative X offset (exact at integers, seamless mid-scroll)
            let sgn = offset.signum();
            let first = abs_off.min(1.0);
            let rest = (abs_off - 1.0).max(0.0);
            let x_dist = first * (0.5 * (open_w + slim_w) + gap) + rest * (slim_w + gap);
            let op = (1.0 - (abs_off - 3.6).max(0.0) * 0.35).clamp(0.16, 1.0);
            CardPose {
                x: cx + sgn * x_dist,
                y: cy,
                w,
                h: hero_h,
                scale: 0.94 + 0.06 * expand_f,
                rot: 0.0,
                skew_x: 0.0,
                tilt_y: 0.0,
                corner_rad: if is_clean { 4.0 * dpi } else { radius_card * 0.85 },
                border_px: if is_clean { 0.0 } else { (0.8 + 1.0 * hero_weight) * dpi },
                opacity: op,
                depth_dim: (0.42 + 0.58 * expand_f).clamp(0.38, 1.0),
                z: 220 - (abs_off * 24.0) as i32,
                is_hero,
                hero_weight,
            }
        }
        // Film Roll: high-momentum horizontal 16:10 cinema filmstrip with crisp weighted center lift.
        PickerStyle::FilmRoll => {
            let max_w_from_h = max_card_h * 0.86 * 1.60;
            let frame_w = (stage_w * 0.255).min(max_w_from_h).max(88.0);
            let frame_h = (frame_w * 0.625).min(max_card_h * 0.86);
            let gap = (16.0 * dpi).clamp(8.0, 26.0);
            let step_x = frame_w + gap;
            let scale = (0.90 + 0.14 * focus).clamp(0.86, 1.04);
            let lift_y = -6.0 * dpi * focus;
            let op = (1.0 - (abs_off - 1.8).max(0.0) * 0.32).clamp(0.18, 1.0);
            CardPose {
                x: cx + offset * step_x,
                y: cy + lift_y,
                w: frame_w,
                h: frame_h,
                scale,
                rot: 0.0,
                skew_x: 0.0,
                tilt_y: 0.0,
                corner_rad: if is_clean { 2.0 * dpi } else { radius_card * 0.65 },
                border_px: if is_clean { 0.0 } else { (0.9 + 1.1 * hero_weight) * dpi },
                opacity: op,
                depth_dim: (0.50 + 0.50 * focus).clamp(0.45, 1.0),
                z: 220 - (abs_off * 25.0) as i32,
                is_hero,
                hero_weight,
            }
        }
        // Radial Fan: sweeping angled blades arcing smoothly from the right edge inside safe stage bounds.
        PickerStyle::RadialFan => {
            let hero_h = (stage_avail_h * 0.62).min(420.0 * dpi).min(max_card_h * 0.72);
            let hero_w = (hero_h * 1.55).min(stage_w * 0.38).max(96.0);
            let theta = offset * 0.24;
            let arc_rx = (stage_w * 0.24).min(380.0 * dpi);
            let max_dy = ((stage_avail_h - hero_h) * 0.44).max(14.0);
            let x = cx + (1.0 - theta.cos()) * arc_rx + offset.abs() * (14.0 * dpi);
            let y = cy + (theta.sin() * (max_dy * 1.15)).clamp(-max_dy, max_dy);
            let scale = (0.76 + 0.24 * focus - abs_off * 0.045).clamp(0.56, 1.0);
            let rot = (-offset * 6.5).clamp(-26.0, 26.0);
            let op = (1.0 - (abs_off - 1.5).max(0.0) * 0.28).clamp(0.14, 1.0);
            CardPose {
                x,
                y,
                w: hero_w,
                h: hero_h,
                scale,
                rot,
                skew_x: 0.0,
                tilt_y: 0.0,
                corner_rad: if is_clean { 3.0 * dpi } else { radius_card },
                border_px: if is_clean { 0.0 } else { (0.8 + 1.1 * hero_weight) * dpi },
                opacity: op,
                depth_dim: (0.44 + 0.56 * focus).clamp(0.36, 1.0),
                z: 220 - (abs_off * 30.0) as i32,
                is_hero,
                hero_weight,
            }
        }
    }
}

pub fn self_test_directcomposition() -> Result<[u8; 4], String> {
    let (dev, ctx, factory) = create_d3d11_device().ok_or("D3D11 device failed")?;
    let shaders = get_shader_bytecodes()?;

    unsafe {
        let mut vs: Option<ID3D11VertexShader> = None;
        let mut ps: Option<ID3D11PixelShader> = None;
        dev.CreateVertexShader(&shaders.picker_vs, None, Some(&mut vs))
            .map_err(|e| format!("CreateVS: {e}"))?;
        dev.CreatePixelShader(&shaders.picker_ps, None, Some(&mut ps))
            .map_err(|e| format!("CreatePS: {e}"))?;
        let vs = vs.ok_or("null picker VS")?;
        let ps = ps.ok_or("null picker PS")?;

        let samp_desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            ..Default::default()
        };
        let mut sampler: Option<ID3D11SamplerState> = None;
        dev.CreateSamplerState(&samp_desc, Some(&mut sampler))
            .map_err(|e| format!("CreateSampler: {e}"))?;
        let sampler = sampler.ok_or("null sampler")?;

        let blend_desc = D3D11_BLEND_DESC {
            RenderTarget: [D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            }; 8],
            ..Default::default()
        };
        let mut blend: Option<ID3D11BlendState> = None;
        dev.CreateBlendState(&blend_desc, Some(&mut blend))
            .map_err(|e| format!("CreateBlend: {e}"))?;
        let blend = blend.ok_or("null blend")?;

        let cb_desc = D3D11_BUFFER_DESC {
            ByteWidth: std::mem::size_of::<CardCB>() as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let mut cb: Option<ID3D11Buffer> = None;
        dev.CreateBuffer(&cb_desc, None, Some(&mut cb))
            .map_err(|e| format!("CreateCardCB: {e}"))?;
        let cb = cb.ok_or("null CardCB")?;

        let test_img = RgbaImage {
            width: 4,
            height: 4,
            orig_width: 4,
            orig_height: 4,
            pixels: [122, 162, 247, 255].repeat(16),
        };
        let test_srv = create_texture_srv(&dev, &test_img).ok_or("test card SRV failed")?;

        let rt_desc = D3D11_TEXTURE2D_DESC {
            Width: 128,
            Height: 128,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..Default::default()
        };
        let mut off_tex: Option<ID3D11Texture2D> = None;
        dev.CreateTexture2D(&rt_desc, None, Some(&mut off_tex))
            .map_err(|e| format!("CreateOffscreenRT: {e}"))?;
        let off_tex = off_tex.ok_or("null offscreen RT")?;
        let mut off_rtv: Option<ID3D11RenderTargetView> = None;
        dev.CreateRenderTargetView(&off_tex, None, Some(&mut off_rtv))
            .map_err(|e| format!("CreateOffscreenRTV: {e}"))?;
        let off_rtv = off_rtv.ok_or("null offscreen RTV")?;

        let st_desc = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..rt_desc
        };
        let mut staging: Option<ID3D11Texture2D> = None;
        dev.CreateTexture2D(&st_desc, None, Some(&mut staging))
            .map_err(|e| format!("CreateCardStaging: {e}"))?;
        let staging = staging.ok_or("null card staging")?;

        let clear = [0.0f32, 0.0, 0.0, 0.0];
        ctx.ClearRenderTargetView(&off_rtv, &clear);
        let vp = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: 128.0,
            Height: 128.0,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        ctx.RSSetViewports(Some(&[vp]));
        ctx.OMSetRenderTargets(Some(&[Some(off_rtv)]), None);
        ctx.OMSetBlendState(&blend, None, 0xFFFFFFFF);
        ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
        ctx.VSSetShader(&vs, None);
        ctx.PSSetShader(&ps, None);
        ctx.PSSetSamplers(0, Some(&[Some(sampler.clone())]));
        ctx.VSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
        ctx.PSSetConstantBuffers(0, Some(&[Some(cb.clone())]));

        let card_cb = CardCB {
            viewport_size: [128.0, 128.0],
            center_px: [64.0, 64.0],
            half_size_px: [40.0, 30.0],
            uv_scale: [1.0, 1.0],
            rotation_rad: 0.0,
            skew_x: 0.0,
            tilt_y: 0.0,
            corner_rad_px: 8.0,
            opacity: 1.0,
            border_px: 0.0,
            depth_dim: 1.0,
            shadow_strength: 0.0,
            border_color: [1.0, 1.0, 1.0, 1.0],
            pass_mode: 0.0,
            backdrop_dim: 0.0,
            uv_offset: [0.0, 0.0],
            wp_pos_mode: 0.0,
            light_pos_norm: [0.0, 0.0],
                            sheen_strength: 0.0,
        };
        ctx.UpdateSubresource(&cb, 0, None, &card_cb as *const _ as *const _, 0, 0);
        ctx.PSSetShaderResources(0, Some(&[Some(test_srv.clone())]));
        ctx.Draw(4, 0);
        ctx.OMSetRenderTargets(None, None);
        ctx.CopyResource(&staging, &off_tex);

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .map_err(|e| format!("Map card staging: {e}"))?;
        let pitch = mapped.RowPitch as usize;
        let ptr = mapped.pData as *const u8;
        let center_off = 64 * pitch + 64 * 4;
        let corner_off = 2 * pitch + 2 * 4;
        let center_bgra = [
            *ptr.add(center_off),
            *ptr.add(center_off + 1),
            *ptr.add(center_off + 2),
            *ptr.add(center_off + 3),
        ];
        let corner_bgra = [
            *ptr.add(corner_off),
            *ptr.add(corner_off + 1),
            *ptr.add(corner_off + 2),
            *ptr.add(corner_off + 3),
        ];
        ctx.Unmap(&staging, 0);

        if center_bgra[0] < 230 || center_bgra[1] < 145 || center_bgra[2] < 105 || center_bgra[3] < 250 {
            return Err(format!("Card draw produced wrong center BGRA={center_bgra:?}"));
        }
        if corner_bgra[3] != 0 {
            return Err(format!("Outside card was not transparent BGRA={corner_bgra:?}"));
        }

        let cls = to_wide_null("WallFlowRustSelfTestDComp");
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(picker_wndproc),
            hInstance: hinst.into(),
            hCursor: arrow,
            lpszClassName: PCWSTR(cls.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW,
            PCWSTR(cls.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            -32000,
            -32000,
            128,
            128,
            None,
            None,
            hinst,
            None,
        )
        .map_err(|e| format!("CreateWindowExW: {e}"))?;

        let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: 128,
            Height: 128,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        let swap = factory
            .CreateSwapChainForComposition(&dev, &sc_desc, None)
            .map_err(|e| {
                let _ = DestroyWindow(hwnd);
                format!("CreateSwapChainForComposition: {e}")
            })?;

        let dxgi_dev: IDXGIDevice = dev.cast().map_err(|e| format!("IDXGIDevice: {e}"))?;
        let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi_dev).map_err(|e| {
            let _ = DestroyWindow(hwnd);
            format!("DCompositionCreateDevice: {e}")
        })?;
        let target = dcomp.CreateTargetForHwnd(hwnd, true).map_err(|e| {
            let _ = DestroyWindow(hwnd);
            format!("CreateTargetForHwnd: {e}")
        })?;
        let visual = dcomp.CreateVisual().map_err(|e| {
            let _ = DestroyWindow(hwnd);
            format!("CreateVisual: {e}")
        })?;
        visual.SetContent(&swap).map_err(|e| format!("SetContent: {e}"))?;
        target.SetRoot(&visual).map_err(|e| format!("SetRoot: {e}"))?;
        dcomp.Commit().map_err(|e| format!("Commit: {e}"))?;

        let back: ID3D11Texture2D = swap.GetBuffer(0).map_err(|e| format!("GetBuffer: {e}"))?;
        let mut rtv: Option<ID3D11RenderTargetView> = None;
        dev.CreateRenderTargetView(&back, None, Some(&mut rtv))
            .map_err(|e| format!("CreateRTV: {e}"))?;
        let rtv = rtv.ok_or("null swap RTV")?;

        let d2d_factory: ID2D1Factory =
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                .map_err(|e| format!("D2D1CreateFactory: {e}"))?;
        let dxgi_surface: IDXGISurface = back.cast().map_err(|e| format!("IDXGISurface: {e}"))?;
        let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let d2d_rt: ID2D1RenderTarget = d2d_factory
            .CreateDxgiSurfaceRenderTarget(&dxgi_surface, &rt_props)
            .map_err(|e| format!("CreateDxgiSurfaceRenderTarget: {e}"))?;
        let brush = d2d_rt
            .CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }, None)
            .map_err(|e| format!("CreateSolidColorBrush: {e}"))?;

        let dim_cb = CardCB {
            pass_mode: 1.0,
            opacity: 0.86,
            border_color: [11.0 / 255.0, 12.0 / 255.0, 15.0 / 255.0, 1.0],
            ..card_cb
        };
        for _ in 0..2 {
            ctx.ClearRenderTargetView(&rtv, &clear);
            ctx.RSSetViewports(Some(&[vp]));
            ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            ctx.OMSetBlendState(&blend, None, 0xFFFFFFFF);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            ctx.VSSetShader(&vs, None);
            ctx.PSSetShader(&ps, None);
            ctx.PSSetSamplers(0, Some(&[Some(sampler.clone())]));
            ctx.VSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
            ctx.UpdateSubresource(&cb, 0, None, &dim_cb as *const _ as *const _, 0, 0);
            ctx.PSSetShaderResources(0, Some(&[Some(test_srv.clone())]));
            ctx.Draw(4, 0);
            ctx.UpdateSubresource(&cb, 0, None, &card_cb as *const _ as *const _, 0, 0);
            ctx.PSSetShaderResources(0, Some(&[Some(test_srv.clone())]));
            ctx.Draw(4, 0);
            ctx.OMSetRenderTargets(None, None);
            ctx.Flush();
            d2d_rt.BeginDraw();
            d2d_rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: 4.0, top: 4.0, right: 64.0, bottom: 24.0 },
                    radiusX: 6.0,
                    radiusY: 6.0,
                },
                &brush,
            );
            d2d_rt.EndDraw(None, None).map_err(|e| format!("D2D EndDraw: {e}"))?;
            swap.Present(0, DXGI_PRESENT(0)).ok().map_err(|e| format!("Present: {e}"))?;
        }

        let _ = DestroyWindow(hwnd);
        Ok(center_bgra)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win_util::DEFAULT_ACCENT;

    fn dummy_img(w: u32, h: u32) -> Arc<RgbaImage> {
        Arc::new(RgbaImage {
            width: w,
            height: h,
            orig_width: w,
            orig_height: h,
            pixels: vec![0u8; (w * h * 4) as usize],
        })
    }

    #[test]
    fn thumb_mem_cache_respects_lru_and_capacity_cap() {
        let mut cache = ThumbMemCache::new(3, 16 * 1024 * 1024);
        cache.insert("a".into(), dummy_img(2, 2), DEFAULT_ACCENT);
        cache.insert("b".into(), dummy_img(2, 2), DEFAULT_ACCENT);
        cache.insert("c".into(), dummy_img(2, 2), DEFAULT_ACCENT);
        // Touch "a" so "b" becomes least-recently-used.
        assert!(cache.get("a").is_some());
        cache.insert("d".into(), dummy_img(2, 2), DEFAULT_ACCENT);
        assert_eq!(cache.entries.len(), 3);
        assert!(cache.get("b").is_none(), "LRU entry 'b' should be evicted");
        assert!(cache.get("a").is_some());
        assert!(cache.get("c").is_some());
        assert!(cache.get("d").is_some());
        cache.clear();
        assert!(cache.entries.is_empty());
    }

    #[test]
    fn priority_thumb_queue_pops_nearest_to_center_and_prunes_stale() {
        let gen_id = AtomicU64::new(1);
        let q = PriorityThumbQueue::new();
        q.update_center(50, 200);
        for &(idx, pos) in &[(1, 10), (2, 48), (3, 50), (4, 53), (5, 190)] {
            q.push(LocalThumbJob {
                gen_id: 1,
                item_idx: idx,
                filter_pos: pos,
                path: PathBuf::new(),
                max_w: 960,
            });
        }
        // Distance from 50 on len=200: pos 50 (d=0), 48 (d=2), 53 (d=3); pos 10 (d=40) & 190 (d=60) pruned (>36)!
        let first = q.pop_nearest(&gen_id).expect("first");
        let second = q.pop_nearest(&gen_id).expect("second");
        let third = q.pop_nearest(&gen_id).expect("third");
        assert_eq!(first.filter_pos, 50);
        assert_eq!(second.filter_pos, 48);
        assert_eq!(third.filter_pos, 53);
        q.close();
        assert!(q.pop_nearest(&gen_id).is_none(), "stale far jobs must be pruned");
    }

    #[test]
    fn circular_distance_handles_wraparound() {
        assert_eq!(circular_dist(0, 99, 100), 1);
        assert_eq!(circular_dist(98, 2, 100), 4);
        assert_eq!(circular_dist(50, 50, 100), 0);
    }

    #[test]
    fn motion_physics_and_accent_math_pass_unit_tests() {
        crate::motion::self_test_motion().expect("motion self-test");
        crate::win_util::self_test_accent_color_conversion().expect("accent math self-test");
    }

    #[test]
    fn transition_cancel_generation_increments_monotonically() {
        let g1 = crate::transition::cancel_active_transition();
        let g2 = crate::transition::cancel_active_transition();
        assert!(g2 > g1);
    }

    #[test]
    fn hlsl_shaders_compile_with_d3dcompile() {
        let sc = crate::shaders::get_shader_bytecodes().expect("HLSL shaders must compile cleanly");
        assert!(!sc.trans_vs.is_empty() && !sc.trans_ps.is_empty());
        assert!(!sc.picker_vs.is_empty() && !sc.picker_ps.is_empty());
    }

    #[test]
    fn all_picker_styles_pass_no_overlap_layout_check() {
        self_test_picker_layout().expect("All 6 picker styles must stay inside non-overlapping stage bounds");
    }

    #[test]
    fn wh_hd_queue_prioritizes_center_and_skips_far_cards() {
        let gen_id = AtomicU64::new(3);
        let q = WhHdQueue::new();
        q.update_center(10, 24);
        for &(idx, pos) in &[(1, 2), (2, 12), (3, 10), (4, 9), (5, 22)] {
            q.push(WhHdJob {
                gen_id: 3,
                item_idx: idx,
                filter_pos: pos,
                wh_id: format!("id{idx}"),
                full_url: "https://w.wallhaven.cc/full/aa/wallhaven-aa.jpg".into(),
                download_folder: String::new(),
            });
        }
        // Within distance <= 4 of center=10: pos 10 (d=0), pos 9 (d=1), pos 12 (d=2).
        // pos 2 (d=8) and pos 22 (d=12) wait until user scrolls near them!
        let j1 = q.pop_nearest(&gen_id).expect("center");
        let j2 = q.pop_nearest(&gen_id).expect("neighbor 1");
        let j3 = q.pop_nearest(&gen_id).expect("neighbor 2");
        assert_eq!(j1.filter_pos, 10);
        assert_eq!(j2.filter_pos, 9);
        assert_eq!(j3.filter_pos, 12);

        // Scroll to pos 2 -> pos 2 wakes up and pops immediately!
        q.update_center(2, 24);
        let j4 = q.pop_nearest(&gen_id).expect("scrolled-to card");
        assert_eq!(j4.filter_pos, 2);

        q.close();
        assert!(q.pop_nearest(&gen_id).is_none());
    }

    #[test]
    fn open_selection_sync_matches_exact_local_and_we_wallpapers() {
        let mk_local = |p: &str| PickerItem {
            name: p.into(),
            name_lower: p.to_lowercase(),
            full_path: PathBuf::from(p),
            is_online: false,
            is_we: false,
            we_id: String::new(),
            we_project_json: PathBuf::new(),
            we_badge: "",
            wh_id: String::new(),
            wh_full_url: String::new(),
            resolution_label: String::new(),
            img_w: 16,
            img_h: 9,
            accent: DEFAULT_ACCENT,
            srv: None,
            thumb_state: ThumbState::Unloaded,
            hd_state: HdState::Idle,
            hover_spring: Spring1D::new(0.0, OMEGA_HOVER),
        };
        let items = vec![
            mk_local(r"C:\Walls\alpha.jpg"),
            mk_local(r"C:\Walls\beta.png"),
            mk_local(r"C:\Walls\gamma.jpg"),
        ];
        let filt = vec![0, 1, 2];

        // Live Windows wallpaper overrides stale last_wallpaper cleanly
        let m1 = find_matching_local_item(
            &items,
            &filt,
            Some(std::path::Path::new(r"C:\Walls\gamma.jpg")),
            Some(r"C:\Walls\alpha.jpg"),
            r"C:\Walls\alpha.jpg",
        );
        assert_eq!(m1, Some(2));

        // When live wallpaper is not in this folder (external wallpaper), do NOT falsely snap to stale last_wallpaper
        let m2 = find_matching_local_item(
            &items,
            &filt,
            Some(std::path::Path::new(r"D:\Other\different.jpg")),
            Some(r"C:\Walls\alpha.jpg"),
            r"C:\Walls\alpha.jpg",
        );
        assert_eq!(m2, None);

        // Wallpaper Engine matching by WE config.json ID and by last_we_wallpaper path
        let mut we_items = vec![mk_local(""), mk_local("")];
        we_items[0].is_we = true;
        we_items[0].we_id = "111111".into();
        we_items[0].we_project_json = PathBuf::from(r"C:\Steam\431960\111111\project.json");
        we_items[1].is_we = true;
        we_items[1].we_id = "3275519832".into();
        we_items[1].we_project_json = PathBuf::from(r"C:\Steam\431960\3275519832\project.json");

        assert_eq!(
            find_matching_we_item(&we_items, &[0, 1], Some("3275519832"), ""),
            Some(1)
        );
        assert_eq!(
            find_matching_we_item(&we_items, &[0, 1], None, r"C:/Steam/431960/3275519832/project.json"),
            Some(1)
        );
    }

    #[test]
    fn arabic_filename_substring_filtering_works() {
        let stems = ["خلفية_جبال_الغروب", "سماء_الليل_١", "sunset_mountains"];
        let q = "جبال".trim().to_lowercase();
        let matched: Vec<&&str> = stems
            .iter()
            .filter(|s| s.to_lowercase().contains(&q))
            .collect();
        assert_eq!(matched, vec![&"خلفية_جبال_الغروب"]);

        let q_num = "الليل".to_lowercase();
        let matched_night: Vec<&&str> = stems
            .iter()
            .filter(|s| s.to_lowercase().contains(&q_num))
            .collect();
        assert_eq!(matched_night, vec![&"سماء_الليل_١"]);
    }

    #[test]
    fn thumb_mem_cache_respects_byte_budget() {
        // 1 MB cap; each item is 400 KB -> at most 2 items fit in RAM regardless of max_entries=96.
        let mut cache = ThumbMemCache::new(96, 1024 * 1024);
        let mk_img = || {
            Arc::new(RgbaImage {
                width: 320,
                height: 320,
                orig_width: 1920,
                orig_height: 1080,
                pixels: vec![0u8; 320 * 320 * 4],
            })
        };
        cache.insert("k1".into(), mk_img(), [1.0; 4]);
        cache.insert("k2".into(), mk_img(), [1.0; 4]);
        cache.insert("k3".into(), mk_img(), [1.0; 4]);
        assert!(cache.total_bytes <= 1024 * 1024);
        assert!(cache.get("k1").is_none(), "oldest LRU entry must be evicted by byte budget");
        assert!(cache.get("k2").is_some());
        assert!(cache.get("k3").is_some());
    }

    #[test]
    fn color_search_parses_hex_en_ar_and_ranks_closest_accent() {
        let hex = parse_color_search_query("#7AA2F7").expect("parse hex");
        assert!((hex[0] - 122.0 / 255.0).abs() < 0.01);
        assert!(parse_color_search_query("color:blue").is_some());
        assert!(parse_color_search_query("لون:أزرق").is_some());
        assert!(parse_color_search_query("mountain sunset").is_none());
        assert!(parse_color_search_query("#minimal").is_none(), "6-char non-hex tag stays tag search");

        let blue = parse_color_search_query("color:blue").unwrap();
        let d_blue = accent_color_distance(blue, [0.35, 0.55, 0.95, 1.0]);
        let d_red = accent_color_distance(blue, [0.92, 0.22, 0.22, 1.0]);
        assert!(d_blue < 0.05 && d_red > 0.50);
    }

    #[test]
    fn drag_drop_classifier_distinguishes_folders_images_and_unsupported_files() {
        let dir = std::env::temp_dir().join(format!("tayf_dnd_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img = dir.join("drop.webp");
        let txt = dir.join("readme.txt");
        std::fs::write(&img, b"RIFF0000WEBP").unwrap();
        std::fs::write(&txt, b"hello").unwrap();

        assert_eq!(classify_dropped_paths(std::slice::from_ref(&dir)), Some(DropAction::Folder(dir.clone())));
        assert_eq!(classify_dropped_paths(&[txt.clone(), img.clone()]), Some(DropAction::Image(img.clone())));
        assert_eq!(classify_dropped_paths(&[txt]), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn first_run_guide_steps_are_bilingual_and_bounded() {
        for lang in [AppLanguage::English, AppLanguage::Arabic] {
            assert!(first_run_guide_step(0, lang).is_none());
            for step in 1..=FIRST_RUN_GUIDE_STEPS {
                let (title, body, next) = first_run_guide_step(step, lang).expect("valid step");
                assert!(!title.is_empty() && !body.is_empty() && !next.is_empty());
            }
            assert!(first_run_guide_step(FIRST_RUN_GUIDE_STEPS + 1, lang).is_none());
        }
        assert_ne!(
            first_run_guide_step(1, AppLanguage::English).unwrap().0,
            first_run_guide_step(1, AppLanguage::Arabic).unwrap().0
        );
    }

    #[test]
    fn history_loader_skips_deleted_or_missing_files() {
        let dir = std::env::temp_dir().join(format!("tayf_hist_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let existing = dir.join("live.jpg");
        let missing = dir.join("deleted.jpg");
        std::fs::write(&existing, b"jpg").unwrap();

        let kept = existing_history_paths(&[
            missing.to_string_lossy().into_owned(),
            existing.to_string_lossy().into_owned(),
        ]);
        assert_eq!(kept, vec![existing]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn full_preview_state_machine_confirms_and_restores_on_esc() {
        let mut st = FullPreviewState::Inactive;
        let p = PathBuf::from("C:\\Wallpapers\\aurora.jpg");

        // Disabled -> confirms directly without entering preview
        assert_eq!(st.on_select(false, 2, p.clone()), FullPreviewAction::ConfirmApply);
        assert!(!st.is_active());

        // Enabled -> first Enter previews, Esc restores without applying
        assert_eq!(st.on_select(true, 2, p.clone()), FullPreviewAction::EnteredPreview);
        assert!(st.is_active());
        assert_eq!(st.on_escape(), FullPreviewAction::Restored);
        assert!(!st.is_active());
        assert_eq!(st.on_escape(), FullPreviewAction::Ignored);

        // Enabled -> first Enter previews, second Enter confirms apply
        assert_eq!(st.on_select(true, 3, p.clone()), FullPreviewAction::EnteredPreview);
        assert_eq!(st.on_select(true, 3, p), FullPreviewAction::ConfirmApply);
        assert!(!st.is_active());
    }

    #[test]
    fn command_palette_filters_en_ar_and_keywords() {
        let all = filter_palette_commands("", AppLanguage::English);
        assert_eq!(all.len(), PALETTE_COMMANDS.len());

        let layout = filter_palette_commands("layout", AppLanguage::English);
        assert!(layout.iter().any(|c| c.id == PaletteCommandId::NextLayout));

        let ar_settings = filter_palette_commands("إعدادات", AppLanguage::Arabic);
        assert!(ar_settings.iter().any(|c| c.id == PaletteCommandId::OpenSettings));

        let pal = filter_palette_commands("export palette", AppLanguage::English);
        assert_eq!(pal.len(), 1);
        assert_eq!(pal[0].id, PaletteCommandId::ExportPaletteJson);

        assert!(filter_palette_commands("zzzz_nonexistent_cmd", AppLanguage::English).is_empty());
    }
}
