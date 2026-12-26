use crate::config::{AppConfig, OriginKind, TransitionKind};
use crate::motion::{ease_out_cubic, expand_bezier, REDUCE_MOTION_DURATION_SECS};
use crate::shaders::get_shader_bytecodes;
use crate::win_util::{
    client_area_animations_enabled, cursor_pos, decode_image_file_wic, enum_monitors,
    find_desktop_host, get_wallpaper_for_monitor, prepare_wallpaper_for_windows,
    progman_workerw_children, set_windows_wallpaper, to_wide_null, transcoded_wallpaper_path,
    DesktopHost, MonitorRect, RgbaImage,
};
use rand::Rng;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WAIT_ABANDONED, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader,
    ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D,
    ID3D11VertexShader, D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET,
    D3D11_BIND_SHADER_RESOURCE, D3D11_BUFFER_DESC, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_MAPPED_SUBRESOURCE,
    D3D11_MAP_READ, D3D11_SAMPLER_DESC, D3D11_SDK_VERSION, D3D11_SUBRESOURCE_DATA,
    D3D11_TEXTURE2D_DESC, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_IMMUTABLE, D3D11_USAGE_STAGING, D3D11_VIEWPORT,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM,
    DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIDevice3, IDXGIFactory2, IDXGISwapChain1, DXGI_ERROR_DEVICE_REMOVED,
    DXGI_ERROR_DEVICE_RESET, DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::Win32::UI::HiDpi::{GetWindowDpiAwarenessContext, SetThreadDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetWindow, GetWindowLongPtrW,
    LoadCursorW, PeekMessageW, RegisterClassW, SetWindowPos, ShowWindow, TranslateMessage,
    GWL_STYLE, GW_HWNDNEXT, HWND_BOTTOM, IDC_ARROW, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_SHOWWINDOW, SW_SHOWNOACTIVATE, WINDOWPOS, WM_WINDOWPOSCHANGING, WNDCLASSW,
    WS_CHILD, WS_CLIPSIBLINGS, WS_DISABLED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};

const TRANSITION_MUTEX_NAME: &str = "Local\\WallFlow_TransitionRunning_v1";
const FIXED_FEATHER: f32 = 0.055;
const FIXED_INTENSITY: f32 = 1.0;
const FIXED_HOLD_MS: f32 = 420.0;
static TRANSITION_IN_PROGRESS: AtomicBool = AtomicBool::new(false);
static TRANSITION_CANCEL_GEN: AtomicU64 = AtomicU64::new(1);
static ACTIVE_EXPAND_HANDOFF: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

/// Signals any in-flight transition or 3.2 s Explorer fade-wait to abort cleanly within ~5 ms
/// so rapid wallpaper switching or `Alt+W` never stalls behind an older transition.
pub fn cancel_active_transition() -> u64 {
    TRANSITION_CANCEL_GEN.fetch_add(1, Ordering::AcqRel) + 1
}

struct WallpaperCommitJob {
    raw_path: PathBuf,
    single_bounds: Option<RECT>,
    done: Arc<AtomicBool>,
}

struct WallpaperCommitSlot {
    pending: Mutex<Option<WallpaperCommitJob>>,
    cv: Condvar,
}

static WALLPAPER_COMMIT_WORKER: OnceLock<Arc<WallpaperCommitSlot>> = OnceLock::new();

/// Routes all `IDesktopWallpaper::SetWallpaper` commits through ONE coalescing background worker.
/// Rapid wallpaper switches overwrite any queued older wallpaper instead of flooding Explorer
/// with concurrent overlapping COM calls (which causes multi-second Explorer/DWM freezes).
fn queue_windows_wallpaper_commit(
    raw_path: PathBuf,
    single_bounds: Option<RECT>,
) -> Arc<AtomicBool> {
    let slot = WALLPAPER_COMMIT_WORKER.get_or_init(|| {
        let s = Arc::new(WallpaperCommitSlot {
            pending: Mutex::new(None),
            cv: Condvar::new(),
        });
        let s_bg = s.clone();
        std::thread::spawn(move || {
            let _com = crate::win_util::ComGuard::new();
            loop {
                let job = {
                    let mut guard = s_bg.pending.lock().unwrap_or_else(|e| e.into_inner());
                    while guard.is_none() {
                        guard = s_bg.cv.wait(guard).unwrap_or_else(|e| e.into_inner());
                    }
                    guard.take().unwrap()
                };
                let ready = prepare_wallpaper_for_windows(&job.raw_path);
                set_windows_wallpaper(&ready, job.single_bounds);
                // If Wallpaper Engine was running, close & exit it cleanly while the GPU overlay
                // still covers the desktop so switching back to a static image leaves 0 MB / 0% WE overhead!
                if crate::wallpaper_engine::is_wallpaper_engine_running() {
                    let mon_idx = job.single_bounds.and_then(|sb| {
                        enum_monitors()
                            .iter()
                            .position(|m| m.bounds.left == sb.left && m.bounds.top == sb.top)
                            .map(|i| i as i32)
                    });
                    let cfg_snap = AppConfig::load();
                    crate::wallpaper_engine::stop_or_quit_wallpaper_engine_if_running(
                        &cfg_snap.we_exe_path,
                        mon_idx,
                        cfg_snap.we_quit_on_static,
                    );
                }
                job.done.store(true, Ordering::Release);
            }
        });
        s
    });

    let done = Arc::new(AtomicBool::new(false));
    let mut guard = slot.pending.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(superseded) = guard.replace(WallpaperCommitJob {
        raw_path,
        single_bounds,
        done: done.clone(),
    }) {
        superseded.done.store(true, Ordering::Release);
    }
    slot.cv.notify_one();
    done
}

/// Keep the D3D11 device warm for 5 minutes after the picker / transition finishes, then release it.
pub const WARM_D3D_TTL: Duration = Duration::from_secs(300);

pub type D3D11Bundle = (ID3D11Device, ID3D11DeviceContext, IDXGIFactory2);

struct WarmD3DEntry {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    factory: IDXGIFactory2,
    last_used: Instant,
}

// SAFETY: Ownership is moved exclusively in/out under WARM_D3D mutex (never accessed concurrently),
// and the D3D11 device is created thread-safe (without SINGLETHREADED flag).
unsafe impl Send for WarmD3DEntry {}

static WARM_D3D: Mutex<Option<WarmD3DEntry>> = Mutex::new(None);

/// Returns `(d3d_bundle, was_warm)`. Reuses a warm D3D11 device if one was used within the last
/// 5 minutes and is still healthy; otherwise creates a fresh hardware device.
pub fn take_or_create_d3d11() -> Option<(D3D11Bundle, bool)> {
    let cached = WARM_D3D
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    if let Some(entry) = cached {
        let healthy = unsafe { entry.dev.GetDeviceRemovedReason().is_ok() };
        if healthy && entry.last_used.elapsed() < WARM_D3D_TTL {
            return Some(((entry.dev, entry.ctx, entry.factory), true));
        }
        drop(entry);
    }
    create_d3d11_device().map(|d| (d, false))
}

/// Parks a clean D3D11 device (with all swapchains/textures already dropped) for up to 5 minutes.
/// Calls `ClearState` + `Flush` + `IDXGIDevice3::Trim` (no WorkingSet trimming tricks).
pub fn park_warm_d3d11(dev: ID3D11Device, ctx: ID3D11DeviceContext, factory: IDXGIFactory2) {
    unsafe {
        if dev.GetDeviceRemovedReason().is_err() {
            drop(ctx);
            drop(factory);
            drop(dev);
            return;
        }
        ctx.ClearState();
        ctx.Flush();
        if let Ok(dxgi3) = dev.cast::<IDXGIDevice3>() {
            dxgi3.Trim();
        }
    }
    let old = {
        let mut guard = WARM_D3D.lock().unwrap_or_else(|e| e.into_inner());
        guard.replace(WarmD3DEntry {
            dev,
            ctx,
            factory,
            last_used: Instant::now(),
        })
    };
    drop(old);
}

/// Releases the parked D3D11 device if it has been idle for at least `ttl`. Returns true if released.
pub fn release_warm_d3d11_if_expired(ttl: Duration) -> bool {
    let to_drop = {
        let mut guard = WARM_D3D.lock().unwrap_or_else(|e| e.into_inner());
        if guard.as_ref().is_some_and(|e| e.last_used.elapsed() >= ttl) {
            guard.take()
        } else {
            None
        }
    };
    if let Some(entry) = to_drop {
        drop(entry);
        true
    } else {
        false
    }
}

/// Unconditionally drops any parked warm D3D11 device.
pub fn release_warm_d3d11_now() -> bool {
    let to_drop = WARM_D3D
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    if let Some(entry) = to_drop {
        drop(entry);
        true
    } else {
        false
    }
}

pub fn is_warm_d3d11_cached() -> bool {
    WARM_D3D
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_some()
}

/// Verifies cold creation -> warm park -> warm reuse -> expiry hold -> expiry release.
pub fn self_test_warm_d3d_cache() -> Result<(), String> {
    release_warm_d3d11_now();
    if is_warm_d3d11_cached() {
        return Err("Cache was not empty after release_warm_d3d11_now".into());
    }
    let ((dev, ctx, fac), was_warm_1) =
        take_or_create_d3d11().ok_or("Cold take_or_create_d3d11 failed")?;
    if was_warm_1 {
        return Err("First acquisition should be cold (was_warm=false)".into());
    }
    park_warm_d3d11(dev, ctx, fac);
    if !is_warm_d3d11_cached() {
        return Err("Device was not parked in warm cache".into());
    }
    let ((dev2, ctx2, fac2), was_warm_2) =
        take_or_create_d3d11().ok_or("Warm take_or_create_d3d11 failed")?;
    if !was_warm_2 {
        return Err("Second acquisition should reuse warm D3D11 device".into());
    }
    park_warm_d3d11(dev2, ctx2, fac2);

    // Must NOT release before TTL (5 min)
    if release_warm_d3d11_if_expired(WARM_D3D_TTL) {
        return Err("Warm device released prematurely before 5-minute TTL".into());
    }
    std::thread::sleep(Duration::from_millis(25));
    // Must release once elapsed >= TTL
    if !release_warm_d3d11_if_expired(Duration::from_millis(15)) {
        return Err("Warm device did not release after TTL elapsed".into());
    }
    if is_warm_d3d11_cached() {
        return Err("Warm device still present after expiry release".into());
    }
    Ok(())
}

/// Cross-process + cross-thread non-blocking lock. If a transition is already running,
/// `try_acquire()` returns `None` immediately so the new request is ignored.
pub struct TransitionGuard {
    handle: Option<HANDLE>,
}

impl TransitionGuard {
    pub fn try_acquire() -> Option<Self> {
        if TRANSITION_IN_PROGRESS.swap(true, Ordering::AcqRel) {
            return None;
        }
        let name = to_wide_null(TRANSITION_MUTEX_NAME);
        unsafe {
            match CreateMutexW(None, false, PCWSTR(name.as_ptr())) {
                Ok(h) => {
                    let wait = WaitForSingleObject(h, 0);
                    if wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED {
                        Some(Self { handle: Some(h) })
                    } else {
                        let _ = CloseHandle(h);
                        TRANSITION_IN_PROGRESS.store(false, Ordering::Release);
                        None
                    }
                }
                Err(_) => Some(Self { handle: None }),
            }
        }
    }

    /// Cancels any older in-flight transition / Explorer-fade wait and waits cleanly (up to 1200 ms)
    /// for it to drop its overlay. If an even newer generation supersedes `my_gen` while waiting,
    /// returns `None` immediately in <= 1 ms so stale rapid-switch threads never pile up!
    pub fn acquire_preempting_for_gen(my_gen: u64) -> Option<Self> {
        let deadline = Instant::now() + Duration::from_millis(1200);
        loop {
            if TRANSITION_CANCEL_GEN.load(Ordering::Acquire) != my_gen {
                return None;
            }
            if let Some(g) = Self::try_acquire() {
                if TRANSITION_CANCEL_GEN.load(Ordering::Acquire) != my_gen {
                    drop(g);
                    return None;
                }
                return Some(g);
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

impl Drop for TransitionGuard {
    fn drop(&mut self) {
        if let Some(h) = self.handle.take() {
            unsafe {
                let _ = ReleaseMutex(h);
                let _ = CloseHandle(h);
            }
        }
        TRANSITION_IN_PROGRESS.store(false, Ordering::Release);
    }
}

pub fn self_test_transition_lock() -> Result<(), String> {
    let g1 = TransitionGuard::try_acquire()
        .ok_or("First transition lock acquisition unexpectedly failed")?;
    if TransitionGuard::try_acquire().is_some() {
        return Err("Second concurrent transition lock should have been ignored".into());
    }
    drop(g1);
    let _g2 = TransitionGuard::try_acquire()
        .ok_or("Transition lock could not be re-acquired after drop")?;
    Ok(())
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct TransitionCB {
    pub progress: f32,
    pub mode: f32,
    pub aspect: f32,
    pub feather: f32,

    pub origin: [f32; 2],
    pub old_uv_scale: [f32; 2],

    pub new_uv_scale: [f32; 2],
    pub intensity: f32,
    pub has_card: f32,

    pub card_center_uv: [f32; 2],
    pub card_half_uv: [f32; 2],

    pub card_skew_x: f32,
    pub card_rot_rad: f32,
    pub card_rad_uv: f32,
    pub alpha_mask_only: f32,

    pub sub_rect_origin_uv: [f32; 2],
    pub sub_rect_size_uv: [f32; 2],
}

impl TransitionCB {
    pub fn fullscreen_cutout(
        progress: f32,
        mode: f32,
        aspect: f32,
        origin: [f32; 2],
        old_uv_scale: [f32; 2],
    ) -> Self {
        Self {
            progress,
            mode,
            aspect,
            feather: FIXED_FEATHER,
            origin,
            old_uv_scale,
            new_uv_scale: [1.0, 1.0],
            intensity: FIXED_INTENSITY,
            has_card: 0.0,
            card_center_uv: [0.5, 0.5],
            card_half_uv: [0.5, 0.5],
            card_skew_x: 0.0,
            card_rot_rad: 0.0,
            card_rad_uv: 0.0,
            alpha_mask_only: 2.0, // True Live Reveal Cutout: cuts `oldTex` to transparent (alpha 1 -> 0)
            sub_rect_origin_uv: [0.0, 0.0],
            sub_rect_size_uv: [1.0, 1.0],
        }
    }

    pub fn fullscreen(
        progress: f32,
        mode: f32,
        aspect: f32,
        origin: [f32; 2],
        old_uv_scale: [f32; 2],
        new_uv_scale: [f32; 2],
    ) -> Self {
        Self {
            progress,
            mode,
            aspect,
            feather: FIXED_FEATHER,
            origin,
            old_uv_scale,
            new_uv_scale,
            intensity: FIXED_INTENSITY,
            has_card: 0.0,
            card_center_uv: [0.5, 0.5],
            card_half_uv: [0.15, 0.25],
            card_skew_x: 0.0,
            card_rot_rad: 0.0,
            card_rad_uv: 0.0,
            alpha_mask_only: 0.0,
            sub_rect_origin_uv: [0.0, 0.0],
            sub_rect_size_uv: [1.0, 1.0],
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn from_card(
        progress: f32,
        mode: f32,
        aspect: f32,
        old_uv_scale: [f32; 2],
        new_uv_scale: [f32; 2],
        card: CardOriginSpec,
        alpha_mask_only: bool,
        overlay_opacity: f32,
        sub_rect_origin_uv: [f32; 2],
        sub_rect_size_uv: [f32; 2],
    ) -> Self {
        Self {
            progress,
            mode,
            aspect,
            feather: FIXED_FEATHER,
            origin: card.center_uv,
            old_uv_scale,
            new_uv_scale,
            intensity: if alpha_mask_only { overlay_opacity } else { FIXED_INTENSITY },
            has_card: 1.0,
            card_center_uv: card.center_uv,
            card_half_uv: card.half_uv,
            card_skew_x: card.skew_x,
            card_rot_rad: card.rot_rad,
            card_rad_uv: card.rad_uv,
            alpha_mask_only: if alpha_mask_only { 1.0 } else { 0.0 },
            sub_rect_origin_uv,
            sub_rect_size_uv,
        }
    }
}

/// Exact monitor-UV geometry of the selected Picker card at `t = 0` so EVERY transition
/// (Expand, Ripple, Circle, Wave, Diagonal, Zoom, Burn) launches seamlessly from that card.
#[derive(Clone, Copy)]
pub struct CardOriginSpec {
    pub center_uv: [f32; 2],
    pub half_uv: [f32; 2],
    pub skew_x: f32,
    pub rot_rad: f32,
    pub rad_uv: f32,
}

// Compile-time verification that Rust TransitionCB matches HLSL cbuffer TransitionCB byte-for-byte.
const _: () = {
    assert!(std::mem::size_of::<TransitionCB>() == 96);
    assert!(std::mem::offset_of!(TransitionCB, progress) == 0);
    assert!(std::mem::offset_of!(TransitionCB, mode) == 4);
    assert!(std::mem::offset_of!(TransitionCB, aspect) == 8);
    assert!(std::mem::offset_of!(TransitionCB, feather) == 12);
    assert!(std::mem::offset_of!(TransitionCB, origin) == 16);
    assert!(std::mem::offset_of!(TransitionCB, old_uv_scale) == 24);
    assert!(std::mem::offset_of!(TransitionCB, new_uv_scale) == 32);
    assert!(std::mem::offset_of!(TransitionCB, intensity) == 40);
    assert!(std::mem::offset_of!(TransitionCB, has_card) == 44);
    assert!(std::mem::offset_of!(TransitionCB, card_center_uv) == 48);
    assert!(std::mem::offset_of!(TransitionCB, card_half_uv) == 56);
    assert!(std::mem::offset_of!(TransitionCB, card_skew_x) == 64);
    assert!(std::mem::offset_of!(TransitionCB, card_rot_rad) == 68);
    assert!(std::mem::offset_of!(TransitionCB, card_rad_uv) == 72);
    assert!(std::mem::offset_of!(TransitionCB, alpha_mask_only) == 76);
    assert!(std::mem::offset_of!(TransitionCB, sub_rect_origin_uv) == 80);
    assert!(std::mem::offset_of!(TransitionCB, sub_rect_size_uv) == 88);
};

/// Drop guard: publishes live Theme IPC, saves `last_wallpaper` asynchronously, and syncs Windows
/// accent (only if opted in) when the WINNING (non-canceled) transition completes — never stalling
/// Frame 0 on disk `fsync` and never running for aborted intermediate rapid switches!
struct AccentSyncOnExit {
    accent: [f32; 4],
    path: PathBuf,
    my_gen: u64,
    persist_last_wallpaper: bool,
    target_monitor_keys: Vec<String>,
}

impl Drop for AccentSyncOnExit {
    fn drop(&mut self) {
        if TRANSITION_CANCEL_GEN.load(Ordering::Acquire) != self.my_gen {
            return;
        }
        let accent = self.accent;
        let path = self.path.clone();
        let persist = self.persist_last_wallpaper;
        let mon_keys = std::mem::take(&mut self.target_monitor_keys);
        let my_gen = self.my_gen;
        std::thread::spawn(move || {
            if TRANSITION_CANCEL_GEN.load(Ordering::Acquire) != my_gen {
                return;
            }
            if persist {
                let new_path_str = path.to_string_lossy().into_owned();
                AppConfig::update_on_disk(|disk| {
                    if !disk.last_wallpaper.is_empty()
                        && !disk.last_wallpaper.eq_ignore_ascii_case(&new_path_str)
                    {
                        disk.previous_wallpaper = disk.last_wallpaper.clone();
                    }
                    disk.last_wallpaper = new_path_str.clone();
                    for k in &mon_keys {
                        disk.last_wallpapers_by_monitor
                            .insert(k.clone(), new_path_str.clone());
                    }
                });
            }
            crate::win_util::emit_live_theme_ipc(&path, accent);
            crate::win_util::sync_windows_accent_if_enabled(accent);
        });
    }
}

struct MonitorOverlay {
    width: u32,
    height: u32,
    hwnd: HWND,
    is_workerw_child: bool,
    swap: IDXGISwapChain1,
    rtv: ID3D11RenderTargetView,
    old_srv: ID3D11ShaderResourceView,
    old_uv_scale: [f32; 2],
    new_uv_scale: [f32; 2],
    origin: [f32; 2],
}

pub struct PredecodedTransition {
    pub new_path: PathBuf,
    pub new_img: Arc<RgbaImage>,
}

pub struct ExpandHandoffRequest {
    pub active_monitor: MonitorRect,
    pub all_monitors: Vec<MonitorRect>,
    pub target_monitor: i32,
    pub new_path: PathBuf,
    pub new_img: Option<Arc<RgbaImage>>,
    pub predecoded_old: Option<Vec<(RECT, Arc<RgbaImage>)>>,
    pub reduce_motion: bool,
    pub transition: TransitionKind,
    pub duration_secs: f32,
    pub started_at: Instant,
    pub card_origin: Option<CardOriginSpec>,
    pub reveal_new: Arc<AtomicBool>,
    /// When `Some(delay_ms)`, reveals a live Wallpaper Engine wallpaper underneath instead of
    /// committing a static Windows wallpaper.
    pub we_live_reveal_ms: Option<u32>,
}

fn store_active_transition_handle(handle: JoinHandle<()>) {
    let prev = ACTIVE_EXPAND_HANDOFF
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .replace(handle);
    if let Some(h) = prev {
        if h.is_finished() {
            let _ = h.join();
        }
    }
}

/// Joins any active background transition/handoff (called before helper process exit
/// so Explorer's WorkerW fade wait is never aborted prematurely).
pub fn wait_pending_expand_handoff() {
    let handle = ACTIVE_EXPAND_HANDOFF
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    if let Some(h) = handle {
        let _ = h.join();
    }
}

/// Spawns the zero-flash desktop-layer handoff for the Picker's transition.
/// Preempts any older lingering Explorer fade-wait IMMEDIATELY on the caller thread so rapid
/// switching cancels stale jobs before they even decode or allocate D3D11!
pub fn spawn_expand_desktop_handoff(req: ExpandHandoffRequest) -> Option<Arc<AtomicBool>> {
    let my_gen = cancel_active_transition();
    let desktop_ready = Arc::new(AtomicBool::new(false));
    let desktop_ready_bg = desktop_ready.clone();

    let handle = std::thread::spawn(move || {
        let Some(_guard) = TransitionGuard::acquire_preempting_for_gen(my_gen) else {
            desktop_ready_bg.store(true, Ordering::Release);
            return;
        };
        let _com = crate::win_util::ComGuard::new();
        run_expand_desktop_handoff_inner(req, &desktop_ready_bg, my_gen);
        desktop_ready_bg.store(true, Ordering::Release);
    });

    store_active_transition_handle(handle);
    Some(desktop_ready)
}

/// Runs `run_transition_fast` asynchronously off the `--gpu-helper` event loop so `Alt+W` and
/// rapid switches never block behind a 1–3.2 s animation or Explorer fade-wait.
pub fn spawn_transition_fast_async(
    mut cfg: AppConfig,
    new_path: PathBuf,
    predecoded_new: Option<PredecodedTransition>,
    predecoded_old: Option<Vec<(RECT, Arc<RgbaImage>)>>,
) {
    let my_gen = cancel_active_transition();
    let handle = std::thread::spawn(move || {
        if TRANSITION_CANCEL_GEN.load(Ordering::Acquire) != my_gen {
            return;
        }
        let _com = crate::win_util::ComGuard::new();
        run_transition_fast_for_gen(&mut cfg, &new_path, None, predecoded_new, predecoded_old, my_gen);
    });
    store_active_transition_handle(handle);
}

/// Picks a random local wallpaper (using the warm directory cache) and runs the transition
/// asynchronously, preempting any lingering older transition cleanly.
pub fn spawn_random_transition_async(mut cfg: AppConfig) {
    let my_gen = cancel_active_transition();
    let handle = std::thread::spawn(move || {
        if TRANSITION_CANCEL_GEN.load(Ordering::Acquire) != my_gen {
            return;
        }
        let _com = crate::win_util::ComGuard::new();
        let folder = resolve_auto_folder(&cfg);
        let files = crate::picker::list_local_wallpapers_cached(&folder);
        if files.is_empty() || TRANSITION_CANCEL_GEN.load(Ordering::Acquire) != my_gen {
            return;
        }
        let candidates: Vec<&PathBuf> = if files.len() > 1 {
            files
                .iter()
                .filter(|f| !f.to_string_lossy().eq_ignore_ascii_case(&cfg.last_wallpaper))
                .collect()
        } else {
            files.iter().collect()
        };
        let mut rng = rand::thread_rng();
        let pick = candidates[rng.gen_range(0..candidates.len())].clone();
        run_transition_fast_for_gen(&mut cfg, &pick, None, None, None, my_gen);
    });
    store_active_transition_handle(handle);
}

fn run_expand_desktop_handoff_inner(
    req: ExpandHandoffRequest,
    desktop_ready: &Arc<AtomicBool>,
    my_gen: u64,
) {
    let is_canceled = || TRANSITION_CANCEL_GEN.load(Ordering::Acquire) != my_gen;
    let all_monitors = if req.all_monitors.is_empty() {
        enum_monitors()
    } else {
        req.all_monitors.clone()
    };
    if all_monitors.is_empty() {
        return;
    }

    let targets: Vec<MonitorRect> =
        if req.target_monitor >= 0 && (req.target_monitor as usize) < all_monitors.len() {
            vec![all_monitors[req.target_monitor as usize]]
        } else {
            all_monitors.clone()
        };

    let single_bounds = if targets.len() == 1 && all_monitors.len() > 1 {
        Some(targets[0].bounds)
    } else {
        None
    };

    let max_w = targets
        .iter()
        .map(|m| m.width() as u32)
        .max()
        .unwrap_or(1920)
        .clamp(1280, 3840);

    let is_we_live_reveal = req.we_live_reveal_ms.is_some();
    let we_live_reveal_ms = req.we_live_reveal_ms;
    if is_canceled() {
        return;
    }

    let new_img = match req.new_img {
        Some(img) => img,
        None => match decode_image_file_wic(&req.new_path, max_w) {
            Some(img) => Arc::new(img),
            None => {
                if !is_we_live_reveal && !is_canceled() {
                    let _ = queue_windows_wallpaper_commit(req.new_path, single_bounds);
                }
                desktop_ready.store(true, Ordering::Release);
                return;
            }
        },
    };
    if is_canceled() {
        return;
    }

    // Theme IPC, `last_wallpaper` save, and opt-in Accent sync run asynchronously on exit (0ms Frame 0 cost).
    let target_monitor_keys: Vec<String> = targets
        .iter()
        .map(|m| format!("{},{}", m.bounds.left, m.bounds.top))
        .collect();
    let _accent_sync = AccentSyncOnExit {
        accent: crate::win_util::extract_vibrant_accent(&new_img),
        path: req.new_path.clone(),
        my_gen,
        persist_last_wallpaper: !is_we_live_reveal,
        target_monitor_keys,
    };

    let Some((dev, ctx, factory)) = create_d3d11_device() else {
        if !is_we_live_reveal {
            let _ = queue_windows_wallpaper_commit(req.new_path, single_bounds);
        }
        desktop_ready.store(true, Ordering::Release);
        return;
    };
    let Ok(shaders) = get_shader_bytecodes() else {
        if !is_we_live_reveal {
            let _ = queue_windows_wallpaper_commit(req.new_path, single_bounds);
        }
        desktop_ready.store(true, Ordering::Release);
        return;
    };

    unsafe {
        let mut vs: Option<ID3D11VertexShader> = None;
        let mut ps: Option<ID3D11PixelShader> = None;
        if dev.CreateVertexShader(&shaders.trans_vs, None, Some(&mut vs)).is_err()
            || dev.CreatePixelShader(&shaders.trans_ps, None, Some(&mut ps)).is_err()
        {
            if !is_we_live_reveal {
                let _ = queue_windows_wallpaper_commit(req.new_path, single_bounds);
            }
            desktop_ready.store(true, Ordering::Release);
            return;
        }
        let (vs, ps) = (vs.unwrap(), ps.unwrap());

        let samp_desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            ..Default::default()
        };
        let mut sampler: Option<ID3D11SamplerState> = None;
        if dev.CreateSamplerState(&samp_desc, Some(&mut sampler)).is_err() {
            let _ = queue_windows_wallpaper_commit(req.new_path, single_bounds);
            desktop_ready.store(true, Ordering::Release);
            return;
        }
        let sampler = sampler.unwrap();

        let cb_desc = D3D11_BUFFER_DESC {
            ByteWidth: std::mem::size_of::<TransitionCB>() as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let mut cb: Option<ID3D11Buffer> = None;
        if dev.CreateBuffer(&cb_desc, None, Some(&mut cb)).is_err() {
            let _ = queue_windows_wallpaper_commit(req.new_path, single_bounds);
            desktop_ready.store(true, Ordering::Release);
            return;
        }
        let cb = cb.unwrap();

        let Some(new_srv) = create_texture_srv(&dev, &new_img) else {
            let _ = queue_windows_wallpaper_commit(req.new_path, single_bounds);
            desktop_ready.store(true, Ordering::Release);
            return;
        };

        let cls_name = to_wide_null("WallFlowRustTransitionOverlay");
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(overlay_wndproc),
            hInstance: hinst.into(),
            hCursor: arrow,
            lpszClassName: PCWSTR(cls_name.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let desktop_host = find_desktop_host();
        let host_parent = desktop_host.map(|h| match h {
            DesktopHost::ProgmanRaised { progman, .. } => progman,
            DesktopHost::ClassicWorkerW { workerw } => workerw,
        });
        let initial_workerws = match desktop_host {
            Some(DesktopHost::ProgmanRaised { progman, .. }) => progman_workerw_children(progman),
            _ => Vec::new(),
        };

        let mut overlays: Vec<(MonitorOverlay, bool)> = Vec::with_capacity(targets.len());
        for mon in &targets {
            let is_active = mon.bounds.left == req.active_monitor.bounds.left
                && mon.bounds.top == req.active_monitor.bounds.top;
            let pre_old_ref = req.predecoded_old.as_ref().and_then(|list| {
                list.iter()
                    .find(|(r, _)| r.left == mon.bounds.left && r.top == mon.bounds.top)
                    .map(|(_, img)| img.as_ref())
            });
            let fallback_old = if pre_old_ref.is_none() {
                get_wallpaper_for_monitor(mon.bounds)
                    .and_then(|p| decode_image_file_wic(&p, max_w))
            } else {
                None
            };
            let old_img_ref = pre_old_ref.or(fallback_old.as_ref());

            let (hwnd, ow, oh, is_child) = if let Some(host) = host_parent {
                let host_dpi = GetWindowDpiAwarenessContext(host);
                let prev_dpi = if !host_dpi.0.is_null() {
                    Some(SetThreadDpiAwarenessContext(host_dpi))
                } else {
                    None
                };
                let mut pt = POINT { x: mon.bounds.left, y: mon.bounds.top };
                let _ = ScreenToClient(host, &mut pt);
                let mw = mon.width() as u32;
                let mh = mon.height() as u32;
                let created = CreateWindowExW(
                    WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                    PCWSTR(cls_name.as_ptr()),
                    PCWSTR::null(),
                    WS_CHILD | WS_CLIPSIBLINGS | WS_DISABLED,
                    pt.x,
                    pt.y,
                    mw as i32,
                    mh as i32,
                    host,
                    None,
                    hinst,
                    None,
                );
                if let Some(pd) = prev_dpi {
                    let _ = SetThreadDpiAwarenessContext(pd);
                }
                if let Ok(h) = created {
                    (h, mw, mh, true)
                } else {
                    let safe = mon.safe_overlay_bounds();
                    let sw = (safe.right - safe.left).max(1) as u32;
                    let sh = (safe.bottom - safe.top).max(1) as u32;
                    let Ok(h) = CreateWindowExW(
                        WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                        PCWSTR(cls_name.as_ptr()),
                        PCWSTR::null(),
                        WS_POPUP,
                        safe.left,
                        safe.top,
                        sw as i32,
                        sh as i32,
                        None,
                        None,
                        hinst,
                        None,
                    ) else {
                        continue;
                    };
                    (h, sw, sh, false)
                }
            } else {
                let safe = mon.safe_overlay_bounds();
                let sw = (safe.right - safe.left).max(1) as u32;
                let sh = (safe.bottom - safe.top).max(1) as u32;
                let Ok(h) = CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                    PCWSTR(cls_name.as_ptr()),
                    PCWSTR::null(),
                    WS_POPUP,
                    safe.left,
                    safe.top,
                    sw as i32,
                    sh as i32,
                    None,
                    None,
                    hinst,
                    None,
                ) else {
                    continue;
                };
                (h, sw, sh, false)
            };

            let new_uv = uv_scale_uniform_to_fill(ow, oh, new_img.width, new_img.height);
            let (old_srv, old_uv) = if let Some(oi) = old_img_ref {
                if let Some(srv) = create_texture_srv(&dev, oi) {
                    (srv, uv_scale_uniform_to_fill(ow, oh, oi.width, oi.height))
                } else {
                    (new_srv.clone(), new_uv)
                }
            } else {
                (new_srv.clone(), new_uv)
            };

            let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: ow,
                Height: oh,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                ..Default::default()
            };
            let Ok(swap) = factory.CreateSwapChainForHwnd(&dev, hwnd, &sc_desc, None, None) else {
                let _ = DestroyWindow(hwnd);
                continue;
            };
            let Ok(back) = swap.GetBuffer::<ID3D11Texture2D>(0) else {
                let _ = DestroyWindow(hwnd);
                continue;
            };
            let mut rtv: Option<ID3D11RenderTargetView> = None;
            if dev.CreateRenderTargetView(&back, None, Some(&mut rtv)).is_err() || rtv.is_none() {
                let _ = DestroyWindow(hwnd);
                continue;
            }

            overlays.push((
                MonitorOverlay {
                    width: ow,
                    height: oh,
                    hwnd,
                    is_workerw_child: is_child,
                    swap,
                    rtv: rtv.unwrap(),
                    old_srv,
                    old_uv_scale: old_uv,
                    new_uv_scale: new_uv,
                    origin: [0.5, 0.5],
                },
                is_active,
            ));
        }

        if overlays.is_empty() {
            let _ = queue_windows_wallpaper_commit(req.new_path, single_bounds);
            desktop_ready.store(true, Ordering::Release);
            return;
        }

        let draw_overlay = |ov: &MonitorOverlay,
                            progress: f32,
                            mode_f: f32,
                            card_opt: Option<CardOriginSpec>,
                            vsync: bool|
         -> bool {
            ctx.OMSetBlendState(None, None, 0xFFFFFFFF);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&vs, None);
            ctx.PSSetShader(&ps, None);
            ctx.PSSetSamplers(0, Some(&[Some(sampler.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(cb.clone())]));

            let vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: ov.width as f32,
                Height: ov.height as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            ctx.RSSetViewports(Some(&[vp]));
            ctx.OMSetRenderTargets(Some(&[Some(ov.rtv.clone())]), None);

            let aspect = ov.width as f32 / ov.height.max(1) as f32;
            let data = if let Some(card) = card_opt {
                TransitionCB::from_card(
                    progress,
                    mode_f,
                    aspect,
                    ov.old_uv_scale,
                    ov.new_uv_scale,
                    card,
                    false,
                    1.0,
                    [0.0, 0.0],
                    [1.0, 1.0],
                )
            } else {
                TransitionCB::fullscreen(
                    progress,
                    mode_f,
                    aspect,
                    ov.origin,
                    ov.old_uv_scale,
                    ov.new_uv_scale,
                )
            };
            ctx.UpdateSubresource(&cb, 0, None, &data as *const _ as *const _, 0, 0);
            ctx.PSSetShaderResources(0, Some(&[Some(ov.old_srv.clone()), Some(new_srv.clone())]));
            ctx.Draw(3, 0);
            let hr = ov.swap.Present(if vsync { 1 } else { 0 }, DXGI_PRESENT(0));
            !(hr == DXGI_ERROR_DEVICE_REMOVED || hr == DXGI_ERROR_DEVICE_RESET)
        };

        let pin_behind_defview = |force: bool| {
            if let Some(DesktopHost::ProgmanRaised { defview, .. }) = desktop_host {
                let first_after = GetWindow(defview, GW_HWNDNEXT).unwrap_or_default();
                let already_front = overlays.iter().any(|(ov, _)| ov.hwnd == first_after);
                if force || !already_front {
                    let mut after = defview;
                    for (ov, _) in &overlays {
                        if ov.is_workerw_child {
                            let _ = SetWindowPos(
                                ov.hwnd,
                                after,
                                0,
                                0,
                                0,
                                0,
                                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                            );
                            after = ov.hwnd;
                        }
                    }
                }
            }
        };

        // Free CPU pixel buffers immediately now that all textures are uploaded to VRAM.
        let reduce_motion = req.reduce_motion;
        let new_path_owned = req.new_path;
        let reveal_new = req.reveal_new;
        let trans_kind = req.transition;
        let trans_dur = if reduce_motion {
            REDUCE_MOTION_DURATION_SECS
        } else {
            req.duration_secs.clamp(0.20, 2.50)
        };
        let started_at = req.started_at;
        let card_origin = if reduce_motion { None } else { req.card_origin };
        let active_mode_f = if reduce_motion || card_origin.is_none() {
            7.0
        } else {
            (trans_kind as u32) as f32
        };
        drop(new_img);
        drop(req.predecoded_old);

        let eval_progress = |raw_t: f32| -> f32 {
            let t = raw_t.clamp(0.0, 1.0);
            if reduce_motion {
                ease_out_cubic(t)
            } else if trans_kind == TransitionKind::Expand {
                expand_bezier(t)
            } else {
                ease_out_cubic(t)
            }
        };

        // Present initial desktop-layer frames BEFORE showing so there is ZERO flash on frame 0!
        let init_raw = (started_at.elapsed().as_secs_f32() / trans_dur).clamp(0.0, 1.0);
        let init_p = eval_progress(init_raw);
        for (ov, is_active) in &overlays {
            if *is_active && card_origin.is_some() {
                let _ = draw_overlay(ov, init_p, active_mode_f, card_origin, false);
            } else {
                let _ = draw_overlay(ov, 0.0, 7.0, None, false);
            }
        }
        for (ov, _) in &overlays {
            let _ = ShowWindow(ov.hwnd, SW_SHOWNOACTIVATE);
            if !ov.is_workerw_child {
                let _ = SetWindowPos(
                    ov.hwnd,
                    HWND_BOTTOM,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
        pin_behind_defview(true);
        let _ = DwmFlush();
        // Desktop-layer swapchain is now visibly running in lockstep behind icons & taskbar:
        // signal `desktop_ready` IMMEDIATELY so Picker's WaitDesktop has 0 ms stall!
        desktop_ready.store(true, Ordering::Release);

        // Commit real Windows wallpaper IN PARALLEL via our coalescing worker behind the overlay
        // (skipped in Wallpaper Engine live-reveal mode so WE renders uninterrupted underneath).
        let trans_path = transcoded_wallpaper_path();
        let before_mod = fs::metadata(&trans_path).and_then(|m| m.modified()).ok();
        let all_are_desktop_children = overlays.iter().all(|(o, _)| o.is_workerw_child);
        let set_done = if is_we_live_reveal {
            Arc::new(AtomicBool::new(true))
        } else if all_are_desktop_children {
            queue_windows_wallpaper_commit(new_path_owned.clone(), single_bounds)
        } else {
            Arc::new(AtomicBool::new(false))
        };

        let mut saw_explorer_fade = false;
        let check_fade_activity = |saw: &mut bool| {
            if let Some(DesktopHost::ProgmanRaised { progman, .. }) = desktop_host {
                let cur = progman_workerw_children(progman);
                if cur.len() >= 2 || (cur.len() == 1 && !initial_workerws.contains(&cur[0])) {
                    *saw = true;
                }
            }
        };

        let mut msg = MSG::default();
        // Synchronized real-time lockstep loop on Progman desktop layer (covers full monitor bounds
        // INCLUDING behind the transparent taskbar, plus smooth crossfade on secondary monitors!).
        if !is_canceled() {
            loop {
                if is_canceled() {
                    break;
                }
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                pin_behind_defview(false);
                check_fade_activity(&mut saw_explorer_fade);
                let raw_t = (started_at.elapsed().as_secs_f32() / trans_dur).clamp(0.0, 1.0);
                let eased = eval_progress(raw_t);
                let sec_eased = ease_out_cubic(raw_t);
                let mut vsync_used = false;
                let mut ok = true;
                for (ov, is_active) in &overlays {
                    let drawn = if *is_active && card_origin.is_some() {
                        draw_overlay(ov, eased, active_mode_f, card_origin, !vsync_used)
                    } else {
                        draw_overlay(ov, sec_eased, 7.0, None, !vsync_used)
                    };
                    if !drawn {
                        ok = false;
                        break;
                    }
                    vsync_used = true;
                }
                if !ok || raw_t >= 1.0 {
                    break;
                }
            }
            if !is_canceled() {
                for (ov, _) in &overlays {
                    let _ = draw_overlay(ov, 1.0, 7.0, None, false);
                }
                pin_behind_defview(false);
                let _ = DwmFlush();
            }
        }
        let _ = reveal_new.load(Ordering::Acquire);
        desktop_ready.store(true, Ordering::Release);

        let set_done = if is_we_live_reveal {
            set_done
        } else if !all_are_desktop_children {
            queue_windows_wallpaper_commit(new_path_owned, single_bounds)
        } else {
            set_done
        };

        // Wallpaper Engine live-reveal hold: keep the smoothly morphed preview on the desktop layer
        // just long enough for Wallpaper Engine to render its live scene behind icons, then drop cleanly.
        if let Some(delay_ms) = we_live_reveal_ms {
            let hold = Duration::from_millis(delay_ms.clamp(100, 1500) as u64);
            let wait_start = Instant::now();
            while !is_canceled() && wait_start.elapsed() < hold {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                pin_behind_defview(false);
                let _ = DwmFlush();
            }
        } else if let Some(DesktopHost::ProgmanRaised { progman, .. }) = desktop_host {
            let anim_on = client_area_animations_enabled();
            let wait_start = Instant::now();
            let mut set_done_at: Option<Instant> = None;
            let mut single_new_since: Option<Instant> = None;

            while !is_canceled() && wait_start.elapsed() < Duration::from_millis(3200) {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                pin_behind_defview(false);
                if set_done_at.is_none() && set_done.load(Ordering::Acquire) {
                    set_done_at = Some(Instant::now());
                }
                let cur_wws = progman_workerw_children(progman);
                let is_multi = cur_wws.len() >= 2;
                let is_single_new =
                    cur_wws.len() == 1 && !initial_workerws.contains(&cur_wws[0]);
                if is_multi || is_single_new {
                    saw_explorer_fade = true;
                }

                if let Some(done_t) = set_done_at {
                    if saw_explorer_fade {
                        if is_single_new {
                            let since = *single_new_since.get_or_insert_with(Instant::now);
                            if since.elapsed() >= Duration::from_millis(120) {
                                break;
                            }
                        } else {
                            single_new_since = None;
                        }
                    } else if !anim_on {
                        let trans_changed = fs::metadata(&trans_path)
                            .and_then(|m| m.modified())
                            .ok()
                            .map(|mt| Some(mt) != before_mod)
                            .unwrap_or(false);
                        if (trans_changed && done_t.elapsed() >= Duration::from_millis(120))
                            || done_t.elapsed() >= Duration::from_millis(300)
                        {
                            break;
                        }
                    } else if done_t.elapsed() >= Duration::from_millis(750) {
                        break;
                    }
                }
                let _ = DwmFlush();
            }
            if !is_canceled() {
                let _ = DwmFlush();
                let _ = DwmFlush();
            }
        } else {
            let wait_start = Instant::now();
            while !is_canceled() && wait_start.elapsed() < Duration::from_millis(850) {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if set_done.load(Ordering::Acquire) {
                    let now_mod = fs::metadata(&trans_path).and_then(|m| m.modified()).ok();
                    if now_mod.is_some() && now_mod != before_mod {
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(16));
            }
            if !is_canceled() {
                std::thread::sleep(Duration::from_millis(360));
            }
        }

        for (ov, _) in overlays {
            let _ = DestroyWindow(ov.hwnd);
        }
        drop(new_srv);
        drop(cb);
        drop(sampler);
        drop(ps);
        drop(vs);
        drop(ctx);
        drop(factory);
        drop(dev);
    }
}

unsafe extern "system" fn overlay_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_WINDOWPOSCHANGING && lparam.0 != 0 {
        let wp = &mut *(lparam.0 as *mut WINDOWPOS);
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        // Only force HWND_BOTTOM for top-level fallback popups; Progman WS_CHILD overlays
        // are explicitly Z-ordered directly behind SHELLDLL_DefView (above fade WorkerW children).
        if (style & WS_CHILD.0) == 0 {
            wp.hwndInsertAfter = HWND_BOTTOM;
        }
        wp.flags |= SWP_NOACTIVATE;
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub fn uv_scale_uniform_to_fill(screen_w: u32, screen_h: u32, img_w: u32, img_h: u32) -> [f32; 2] {
    let sa = screen_w as f32 / screen_h.max(1) as f32;
    let ia = img_w as f32 / img_h.max(1) as f32;
    if ia > sa {
        [sa / ia, 1.0]
    } else {
        [1.0, ia / sa]
    }
}

pub fn create_texture_srv(
    dev: &ID3D11Device,
    img: &RgbaImage,
) -> Option<ID3D11ShaderResourceView> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: img.width,
        Height: img.height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_IMMUTABLE,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        ..Default::default()
    };
    let init = D3D11_SUBRESOURCE_DATA {
        pSysMem: img.pixels.as_ptr() as *const _,
        SysMemPitch: img.width * 4,
        SysMemSlicePitch: 0,
    };
    unsafe {
        let mut tex: Option<ID3D11Texture2D> = None;
        dev.CreateTexture2D(&desc, Some(&init), Some(&mut tex)).ok()?;
        let tex = tex?;
        let mut srv: Option<ID3D11ShaderResourceView> = None;
        dev.CreateShaderResourceView(&tex, None, Some(&mut srv)).ok()?;
        srv
    }
}

pub fn run_random_transition(cfg: &mut AppConfig) {
    let folder = resolve_auto_folder(cfg);
    let files = crate::picker::list_local_wallpapers_cached(&folder);
    if files.is_empty() {
        return;
    }
    let candidates: Vec<&PathBuf> = if files.len() > 1 {
        files
            .iter()
            .filter(|f| !f.to_string_lossy().eq_ignore_ascii_case(&cfg.last_wallpaper))
            .collect()
    } else {
        files.iter().collect()
    };
    let mut rng = rand::thread_rng();
    let pick = candidates[rng.gen_range(0..candidates.len())].clone();
    run_transition_fast(cfg, &pick, None, None, None);
}

fn resolve_auto_folder(cfg: &AppConfig) -> String {
    if cfg.use_day_night_folders {
        let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let candidate = if st.wHour >= 6 && st.wHour < 18 {
            &cfg.day_folder
        } else {
            &cfg.night_folder
        };
        if !candidate.is_empty() && Path::new(candidate).exists() {
            return candidate.clone();
        }
    }
    cfg.wallpaper_folder.clone()
}

pub fn run_transition_for_path(cfg: &mut AppConfig, new_path: &Path) {
    run_transition_fast(cfg, new_path, None, None, None);
}

/// Zero-latency Direct3D 11 GPU Transition Engine!
/// - Reuses an already-alive D3D11 device + precompiled shader bytecodes (0ms compile!)
/// - Consumes pre-decoded new + old monitor bitmaps from Picker hover (<10ms to Frame 1!)
/// - Hosts full-monitor D3D11 swap chains INSIDE Windows 11's desktop WorkerW layer so
///   desktop icons stay crisp in front AND transparent taskbars animate in 100% real-time sync!
pub fn run_transition_fast(
    cfg: &mut AppConfig,
    new_path: &Path,
    reused_d3d: Option<(ID3D11Device, ID3D11DeviceContext, IDXGIFactory2)>,
    predecoded_new: Option<PredecodedTransition>,
    predecoded_old: Option<Vec<(RECT, Arc<RgbaImage>)>>,
) {
    let my_gen = cancel_active_transition();
    run_transition_fast_for_gen(cfg, new_path, reused_d3d, predecoded_new, predecoded_old, my_gen);
}

fn run_transition_fast_for_gen(
    cfg: &mut AppConfig,
    new_path: &Path,
    reused_d3d: Option<(ID3D11Device, ID3D11DeviceContext, IDXGIFactory2)>,
    predecoded_new: Option<PredecodedTransition>,
    predecoded_old: Option<Vec<(RECT, Arc<RgbaImage>)>>,
    my_gen: u64,
) {
    let is_canceled = || TRANSITION_CANCEL_GEN.load(Ordering::Acquire) != my_gen;
    if is_canceled() || !new_path.exists() {
        return;
    }

    let all_monitors = enum_monitors();
    if all_monitors.is_empty() {
        return;
    }

    let targets: Vec<MonitorRect> =
        if cfg.target_monitor >= 0 && (cfg.target_monitor as usize) < all_monitors.len() {
            vec![all_monitors[cfg.target_monitor as usize]]
        } else {
            all_monitors.clone()
        };

    let max_w = targets.iter().map(|m| m.width() as u32).max().unwrap_or(1920).clamp(1280, 3840);
    let cursor = cursor_pos();

    // Decode BEFORE acquiring TransitionGuard so rapid switches preempt without blocking on 4K WIC decode!
    let new_img: Arc<RgbaImage> = if let Some(pre) = predecoded_new {
        if pre.new_path.to_string_lossy().eq_ignore_ascii_case(&new_path.to_string_lossy()) {
            pre.new_img
        } else {
            let Some(img) = decode_image_file_wic(new_path, max_w) else { return; };
            Arc::new(img)
        }
    } else {
        let Some(img) = decode_image_file_wic(new_path, max_w) else { return; };
        Arc::new(img)
    };
    if is_canceled() {
        return;
    }

    // Preempt any lingering older transition / Explorer fade-wait so rapid switching never stalls.
    let Some(_transition_guard) = TransitionGuard::acquire_preempting_for_gen(my_gen) else {
        return;
    };

    let new_path_str = new_path.to_string_lossy().into_owned();
    if !cfg.last_wallpaper.is_empty() && !cfg.last_wallpaper.eq_ignore_ascii_case(&new_path_str) {
        cfg.previous_wallpaper = cfg.last_wallpaper.clone();
    }
    cfg.last_wallpaper = new_path_str;

    // Theme IPC, `last_wallpaper` save, and opt-in Accent sync run asynchronously on exit (0ms Frame 0 cost).
    let target_monitor_keys: Vec<String> = targets
        .iter()
        .map(|m| format!("{},{}", m.bounds.left, m.bounds.top))
        .collect();
    let _accent_sync = AccentSyncOnExit {
        accent: crate::win_util::extract_vibrant_accent(&new_img),
        path: new_path.to_path_buf(),
        my_gen,
        persist_last_wallpaper: true,
        target_monitor_keys,
    };

    let mut rng = rand::thread_rng();
    let resolved = if cfg.transition == TransitionKind::Random {
        TransitionKind::CONCRETE[rng.gen_range(0..TransitionKind::CONCRETE.len())]
    } else {
        cfg.transition
    };
    let rand_corner = rng.gen_range(0..4);

    let (dev, ctx, factory) = match reused_d3d.or_else(|| take_or_create_d3d11().map(|(d, _)| d)) {
        Some(v) => v,
        None => {
            let single = if targets.len() == 1 && all_monitors.len() > 1 {
                Some(targets[0].bounds)
            } else {
                None
            };
            let _ = queue_windows_wallpaper_commit(new_path.to_path_buf(), single);
            return;
        }
    };

    let Ok(shaders) = get_shader_bytecodes() else {
        return;
    };

    unsafe {
        let mut vs: Option<ID3D11VertexShader> = None;
        let mut ps: Option<ID3D11PixelShader> = None;
        if dev.CreateVertexShader(&shaders.trans_vs, None, Some(&mut vs)).is_err()
            || dev.CreatePixelShader(&shaders.trans_ps, None, Some(&mut ps)).is_err()
        {
            return;
        }
        let vs = vs.unwrap();
        let ps = ps.unwrap();

        let samp_desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            ..Default::default()
        };
        let mut sampler: Option<ID3D11SamplerState> = None;
        if dev.CreateSamplerState(&samp_desc, Some(&mut sampler)).is_err() {
            return;
        }
        let sampler = sampler.unwrap();

        let cb_desc = D3D11_BUFFER_DESC {
            ByteWidth: std::mem::size_of::<TransitionCB>() as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let mut cb: Option<ID3D11Buffer> = None;
        if dev.CreateBuffer(&cb_desc, None, Some(&mut cb)).is_err() {
            return;
        }
        let cb = cb.unwrap();

        let Some(new_srv) = create_texture_srv(&dev, &new_img) else {
            return;
        };

        let cls_name = to_wide_null("WallFlowRustTransitionOverlay");
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(overlay_wndproc),
            hInstance: hinst.into(),
            hCursor: arrow,
            lpszClassName: PCWSTR(cls_name.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        // Attach directly inside Windows 11's Progman right behind SHELLDLL_DefView (above all
        // fade WorkerW children), or inside classic WorkerW on older Windows builds.
        let desktop_host = find_desktop_host();
        let host_parent = desktop_host.map(|h| match h {
            DesktopHost::ProgmanRaised { progman, .. } => progman,
            DesktopHost::ClassicWorkerW { workerw } => workerw,
        });
        let initial_workerws = match desktop_host {
            Some(DesktopHost::ProgmanRaised { progman, .. }) => progman_workerw_children(progman),
            _ => Vec::new(),
        };

        let mut overlays = Vec::with_capacity(targets.len());
        for mon in &targets {
            let pre_old_ref = predecoded_old.as_ref().and_then(|list| {
                list.iter()
                    .find(|(r, _)| r.left == mon.bounds.left && r.top == mon.bounds.top)
                    .map(|(_, img)| img.as_ref())
            });
            let fallback_old = if pre_old_ref.is_none() {
                get_wallpaper_for_monitor(mon.bounds)
                    .and_then(|p| decode_image_file_wic(&p, max_w))
            } else {
                None
            };
            let old_img_ref = pre_old_ref.or(fallback_old.as_ref());

            let (hwnd, ow, oh, is_child, origin_bounds) =
                if let Some(host) = host_parent {
                    // Match desktop host DPI context for WS_CHILD creation!
                    let host_dpi = GetWindowDpiAwarenessContext(host);
                    let prev_dpi = if !host_dpi.0.is_null() {
                        Some(SetThreadDpiAwarenessContext(host_dpi))
                    } else {
                        None
                    };
                    let mut pt = POINT { x: mon.bounds.left, y: mon.bounds.top };
                    let _ = ScreenToClient(host, &mut pt);
                    let mw = mon.width() as u32;
                    let mh = mon.height() as u32;
                    let created = CreateWindowExW(
                        WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                        PCWSTR(cls_name.as_ptr()),
                        PCWSTR::null(),
                        WS_CHILD | WS_CLIPSIBLINGS | WS_DISABLED,
                        pt.x,
                        pt.y,
                        mw as i32,
                        mh as i32,
                        host,
                        None,
                        hinst,
                        None,
                    );
                    if let Some(pd) = prev_dpi {
                        let _ = SetThreadDpiAwarenessContext(pd);
                    }
                    if let Ok(h) = created {
                        (h, mw, mh, true, mon.bounds)
                    } else {
                        let safe = mon.safe_overlay_bounds();
                        let sw = (safe.right - safe.left).max(1) as u32;
                        let sh = (safe.bottom - safe.top).max(1) as u32;
                        let Ok(h) = CreateWindowExW(
                            WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                            PCWSTR(cls_name.as_ptr()),
                            PCWSTR::null(),
                            WS_POPUP,
                            safe.left,
                            safe.top,
                            sw as i32,
                            sh as i32,
                            None,
                            None,
                            hinst,
                            None,
                        ) else {
                            continue;
                        };
                        (h, sw, sh, false, safe)
                    }
                } else {
                    let safe = mon.safe_overlay_bounds();
                    let sw = (safe.right - safe.left).max(1) as u32;
                    let sh = (safe.bottom - safe.top).max(1) as u32;
                    let Ok(h) = CreateWindowExW(
                        WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                        PCWSTR(cls_name.as_ptr()),
                        PCWSTR::null(),
                        WS_POPUP,
                        safe.left,
                        safe.top,
                        sw as i32,
                        sh as i32,
                        None,
                        None,
                        hinst,
                        None,
                    ) else {
                        continue;
                    };
                    (h, sw, sh, false, safe)
                };

            let (old_srv, old_uv) = if let Some(oi) = old_img_ref {
                if let Some(srv) = create_texture_srv(&dev, oi) {
                    (srv, uv_scale_uniform_to_fill(ow, oh, oi.width, oi.height))
                } else {
                    (new_srv.clone(), uv_scale_uniform_to_fill(ow, oh, new_img.width, new_img.height))
                }
            } else {
                (new_srv.clone(), uv_scale_uniform_to_fill(ow, oh, new_img.width, new_img.height))
            };
            let new_uv = uv_scale_uniform_to_fill(ow, oh, new_img.width, new_img.height);

            let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: ow,
                Height: oh,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                ..Default::default()
            };
            let Ok(swap) = factory.CreateSwapChainForHwnd(&dev, hwnd, &sc_desc, None, None) else {
                let _ = DestroyWindow(hwnd);
                continue;
            };
            let Ok(back) = swap.GetBuffer::<ID3D11Texture2D>(0) else {
                let _ = DestroyWindow(hwnd);
                continue;
            };
            let mut rtv: Option<ID3D11RenderTargetView> = None;
            if dev.CreateRenderTargetView(&back, None, Some(&mut rtv)).is_err() || rtv.is_none() {
                let _ = DestroyWindow(hwnd);
                continue;
            }

            let origin = resolve_origin(cfg.origin, cursor, origin_bounds, rand_corner);
            overlays.push(MonitorOverlay {
                width: ow,
                height: oh,
                hwnd,
                is_workerw_child: is_child,
                swap,
                rtv: rtv.unwrap(),
                old_srv,
                old_uv_scale: old_uv,
                new_uv_scale: new_uv,
                origin,
            });
        }

        if overlays.is_empty() {
            return;
        }

        let draw_all = |progress: f32, vsync: bool| -> bool {
            ctx.OMSetBlendState(None, None, 0xFFFFFFFF);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&vs, None);
            ctx.PSSetShader(&ps, None);
            ctx.PSSetSamplers(0, Some(&[Some(sampler.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(cb.clone())]));

            let mut device_ok = true;
            for (i, ov) in overlays.iter().enumerate() {
                let vp = D3D11_VIEWPORT {
                    TopLeftX: 0.0,
                    TopLeftY: 0.0,
                    Width: ov.width as f32,
                    Height: ov.height as f32,
                    MinDepth: 0.0,
                    MaxDepth: 1.0,
                };
                ctx.RSSetViewports(Some(&[vp]));
                ctx.OMSetRenderTargets(Some(&[Some(ov.rtv.clone())]), None);

                let mode_val = if cfg.reduce_motion {
                    7.0
                } else {
                    (resolved as u32) as f32
                };
                let data = TransitionCB::fullscreen(
                    progress,
                    mode_val,
                    ov.width as f32 / ov.height.max(1) as f32,
                    ov.origin,
                    ov.old_uv_scale,
                    ov.new_uv_scale,
                );
                ctx.UpdateSubresource(&cb, 0, None, &data as *const _ as *const _, 0, 0);
                ctx.PSSetShaderResources(0, Some(&[Some(ov.old_srv.clone()), Some(new_srv.clone())]));
                ctx.Draw(3, 0);
                let sync_interval = if vsync && i == 0 { 1 } else { 0 };
                let hr = ov.swap.Present(sync_interval, DXGI_PRESENT(0));
                if hr == DXGI_ERROR_DEVICE_REMOVED || hr == DXGI_ERROR_DEVICE_RESET {
                    device_ok = false;
                }
            }
            device_ok
        };

        // Pin Progman child overlays immediately behind SHELLDLL_DefView so Explorer's
        // newly spawned crossfade WorkerW can NEVER jump in front of our transition!
        let pin_behind_defview = |force: bool| {
            if let Some(DesktopHost::ProgmanRaised { defview, .. }) = desktop_host {
                let first_after = GetWindow(defview, GW_HWNDNEXT).unwrap_or_default();
                let already_front = overlays.iter().any(|ov| ov.hwnd == first_after);
                if force || !already_front {
                    let mut after = defview;
                    for ov in &overlays {
                        if ov.is_workerw_child {
                            let _ = SetWindowPos(
                                ov.hwnd,
                                after,
                                0,
                                0,
                                0,
                                0,
                                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                            );
                            after = ov.hwnd;
                        }
                    }
                }
            }
        };

        if is_canceled() {
            for ov in overlays {
                let _ = DestroyWindow(ov.hwnd);
            }
            return;
        }
        // Present Frame 0 (100% old wallpaper) BEFORE showing -> zero flash!
        draw_all(0.0, false);

        for ov in &overlays {
            let _ = ShowWindow(ov.hwnd, SW_SHOWNOACTIVATE);
            if !ov.is_workerw_child {
                let _ = SetWindowPos(
                    ov.hwnd,
                    HWND_BOTTOM,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
        pin_behind_defview(true);

        // Start committing real Windows wallpaper IN PARALLEL on a worker thread right after
        // our overlay covers the desktop! Explorer's crossfade runs hidden behind our overlay.
        let single_bounds = if targets.len() == 1 && all_monitors.len() > 1 {
            Some(targets[0].bounds)
        } else {
            None
        };
        let trans_path = transcoded_wallpaper_path();
        let before_mod = fs::metadata(&trans_path).and_then(|m| m.modified()).ok();
        let all_are_desktop_children = overlays.iter().all(|o| o.is_workerw_child);
        let set_done = if all_are_desktop_children {
            queue_windows_wallpaper_commit(new_path.to_path_buf(), single_bounds)
        } else {
            Arc::new(AtomicBool::new(false))
        };

        // Track Explorer's crossfade WorkerW lifecycle even while our animation is running!
        let mut saw_explorer_fade = false;
        let check_fade_activity = |saw: &mut bool| {
            if let Some(DesktopHost::ProgmanRaised { progman, .. }) = desktop_host {
                let cur = progman_workerw_children(progman);
                if cur.len() >= 2 || (cur.len() == 1 && !initial_workerws.contains(&cur[0])) {
                    *saw = true;
                }
            }
        };

        // Native 60Hz–240Hz VSync GPU Transition Loop (preemptible on rapid switch!)
        let dur = if cfg.reduce_motion {
            REDUCE_MOTION_DURATION_SECS
        } else if resolved == TransitionKind::Expand {
            crate::motion::EXPAND_DURATION_SECS
        } else {
            cfg.duration_secs.clamp(0.20, 2.50)
        };
        let start = Instant::now();
        let mut msg = MSG::default();
        let mut device_lost = false;
        loop {
            if is_canceled() {
                break;
            }
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            pin_behind_defview(false);
            check_fade_activity(&mut saw_explorer_fade);

            let raw_t = (start.elapsed().as_secs_f32() / dur).clamp(0.0, 1.0);
            let eased = if !cfg.reduce_motion && resolved == TransitionKind::Expand {
                expand_bezier(raw_t)
            } else {
                ease_out_cubic(raw_t)
            };
            if !draw_all(eased, true) {
                device_lost = true;
                break;
            }

            if raw_t >= 1.0 {
                break;
            }
        }
        if !device_lost && !is_canceled() {
            pin_behind_defview(false);
            let _ = draw_all(1.0, true);
        }

        let set_done = if !all_are_desktop_children {
            queue_windows_wallpaper_commit(new_path.to_path_buf(), single_bounds)
        } else {
            set_done
        };

        // Event-driven handoff: hold our final 100%-new frame behind SHELLDLL_DefView until
        // Explorer finishes its crossfade WorkerW teardown (immediately preemptible on rapid switch!).
        if let Some(DesktopHost::ProgmanRaised { progman, .. }) = desktop_host {
            let anim_on = client_area_animations_enabled();
            let wait_start = Instant::now();
            let mut set_done_at: Option<Instant> = None;
            let mut single_new_since: Option<Instant> = None;

            while !is_canceled() && wait_start.elapsed() < Duration::from_millis(3200) {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                pin_behind_defview(false);

                if set_done_at.is_none() && set_done.load(Ordering::Acquire) {
                    set_done_at = Some(Instant::now());
                }

                let cur_wws = progman_workerw_children(progman);
                let is_multi = cur_wws.len() >= 2;
                let is_single_new =
                    cur_wws.len() == 1 && !initial_workerws.contains(&cur_wws[0]);
                if is_multi || is_single_new {
                    saw_explorer_fade = true;
                }

                if let Some(done_t) = set_done_at {
                    if saw_explorer_fade {
                        if is_single_new {
                            let since = *single_new_since.get_or_insert_with(Instant::now);
                            // Once Explorer has torn down all old fade WorkerW windows and
                            // stayed at 1 new WorkerW for 100ms, both desktop & taskbar are committed.
                            if since.elapsed() >= Duration::from_millis(100) {
                                break;
                            }
                        } else {
                            single_new_since = None;
                        }
                    } else if !anim_on {
                        let trans_changed = fs::metadata(&trans_path)
                            .and_then(|m| m.modified())
                            .ok()
                            .map(|mt| Some(mt) != before_mod)
                            .unwrap_or(false);
                        if (trans_changed && done_t.elapsed() >= Duration::from_millis(120))
                            || done_t.elapsed() >= Duration::from_millis(300)
                        {
                            break;
                        }
                    } else if done_t.elapsed() >= Duration::from_millis(700) {
                        // Animations enabled, but Explorer never spawned a fade WorkerW
                        // (e.g., same wallpaper re-applied). Exit cleanly.
                        break;
                    }
                }

                let _ = DwmFlush();
            }
            if !is_canceled() {
                let _ = DwmFlush();
                let _ = DwmFlush();
            }
        } else {
            // Classic Windows 10 / 11 23H2 fallback path
            let wait_start = Instant::now();
            while !is_canceled() && wait_start.elapsed() < Duration::from_millis(850) {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if set_done.load(Ordering::Acquire) {
                    let now_mod = fs::metadata(&trans_path).and_then(|m| m.modified()).ok();
                    if now_mod.is_some() && now_mod != before_mod {
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(16));
            }
            let file_mb = fs::metadata(new_path)
                .map(|m| m.len() as f32 / (1024.0 * 1024.0))
                .unwrap_or(1.0);
            let hold_ms = (FIXED_HOLD_MS + (file_mb * 28.0).min(380.0)).clamp(240.0, 900.0) as u64;
            let hold_start = Instant::now();
            while hold_start.elapsed() < Duration::from_millis(hold_ms) {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                std::thread::sleep(Duration::from_millis(16));
            }
        }

        for ov in overlays {
            let _ = DestroyWindow(ov.hwnd);
        }
        drop(new_srv);
        drop(cb);
        drop(sampler);
        drop(ps);
        drop(vs);
        if device_lost {
            drop(ctx);
            drop(factory);
            drop(dev);
            return;
        }
    }

    // Keep the clean D3D11 device warm for 5 minutes inside the isolated GPU helper process.
    park_warm_d3d11(dev, ctx, factory);
}

pub fn self_test_transition_shader() -> Result<[u8; 4], String> {
    let (dev, ctx, _factory) = create_d3d11_device().ok_or("D3D11 device failed")?;
    let shaders = get_shader_bytecodes()?;
    unsafe {
        let mut vs: Option<ID3D11VertexShader> = None;
        let mut ps: Option<ID3D11PixelShader> = None;
        dev.CreateVertexShader(&shaders.trans_vs, None, Some(&mut vs))
            .map_err(|e| format!("CreateTransitionVS: {e}"))?;
        dev.CreatePixelShader(&shaders.trans_ps, None, Some(&mut ps))
            .map_err(|e| format!("CreateTransitionPS: {e}"))?;
        let vs = vs.ok_or("null transition VS")?;
        let ps = ps.ok_or("null transition PS")?;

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

        let cb_desc = D3D11_BUFFER_DESC {
            ByteWidth: std::mem::size_of::<TransitionCB>() as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let mut cb: Option<ID3D11Buffer> = None;
        dev.CreateBuffer(&cb_desc, None, Some(&mut cb))
            .map_err(|e| format!("CreateCB: {e}"))?;
        let cb = cb.ok_or("null cb")?;

        let old_img = RgbaImage { width: 2, height: 2, orig_width: 2, orig_height: 2, pixels: [20, 40, 220, 255].repeat(4) };
        let new_img = RgbaImage { width: 2, height: 2, orig_width: 2, orig_height: 2, pixels: [230, 80, 40, 255].repeat(4) };
        let old_srv = create_texture_srv(&dev, &old_img).ok_or("old SRV failed")?;
        let new_srv = create_texture_srv(&dev, &new_img).ok_or("new SRV failed")?;

        let rt_desc = D3D11_TEXTURE2D_DESC {
            Width: 16,
            Height: 16,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..Default::default()
        };
        let mut rt_tex: Option<ID3D11Texture2D> = None;
        dev.CreateTexture2D(&rt_desc, None, Some(&mut rt_tex))
            .map_err(|e| format!("CreateRT: {e}"))?;
        let rt_tex = rt_tex.ok_or("null RT")?;
        let mut rtv: Option<ID3D11RenderTargetView> = None;
        dev.CreateRenderTargetView(&rt_tex, None, Some(&mut rtv))
            .map_err(|e| format!("CreateRTV: {e}"))?;
        let rtv = rtv.ok_or("null RTV")?;

        let st_desc = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..rt_desc
        };
        let mut staging: Option<ID3D11Texture2D> = None;
        dev.CreateTexture2D(&st_desc, None, Some(&mut staging))
            .map_err(|e| format!("CreateStaging: {e}"))?;
        let staging = staging.ok_or("null staging")?;

        let vp = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: 16.0,
            Height: 16.0,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        ctx.RSSetViewports(Some(&[vp]));
        ctx.OMSetRenderTargets(Some(&[Some(rtv)]), None);
        ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ctx.VSSetShader(&vs, None);
        ctx.PSSetShader(&ps, None);
        ctx.PSSetSamplers(0, Some(&[Some(sampler)]));
        ctx.PSSetConstantBuffers(0, Some(&[Some(cb.clone())]));

        let data = TransitionCB::fullscreen(
            1.0,
            (TransitionKind::Circle as u32) as f32,
            1.0,
            [0.5, 0.5],
            [1.0, 1.0],
            [1.0, 1.0],
        );
        ctx.UpdateSubresource(&cb, 0, None, &data as *const _ as *const _, 0, 0);
        ctx.PSSetShaderResources(0, Some(&[Some(old_srv), Some(new_srv)]));
        ctx.Draw(3, 0);
        ctx.OMSetRenderTargets(None, None);
        ctx.CopyResource(&staging, &rt_tex);

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .map_err(|e| format!("Map staging: {e}"))?;
        let row_pitch = mapped.RowPitch as usize;
        let ptr = mapped.pData as *const u8;
        let off = 8 * row_pitch + 8 * 4;
        let bgra = [*ptr.add(off), *ptr.add(off + 1), *ptr.add(off + 2), *ptr.add(off + 3)];
        ctx.Unmap(&staging, 0);

        // At progress=1.0, center pixel must match new_img RGB(230,80,40) -> BGRA(40,80,230,255)
        if bgra[2] < 200 || bgra[3] < 250 {
            return Err(format!("Transition shader drew unexpected center BGRA={bgra:?}"));
        }
        Ok(bgra)
    }
}

pub fn self_test_workerw_overlay() -> Result<String, String> {
    let Some(desktop_host) = find_desktop_host() else {
        return Ok("FALLBACK_POPUP (Desktop host inaccessible in sandbox)".into());
    };
    let (host, label) = match desktop_host {
        DesktopHost::ProgmanRaised { progman, .. } => (progman, "PROGMAN_RAISED_OK"),
        DesktopHost::ClassicWorkerW { workerw } => (workerw, "WORKERW_CHILD_OK"),
    };
    let (dev, _ctx, factory) = create_d3d11_device().ok_or("D3D11 device failed")?;
    unsafe {
        let cls = to_wide_null("WallFlowRustWorkerWTest");
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(overlay_wndproc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(cls.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
        let host_dpi = GetWindowDpiAwarenessContext(host);
        let prev_dpi = if !host_dpi.0.is_null() {
            Some(SetThreadDpiAwarenessContext(host_dpi))
        } else {
            None
        };
        let hwnd = CreateWindowExW(
            WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            PCWSTR(cls.as_ptr()),
            PCWSTR::null(),
            WS_CHILD | WS_CLIPSIBLINGS | WS_DISABLED,
            0,
            0,
            64,
            64,
            host,
            None,
            hinst,
            None,
        );
        if let Some(pd) = prev_dpi {
            let _ = SetThreadDpiAwarenessContext(pd);
        }
        let hwnd = hwnd.map_err(|e| format!("DesktopHost WS_CHILD CreateWindowExW: {e}"))?;
        let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: 64,
            Height: 64,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            ..Default::default()
        };
        let swap = factory.CreateSwapChainForHwnd(&dev, hwnd, &sc_desc, None, None);
        let _ = DestroyWindow(hwnd);
        swap.map_err(|e| format!("DesktopHost SwapChain: {e}"))?;
        Ok(format!("{label} (host=0x{:x})", host.0 as usize))
    }
}

fn resolve_origin(
    kind: OriginKind,
    cursor: POINT,
    bounds: RECT,
    rand_corner: usize,
) -> [f32; 2] {
    match kind {
        OriginKind::Center => [0.5, 0.5],
        OriginKind::TopLeft => [0.0, 0.0],
        OriginKind::BottomRight => [1.0, 1.0],
        OriginKind::RandomCorner => match rand_corner & 3 {
            0 => [0.0, 0.0],
            1 => [1.0, 0.0],
            2 => [0.0, 1.0],
            _ => [1.0, 1.0],
        },
        OriginKind::Cursor => {
            let w = (bounds.right - bounds.left).max(1) as f32;
            let h = (bounds.bottom - bounds.top).max(1) as f32;
            [
                ((cursor.x - bounds.left) as f32 / w).clamp(0.0, 1.0),
                ((cursor.y - bounds.top) as f32 / h).clamp(0.0, 1.0),
            ]
        }
    }
}

pub fn create_d3d11_device() -> Option<(ID3D11Device, ID3D11DeviceContext, IDXGIFactory2)> {
    unsafe {
        let mut dev: Option<ID3D11Device> = None;
        let mut ctx: Option<ID3D11DeviceContext> = None;
        let levels = [D3D_FEATURE_LEVEL_11_0];
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            None,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )
        .ok()?;
        let dev = dev?;
        let ctx = ctx?;
        let dxgi_dev: IDXGIDevice = dev.cast().ok()?;
        let adapter = dxgi_dev.GetAdapter().ok()?;
        let factory: IDXGIFactory2 = adapter.GetParent().ok()?;
        Some((dev, ctx, factory))
    }
}

/// Non-destructive benchmark comparing Click-to-First-Frame transition delay:
/// - BEFORE (cold path): creates a fresh D3D11 device + decodes both old and new wallpapers from disk + uploads + presents Frame 0.
/// - AFTER (fast path): reuses the live D3D11 device from Picker + consumes predecoded old & new images + uploads + presents Frame 0.
///
/// Uses an offscreen monitor-sized swapchain so desktop wallpaper and config.json are never modified.
pub fn bench_click_to_first_frame(cfg: &AppConfig) -> Result<(f64, f64, String), String> {
    let mons = enum_monitors();
    let mon = mons.first().copied().ok_or("No monitor detected")?;
    let ow = mon.width() as u32;
    let oh = mon.height() as u32;
    let max_w = ow.clamp(1280, 3840);

    // Pick a real read-only image from user's folder (or current wallpaper) for realistic WIC decode cost.
    let current_wp = get_wallpaper_for_monitor(mon.bounds);
    let local_files = crate::win_util::list_local_wallpapers(&cfg.wallpaper_folder);
    let new_path = local_files
        .first()
        .cloned()
        .or_else(|| current_wp.clone())
        .ok_or("No readable local or current wallpaper found for benchmark")?;
    let old_path = current_wp.unwrap_or_else(|| new_path.clone());

    let shaders = get_shader_bytecodes()?;
    let img_desc = format!(
        "{} ({}x{} monitor)",
        new_path.file_name().unwrap_or_default().to_string_lossy(),
        ow,
        oh
    );

    let run_draw_frame0 = |dev: &ID3D11Device,
                           ctx: &ID3D11DeviceContext,
                           factory: &IDXGIFactory2,
                           old_img: &RgbaImage,
                           new_img: &RgbaImage|
     -> Result<(), String> {
        unsafe {
            let mut vs: Option<ID3D11VertexShader> = None;
            let mut ps: Option<ID3D11PixelShader> = None;
            dev.CreateVertexShader(&shaders.trans_vs, None, Some(&mut vs))
                .map_err(|e| format!("VS: {e}"))?;
            dev.CreatePixelShader(&shaders.trans_ps, None, Some(&mut ps))
                .map_err(|e| format!("PS: {e}"))?;
            let (vs, ps) = (vs.unwrap(), ps.unwrap());

            let samp_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                ..Default::default()
            };
            let mut sampler: Option<ID3D11SamplerState> = None;
            dev.CreateSamplerState(&samp_desc, Some(&mut sampler))
                .map_err(|e| format!("Sampler: {e}"))?;
            let sampler = sampler.unwrap();

            let cb_desc = D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of::<TransitionCB>() as u32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            let mut cb: Option<ID3D11Buffer> = None;
            dev.CreateBuffer(&cb_desc, None, Some(&mut cb))
                .map_err(|e| format!("CB: {e}"))?;
            let cb = cb.unwrap();

            let old_srv = create_texture_srv(dev, old_img).ok_or("old SRV")?;
            let new_srv = create_texture_srv(dev, new_img).ok_or("new SRV")?;

            let cls = to_wide_null("WallFlowRustBenchTrans");
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(overlay_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                -32000,
                -32000,
                ow as i32,
                oh as i32,
                None,
                None,
                hinst,
                None,
            )
            .map_err(|e| format!("HWND: {e}"))?;

            let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: ow,
                Height: oh,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                ..Default::default()
            };
            let swap = factory
                .CreateSwapChainForHwnd(dev, hwnd, &sc_desc, None, None)
                .map_err(|e| { let _ = DestroyWindow(hwnd); format!("Swap: {e}") })?;
            let back: ID3D11Texture2D = swap.GetBuffer(0).map_err(|e| format!("Back: {e}"))?;
            let mut rtv: Option<ID3D11RenderTargetView> = None;
            dev.CreateRenderTargetView(&back, None, Some(&mut rtv)).map_err(|e| format!("RTV: {e}"))?;
            let rtv = rtv.unwrap();

            let vp = D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: ow as f32, Height: oh as f32, MinDepth: 0.0, MaxDepth: 1.0 };
            ctx.RSSetViewports(Some(&[vp]));
            ctx.OMSetRenderTargets(Some(&[Some(rtv)]), None);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&vs, None);
            ctx.PSSetShader(&ps, None);
            ctx.PSSetSamplers(0, Some(&[Some(sampler)]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
            let data = TransitionCB::fullscreen(
                0.0,
                (TransitionKind::Ripple as u32) as f32,
                ow as f32 / oh.max(1) as f32,
                [0.5, 0.5],
                uv_scale_uniform_to_fill(ow, oh, old_img.width, old_img.height),
                uv_scale_uniform_to_fill(ow, oh, new_img.width, new_img.height),
            );
            ctx.UpdateSubresource(&cb, 0, None, &data as *const _ as *const _, 0, 0);
            ctx.PSSetShaderResources(0, Some(&[Some(old_srv), Some(new_srv)]));
            ctx.Draw(3, 0);
            let _ = swap.Present(0, DXGI_PRESENT(0));
            ctx.Flush();

            let _ = DestroyWindow(hwnd);
            Ok(())
        }
    };

    // BEFORE (cold): create new D3D device + WIC decode both images + Frame 0 Present (median of 3).
    let mut before_runs = Vec::with_capacity(3);
    for _ in 0..3 {
        let t0 = Instant::now();
        let (dev, ctx, factory) = create_d3d11_device().ok_or("Cold D3D11 failed")?;
        let new_img = decode_image_file_wic(&new_path, max_w).ok_or("Cold decode new failed")?;
        let old_img = decode_image_file_wic(&old_path, max_w).ok_or("Cold decode old failed")?;
        run_draw_frame0(&dev, &ctx, &factory, &old_img, &new_img)?;
        before_runs.push(t0.elapsed().as_secs_f64() * 1000.0);
    }

    // AFTER (fast): live D3D device from Picker + predecoded old & new images already in RAM (median of 3).
    let (reused_dev, reused_ctx, reused_factory) = create_d3d11_device().ok_or("Fast D3D11 failed")?;
    let pre_new = decode_image_file_wic(&new_path, max_w).ok_or("Predecode new failed")?;
    let pre_old = decode_image_file_wic(&old_path, max_w).ok_or("Predecode old failed")?;

    let mut after_runs = Vec::with_capacity(3);
    for _ in 0..3 {
        let t0 = Instant::now();
        run_draw_frame0(&reused_dev, &reused_ctx, &reused_factory, &pre_old, &pre_new)?;
        after_runs.push(t0.elapsed().as_secs_f64() * 1000.0);
    }

    before_runs.sort_by(|a, b| a.total_cmp(b));
    after_runs.sort_by(|a, b| a.total_cmp(b));
    Ok((before_runs[1], after_runs[1], img_desc))
}

/// True Live Reveal for Wallpaper Engine:
/// Never stretches a 1:1 square `preview.jpg` across a 16:9 monitor!
/// - If Wallpaper Engine is ALREADY running (switching WE A -> WE B): invokes `openWallpaper`
///   directly so Wallpaper Engine performs its own native live crossfade between running scenes.
/// - If switching from a static wallpaper -> WE (cold-start from 0 MB):
///   1. Locks the exact current static desktop wallpaper (`oldTex`) onto a premultiplied-alpha
///      DirectComposition overlay behind desktop icons & behind the transparent taskbar.
///   2. Spawns `wallpaper64.exe -control openWallpaper` hidden behind that overlay.
///   3. Waits cleanly for Wallpaper Engine's live window to appear + settle (100% preemptible).
///   4. Runs your chosen GPU HLSL shader (`Circle`, `Ripple`, `Wave`, `Diagonal`, `Burn`, `Zoom`,
///      `Expand`) with `AlphaMaskOnly = 2.0` to cut away `oldTex` (`alpha: 1 -> 0`) and reveal the
///      REAL, live, moving 16:9 Wallpaper Engine scene right underneath!
pub fn spawn_we_live_reveal_async(
    cfg: AppConfig,
    we_exe: PathBuf,
    project_json: PathBuf,
    active_mon_idx: Option<usize>,
    mon_override: Option<i32>,
    predecoded_old: Option<Vec<(RECT, Arc<RgbaImage>)>>,
) {
    let my_gen = cancel_active_transition();
    let handle = std::thread::spawn(move || {
        if TRANSITION_CANCEL_GEN.load(Ordering::Acquire) != my_gen {
            return;
        }
        let _com = crate::win_util::ComGuard::new();
        let all_monitors = enum_monitors();
        let target_indices = crate::wallpaper_engine::resolve_we_target_monitors(
            cfg.we_monitor_mode,
            cfg.target_monitor,
            active_mon_idx,
            mon_override,
            &all_monitors,
        );

        // Remember active WE wallpaper asynchronously so pressing Alt+W auto-selects it cleanly!
        let proj_str = project_json.to_string_lossy().into_owned();
        AppConfig::update_on_disk(|disk| {
            disk.last_we_wallpaper = proj_str;
        });

        // Case A: Wallpaper Engine is already running (WE -> WE switch). Apply across ALL resolved
        // monitors (`-monitor 0`, `-monitor 1`, ...) cleanly without flashing a stale static image!
        if crate::wallpaper_engine::is_wallpaper_engine_running() {
            let _ = crate::wallpaper_engine::apply_wallpaper_engine_monitors(
                &we_exe,
                &project_json,
                &target_indices,
            );
            return;
        }

        // Case B: Static wallpaper -> Wallpaper Engine (True Live Reveal via DirectComposition cutout).
        let Some(_guard) = TransitionGuard::acquire_preempting_for_gen(my_gen) else {
            let _ = crate::wallpaper_engine::apply_wallpaper_engine_monitors(
                &we_exe,
                &project_json,
                &target_indices,
            );
            return;
        };
        run_we_live_reveal_inner(
            &cfg,
            &we_exe,
            &project_json,
            &all_monitors,
            &target_indices,
            predecoded_old,
            my_gen,
        );
    });
    store_active_transition_handle(handle);
}

struct LiveRevealOverlay {
    width: u32,
    height: u32,
    hwnd: HWND,
    is_workerw_child: bool,
    swap: IDXGISwapChain1,
    rtv: ID3D11RenderTargetView,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    old_srv: ID3D11ShaderResourceView,
    old_uv_scale: [f32; 2],
    origin: [f32; 2],
}

fn run_we_live_reveal_inner(
    cfg: &AppConfig,
    we_exe: &Path,
    project_json: &Path,
    all_monitors: &[MonitorRect],
    target_indices: &[usize],
    predecoded_old: Option<Vec<(RECT, Arc<RgbaImage>)>>,
    my_gen: u64,
) {
    let is_canceled = || TRANSITION_CANCEL_GEN.load(Ordering::Acquire) != my_gen;
    if all_monitors.is_empty() {
        let _ = crate::wallpaper_engine::apply_wallpaper_engine_monitors(
            we_exe,
            project_json,
            target_indices,
        );
        return;
    }
    let targets: Vec<MonitorRect> = target_indices
        .iter()
        .filter_map(|&idx| all_monitors.get(idx).copied())
        .collect();
    let targets = if targets.is_empty() {
        all_monitors.to_vec()
    } else {
        targets
    };
    let max_w = targets
        .iter()
        .map(|m| m.width() as u32)
        .max()
        .unwrap_or(1920)
        .clamp(1280, 3840);
    let cursor = cursor_pos();

    let Some((dev, ctx, factory)) = create_d3d11_device() else {
        let _ = crate::wallpaper_engine::apply_wallpaper_engine_monitors(
            we_exe,
            project_json,
            target_indices,
        );
        return;
    };
    let Ok(shaders) = get_shader_bytecodes() else {
        let _ = crate::wallpaper_engine::apply_wallpaper_engine_monitors(
            we_exe,
            project_json,
            target_indices,
        );
        return;
    };

    unsafe {
        let Ok(dxgi_dev) = dev.cast::<IDXGIDevice>() else {
            let _ = crate::wallpaper_engine::apply_wallpaper_engine_monitors(
                we_exe,
                project_json,
                target_indices,
            );
            return;
        };
        let Ok(dcomp): Result<IDCompositionDevice, _> = DCompositionCreateDevice(&dxgi_dev) else {
            let _ = crate::wallpaper_engine::apply_wallpaper_engine_monitors(
                we_exe,
                project_json,
                target_indices,
            );
            return;
        };

        let mut vs: Option<ID3D11VertexShader> = None;
        let mut ps: Option<ID3D11PixelShader> = None;
        if dev.CreateVertexShader(&shaders.trans_vs, None, Some(&mut vs)).is_err()
            || dev.CreatePixelShader(&shaders.trans_ps, None, Some(&mut ps)).is_err()
        {
            let _ = crate::wallpaper_engine::apply_wallpaper_engine_monitors(
                we_exe,
                project_json,
                target_indices,
            );
            return;
        }
        let (vs, ps) = (vs.unwrap(), ps.unwrap());

        let samp_desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            ..Default::default()
        };
        let mut sampler: Option<ID3D11SamplerState> = None;
        let cb_desc = D3D11_BUFFER_DESC {
            ByteWidth: std::mem::size_of::<TransitionCB>() as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let mut cb: Option<ID3D11Buffer> = None;
        if dev.CreateSamplerState(&samp_desc, Some(&mut sampler)).is_err()
            || dev.CreateBuffer(&cb_desc, None, Some(&mut cb)).is_err()
        {
            let _ = crate::wallpaper_engine::apply_wallpaper_engine_monitors(
                we_exe,
                project_json,
                target_indices,
            );
            return;
        }
        let (sampler, cb) = (sampler.unwrap(), cb.unwrap());

        let dummy_img = RgbaImage {
            width: 1,
            height: 1,
            orig_width: 1,
            orig_height: 1,
            pixels: vec![0, 0, 0, 0],
        };
        let Some(dummy_srv) = create_texture_srv(&dev, &dummy_img) else {
            let _ = crate::wallpaper_engine::apply_wallpaper_engine_monitors(
                we_exe,
                project_json,
                target_indices,
            );
            return;
        };

        let cls_name = to_wide_null("WallFlowRustLiveRevealOverlay");
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(overlay_wndproc),
            hInstance: hinst.into(),
            hCursor: arrow,
            lpszClassName: PCWSTR(cls_name.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let desktop_host = find_desktop_host();
        let host_parent = desktop_host.map(|h| match h {
            DesktopHost::ProgmanRaised { progman, .. } => progman,
            DesktopHost::ClassicWorkerW { workerw } => workerw,
        });
        let initial_workerws = match desktop_host {
            Some(DesktopHost::ProgmanRaised { progman, .. }) => progman_workerw_children(progman),
            _ => Vec::new(),
        };

        let mut rng = rand::thread_rng();
        let resolved = if cfg.transition == TransitionKind::Random {
            TransitionKind::CONCRETE[rng.gen_range(0..TransitionKind::CONCRETE.len())]
        } else {
            cfg.transition
        };
        let rand_corner = rng.gen_range(0..4);

        let mut overlays: Vec<LiveRevealOverlay> = Vec::with_capacity(targets.len());
        for mon in &targets {
            if is_canceled() {
                break;
            }
            let pre_old_ref = predecoded_old.as_ref().and_then(|list| {
                list.iter()
                    .find(|(r, _)| r.left == mon.bounds.left && r.top == mon.bounds.top)
                    .map(|(_, img)| img.as_ref())
            });
            let fallback_old = if pre_old_ref.is_none() {
                get_wallpaper_for_monitor(mon.bounds)
                    .and_then(|p| decode_image_file_wic(&p, max_w))
            } else {
                None
            };
            let Some(oi) = pre_old_ref.or(fallback_old.as_ref()) else {
                continue;
            };
            let Some(old_srv) = create_texture_srv(&dev, oi) else {
                continue;
            };

            let try_create_dcomp = |hwnd: HWND, ow: u32, oh: u32| -> Option<(
                IDXGISwapChain1,
                ID3D11RenderTargetView,
                IDCompositionTarget,
                IDCompositionVisual,
            )> {
                let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
                    Width: ow,
                    Height: oh,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 2,
                    Scaling: DXGI_SCALING_STRETCH,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                    AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                    ..Default::default()
                };
                let swap = factory.CreateSwapChainForComposition(&dev, &sc_desc, None).ok()?;
                let back: ID3D11Texture2D = swap.GetBuffer(0).ok()?;
                let mut rtv: Option<ID3D11RenderTargetView> = None;
                dev.CreateRenderTargetView(&back, None, Some(&mut rtv)).ok()?;
                let rtv = rtv?;
                let target = dcomp.CreateTargetForHwnd(hwnd, true).ok()?;
                let visual = dcomp.CreateVisual().ok()?;
                visual.SetContent(&swap).ok()?;
                target.SetRoot(&visual).ok()?;
                Some((swap, rtv, target, visual))
            };

            struct BuiltDComp {
                hwnd: HWND,
                ow: u32,
                oh: u32,
                is_child: bool,
                swap: IDXGISwapChain1,
                rtv: ID3D11RenderTargetView,
                target: IDCompositionTarget,
                visual: IDCompositionVisual,
            }
            let mut built: Option<BuiltDComp> = None;
            if let Some(host) = host_parent {
                let host_dpi = GetWindowDpiAwarenessContext(host);
                let prev_dpi = if !host_dpi.0.is_null() {
                    Some(SetThreadDpiAwarenessContext(host_dpi))
                } else {
                    None
                };
                let mut pt = POINT { x: mon.bounds.left, y: mon.bounds.top };
                let _ = ScreenToClient(host, &mut pt);
                let mw = mon.width().max(1) as u32;
                let mh = mon.height().max(1) as u32;
                let created = CreateWindowExW(
                    WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                    PCWSTR(cls_name.as_ptr()),
                    PCWSTR::null(),
                    WS_CHILD | WS_CLIPSIBLINGS | WS_DISABLED,
                    pt.x,
                    pt.y,
                    mw as i32,
                    mh as i32,
                    host,
                    None,
                    hinst,
                    None,
                );
                if let Some(pd) = prev_dpi {
                    let _ = SetThreadDpiAwarenessContext(pd);
                }
                if let Ok(h) = created {
                    if let Some((swap, rtv, target, visual)) = try_create_dcomp(h, mw, mh) {
                        built = Some(BuiltDComp { hwnd: h, ow: mw, oh: mh, is_child: true, swap, rtv, target, visual });
                    } else {
                        let _ = DestroyWindow(h);
                    }
                }
            }
            if built.is_none() {
                let safe = mon.work;
                let sw = (safe.right - safe.left).max(1) as u32;
                let sh = (safe.bottom - safe.top).max(1) as u32;
                if let Ok(h) = CreateWindowExW(
                    WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                    PCWSTR(cls_name.as_ptr()),
                    PCWSTR::null(),
                    WS_POPUP,
                    safe.left,
                    safe.top,
                    sw as i32,
                    sh as i32,
                    None,
                    None,
                    hinst,
                    None,
                ) {
                    if let Some((swap, rtv, target, visual)) = try_create_dcomp(h, sw, sh) {
                        built = Some(BuiltDComp { hwnd: h, ow: sw, oh: sh, is_child: false, swap, rtv, target, visual });
                    } else {
                        let _ = DestroyWindow(h);
                    }
                }
            }
            let Some(BuiltDComp { hwnd, ow, oh, is_child, swap, rtv, target: dcomp_target, visual: dcomp_visual }) = built else {
                continue;
            };
            let old_uv = uv_scale_uniform_to_fill(ow, oh, oi.width, oi.height);
            let origin = resolve_origin(cfg.origin, cursor, mon.bounds, rand_corner);
            overlays.push(LiveRevealOverlay {
                width: ow,
                height: oh,
                hwnd,
                is_workerw_child: is_child,
                swap,
                rtv,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                old_srv,
                old_uv_scale: old_uv,
                origin,
            });
        }

        if overlays.is_empty() || is_canceled() {
            for ov in overlays {
                let _ = DestroyWindow(ov.hwnd);
            }
            if !is_canceled() {
                let _ = crate::wallpaper_engine::apply_wallpaper_engine_monitors(
                    we_exe,
                    project_json,
                    target_indices,
                );
            }
            return;
        }

        let _ = dcomp.Commit();
        let mode_f = if cfg.reduce_motion {
            7.0
        } else {
            (resolved as u32) as f32
        };

        let draw_all = |progress: f32, vsync: bool| -> bool {
            let clear = [0.0f32, 0.0, 0.0, 0.0];
            for (i, ov) in overlays.iter().enumerate() {
                let vp = D3D11_VIEWPORT {
                    TopLeftX: 0.0,
                    TopLeftY: 0.0,
                    Width: ov.width as f32,
                    Height: ov.height as f32,
                    MinDepth: 0.0,
                    MaxDepth: 1.0,
                };
                ctx.RSSetViewports(Some(&[vp]));
                ctx.OMSetRenderTargets(Some(&[Some(ov.rtv.clone())]), None);
                ctx.ClearRenderTargetView(&ov.rtv, &clear);
                ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                ctx.VSSetShader(&vs, None);
                ctx.PSSetShader(&ps, None);
                ctx.PSSetSamplers(0, Some(&[Some(sampler.clone())]));
                ctx.PSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
                let data = TransitionCB::fullscreen_cutout(
                    progress,
                    mode_f,
                    ov.width as f32 / ov.height.max(1) as f32,
                    ov.origin,
                    ov.old_uv_scale,
                );
                ctx.UpdateSubresource(&cb, 0, None, &data as *const _ as *const _, 0, 0);
                ctx.PSSetShaderResources(0, Some(&[Some(ov.old_srv.clone()), Some(dummy_srv.clone())]));
                ctx.Draw(3, 0);
                let sync = if vsync && i == 0 { 1 } else { 0 };
                let hr = ov.swap.Present(sync, DXGI_PRESENT(0));
                if hr == DXGI_ERROR_DEVICE_REMOVED || hr == DXGI_ERROR_DEVICE_RESET {
                    return false;
                }
            }
            true
        };

        let pin_behind_defview = |force: bool| {
            if let Some(DesktopHost::ProgmanRaised { defview, .. }) = desktop_host {
                let first_after = GetWindow(defview, GW_HWNDNEXT).unwrap_or_default();
                let already_front = overlays.iter().any(|ov| ov.hwnd == first_after);
                if force || !already_front {
                    let mut after = defview;
                    for ov in &overlays {
                        if ov.is_workerw_child {
                            let _ = SetWindowPos(
                                ov.hwnd,
                                after,
                                0,
                                0,
                                0,
                                0,
                                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                            );
                            after = ov.hwnd;
                        }
                    }
                }
            }
        };

        // Present Frame 0 (100% opaque current static wallpaper) BEFORE showing -> zero flash!
        draw_all(0.0, false);
        for ov in &overlays {
            let _ = ShowWindow(ov.hwnd, SW_SHOWNOACTIVATE);
            if !ov.is_workerw_child {
                let _ = SetWindowPos(
                    ov.hwnd,
                    HWND_BOTTOM,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
        pin_behind_defview(true);
        let _ = DwmFlush();

        // Now launch Wallpaper Engine HIDDEN behind our opaque `oldTex` overlays on ALL targeted monitors!
        // Run the multi-monitor dispatch on a short helper thread so this loop keeps pumping Win32
        // messages & pinning Z-order behind desktop icons while secondary monitors bind!
        let we_dispatch_done = Arc::new(AtomicBool::new(false));
        {
            let exe_bg = we_exe.to_path_buf();
            let proj_bg = project_json.to_path_buf();
            let indices_bg = target_indices.to_vec();
            let done_bg = we_dispatch_done.clone();
            std::thread::spawn(move || {
                let _ = crate::wallpaper_engine::apply_wallpaper_engine_monitors(
                    &exe_bg,
                    &proj_bg,
                    &indices_bg,
                );
                done_bg.store(true, Ordering::Release);
            });
        }

        // Wait cleanly for Wallpaper Engine to spawn its live WorkerW / render window across ALL
        // target monitors + settle beat, keeping our `oldTex` overlays pinned behind icons so
        // the cold boot is 100% invisible!
        let mut msg = MSG::default();
        let boot_start = Instant::now();
        let settle_ms = u64::from(cfg.we_reveal_delay_ms.clamp(180, 900));
        let max_boot_ms = if target_indices.len() > 1 { 2200 } else { 1600 };
        let mut we_window_seen_at: Option<Instant> = None;
        while !is_canceled() && boot_start.elapsed() < Duration::from_millis(max_boot_ms) {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            pin_behind_defview(false);
            if we_window_seen_at.is_none() && we_dispatch_done.load(Ordering::Acquire) {
                let saw_new_workerw = match desktop_host {
                    Some(DesktopHost::ProgmanRaised { progman, .. }) => progman_workerw_children(progman)
                        .iter()
                        .any(|w| !initial_workerws.contains(w) && !overlays.iter().any(|ov| ov.hwnd == *w)),
                    _ => false,
                };
                if saw_new_workerw
                    || (crate::wallpaper_engine::is_wallpaper_engine_running()
                        && boot_start.elapsed() >= Duration::from_millis(550))
                {
                    we_window_seen_at = Some(Instant::now());
                }
            }
            if let Some(seen) = we_window_seen_at {
                if seen.elapsed() >= Duration::from_millis(settle_ms) {
                    break;
                }
            }
            let _ = DwmFlush();
        }

        // Now run the 180 Hz VSync GPU Cutout Transition (`oldTex` alpha 1 -> 0) revealing
        // the REAL, LIVE, 16:9 running Wallpaper Engine scene right underneath!
        let dur = if cfg.reduce_motion {
            REDUCE_MOTION_DURATION_SECS
        } else if resolved == TransitionKind::Expand {
            crate::motion::EXPAND_DURATION_SECS
        } else {
            cfg.duration_secs.clamp(0.25, 2.0)
        };
        let anim_start = Instant::now();
        while !is_canceled() {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            pin_behind_defview(false);
            let raw_t = (anim_start.elapsed().as_secs_f32() / dur).clamp(0.0, 1.0);
            let eased = if !cfg.reduce_motion && resolved == TransitionKind::Expand {
                expand_bezier(raw_t)
            } else {
                ease_out_cubic(raw_t)
            };
            if !draw_all(eased, true) || raw_t >= 1.0 {
                break;
            }
        }
        if !is_canceled() {
            let _ = draw_all(1.0, false);
            let _ = DwmFlush();
        }

        for ov in overlays {
            let _ = DestroyWindow(ov.hwnd);
        }
        drop(dummy_srv);
        drop(cb);
        drop(sampler);
        drop(ps);
        drop(vs);
        drop(dcomp);
        drop(ctx);
        drop(factory);
        drop(dev);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cutout_shader_renders_opaque_at_0_and_transparent_at_1() {
        let Some((dev, ctx, _fac)) = create_d3d11_device() else {
            return; // headless CI without GPU
        };
        let shaders = get_shader_bytecodes().expect("compile HLSL");
        unsafe {
            let mut vs: Option<ID3D11VertexShader> = None;
            let mut ps: Option<ID3D11PixelShader> = None;
            dev.CreateVertexShader(&shaders.trans_vs, None, Some(&mut vs)).unwrap();
            dev.CreatePixelShader(&shaders.trans_ps, None, Some(&mut ps)).unwrap();
            let (vs, ps) = (vs.unwrap(), ps.unwrap());

            let rt_desc = D3D11_TEXTURE2D_DESC {
                Width: 32,
                Height: 32,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                ..Default::default()
            };
            let mut rt_tex: Option<ID3D11Texture2D> = None;
            dev.CreateTexture2D(&rt_desc, None, Some(&mut rt_tex)).unwrap();
            let rt_tex = rt_tex.unwrap();
            let mut rtv: Option<ID3D11RenderTargetView> = None;
            dev.CreateRenderTargetView(&rt_tex, None, Some(&mut rtv)).unwrap();
            let rtv = rtv.unwrap();

            let mut st_desc = rt_desc;
            st_desc.Usage = D3D11_USAGE_STAGING;
            st_desc.BindFlags = 0;
            st_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut st_tex: Option<ID3D11Texture2D> = None;
            dev.CreateTexture2D(&st_desc, None, Some(&mut st_tex)).unwrap();
            let st_tex = st_tex.unwrap();

            let red_img = RgbaImage {
                width: 2,
                height: 2,
                orig_width: 2,
                orig_height: 2,
                pixels: vec![220, 40, 40, 255, 220, 40, 40, 255, 220, 40, 40, 255, 220, 40, 40, 255],
            };
            let old_srv = create_texture_srv(&dev, &red_img).unwrap();
            let dummy_srv = old_srv.clone();

            let samp_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                ..Default::default()
            };
            let mut sampler: Option<ID3D11SamplerState> = None;
            dev.CreateSamplerState(&samp_desc, Some(&mut sampler)).unwrap();
            let sampler = sampler.unwrap();

            let cb_desc = D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of::<TransitionCB>() as u32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            let mut cb: Option<ID3D11Buffer> = None;
            dev.CreateBuffer(&cb_desc, None, Some(&mut cb)).unwrap();
            let cb = cb.unwrap();

            let sample_center = |progress: f32| -> [u8; 4] {
                let clear = [0.0f32; 4];
                let vp = D3D11_VIEWPORT {
                    TopLeftX: 0.0,
                    TopLeftY: 0.0,
                    Width: 32.0,
                    Height: 32.0,
                    MinDepth: 0.0,
                    MaxDepth: 1.0,
                };
                ctx.RSSetViewports(Some(&[vp]));
                ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
                ctx.ClearRenderTargetView(&rtv, &clear);
                ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                ctx.VSSetShader(&vs, None);
                ctx.PSSetShader(&ps, None);
                ctx.PSSetSamplers(0, Some(&[Some(sampler.clone())]));
                ctx.PSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
                let data = TransitionCB::fullscreen_cutout(
                    progress,
                    (TransitionKind::Ripple as u32) as f32,
                    1.0,
                    [0.5, 0.5],
                    [1.0, 1.0],
                );
                ctx.UpdateSubresource(&cb, 0, None, &data as *const _ as *const _, 0, 0);
                ctx.PSSetShaderResources(0, Some(&[Some(old_srv.clone()), Some(dummy_srv.clone())]));
                ctx.Draw(3, 0);
                ctx.CopyResource(&st_tex, &rt_tex);
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                ctx.Map(&st_tex, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).unwrap();
                let ptr = mapped.pData as *const u8;
                let off = (16 * mapped.RowPitch + 16 * 4) as usize;
                let px = [*ptr.add(off), *ptr.add(off + 1), *ptr.add(off + 2), *ptr.add(off + 3)];
                ctx.Unmap(&st_tex, 0);
                px
            };

            let px0 = sample_center(0.0);
            let px1 = sample_center(1.0);
            assert!(px0[3] >= 245 && px0[2] >= 200, "p=0 must draw opaque oldTex, got {px0:?}");
            assert!(px1[3] <= 5, "p=1 must cut away to transparent (live WE reveal), got {px1:?}");
        }
    }
}
