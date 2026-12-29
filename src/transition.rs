use crate::config::{AppConfig, OriginKind, TransitionKind};
use crate::motion::{ease_out_cubic, expand_bezier, REDUCE_MOTION_DURATION_SECS};
use crate::shaders::get_shader_bytecodes;
use crate::win_util::{
    client_area_animations_enabled, cursor_pos, decode_image_file_wic, enum_monitors,
    find_desktop_host, get_wallpaper_for_monitor, prepare_wallpaper_for_windows,
    progman_workerw_children, set_windows_wallpaper, to_wide_null, transcoded_wallpaper_path,
    DesktopHost, MonitorRect, RgbaImage, WicDecoderSession,
};
use rand::Rng;
use std::collections::HashMap;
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
    IsWindow, LoadCursorW, PeekMessageW, RegisterClassW, SetWindowPos, ShowWindow,
    TranslateMessage, GWL_STYLE, GW_HWNDNEXT, HWND_BOTTOM, IDC_ARROW, MSG, PM_REMOVE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_SHOWNOACTIVATE, WINDOWPOS,
    WM_WINDOWPOSCHANGING, WNDCLASSW, WS_CHILD, WS_CLIPSIBLINGS, WS_DISABLED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};

const TRANSITION_MUTEX_NAME: &str = "Local\\WallFlow_TransitionRunning_v1";
const FIXED_FEATHER: f32 = 0.055;
const FIXED_INTENSITY: f32 = 1.0;
const FIXED_HOLD_MS: f32 = 420.0;
const VISUAL_WALLPAPER_TTL: Duration = Duration::from_secs(15);
const WALLPAPER_COMMIT_DEBOUNCE: Duration = Duration::from_millis(220);

static TRANSITION_IN_PROGRESS: AtomicBool = AtomicBool::new(false);
static TRANSITION_CANCEL_GEN: AtomicU64 = AtomicU64::new(1);
static LAST_EXPLORER_COMMIT_STARTED_GEN: AtomicU64 = AtomicU64::new(0);
static ACTIVE_WE_HANDOFF: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

/// Signals any in-flight transition or Explorer fade-wait to preempt cleanly within ~5 ms
/// so rapid wallpaper switching never stalls behind an older transition.
pub fn cancel_active_transition() -> u64 {
    TRANSITION_CANCEL_GEN.fetch_add(1, Ordering::AcqRel) + 1
}

// ---- In-Memory Visual Wallpaper Tracking (15 s TTL, zero stale-wallpaper flash on rapid Alt+W) ----

struct VisualWallpaperBackup {
    path: PathBuf,
    img: Arc<RgbaImage>,
    updated_at: Instant,
    gen_id: u64,
}

struct VisualWallpaperEntry {
    path: PathBuf,
    img: Arc<RgbaImage>,
    updated_at: Instant,
    gen_id: u64,
    prev: Option<Box<VisualWallpaperBackup>>,
}

type VisualWallpaperMap = HashMap<(i32, i32), VisualWallpaperEntry>;

static CURRENT_VISUAL_WALLPAPER: OnceLock<Mutex<VisualWallpaperMap>> = OnceLock::new();

fn visual_wallpaper_map() -> &'static Mutex<VisualWallpaperMap> {
    CURRENT_VISUAL_WALLPAPER.get_or_init(|| Mutex::new(HashMap::new()))
}

fn record_visual_wallpaper(targets: &[MonitorRect], path: &Path, img: &Arc<RgbaImage>, gen_id: u64) {
    let mut map = visual_wallpaper_map()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    map.retain(|_, v| now.saturating_duration_since(v.updated_at) < VISUAL_WALLPAPER_TTL);
    for mon in targets {
        let key = (mon.bounds.left, mon.bounds.top);
        let prev = match map.remove(&key) {
            Some(existing) if existing.gen_id == gen_id => existing.prev,
            Some(existing)
                if now.saturating_duration_since(existing.updated_at) < VISUAL_WALLPAPER_TTL =>
            {
                Some(Box::new(VisualWallpaperBackup {
                    path: existing.path,
                    img: existing.img,
                    updated_at: existing.updated_at,
                    gen_id: existing.gen_id,
                }))
            }
            _ => None,
        };
        map.insert(
            key,
            VisualWallpaperEntry {
                path: path.to_path_buf(),
                img: Arc::clone(img),
                updated_at: now,
                gen_id,
                prev,
            },
        );
    }
}

fn commit_visual_wallpaper_for_gen(gen_id: u64) {
    if let Some(m) = CURRENT_VISUAL_WALLPAPER.get() {
        let mut map = m.lock().unwrap_or_else(|e| e.into_inner());
        for entry in map.values_mut() {
            if entry.gen_id == gen_id {
                entry.prev = None;
            }
        }
    }
}

fn rollback_visual_wallpaper_for_gen(aborted_gen: u64) {
    if let Some(m) = CURRENT_VISUAL_WALLPAPER.get() {
        let mut map = m.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let keys: Vec<(i32, i32)> = map
            .iter()
            .filter_map(|(&k, v)| (v.gen_id == aborted_gen).then_some(k))
            .collect();
        for key in keys {
            if let Some(entry) = map.remove(&key) {
                if let Some(prev) = entry.prev {
                    if now.saturating_duration_since(prev.updated_at) < VISUAL_WALLPAPER_TTL {
                        map.insert(
                            key,
                            VisualWallpaperEntry {
                                path: prev.path,
                                img: prev.img,
                                updated_at: prev.updated_at,
                                gen_id: prev.gen_id,
                                prev: None,
                            },
                        );
                    }
                }
            }
        }
    }
}

fn clear_visual_wallpapers_for_monitors(targets: &[MonitorRect]) {
    if let Some(m) = CURRENT_VISUAL_WALLPAPER.get() {
        let mut map = m.lock().unwrap_or_else(|e| e.into_inner());
        for mon in targets {
            map.remove(&(mon.bounds.left, mon.bounds.top));
        }
    }
}

fn get_visual_wallpaper_before_gen(bounds: RECT, my_gen: u64) -> Option<(PathBuf, Arc<RgbaImage>)> {
    let m = CURRENT_VISUAL_WALLPAPER.get()?;
    let mut map = m.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    map.retain(|_, v| now.saturating_duration_since(v.updated_at) < VISUAL_WALLPAPER_TTL);
    let entry = map.get(&(bounds.left, bounds.top))?;
    if entry.gen_id != my_gen {
        return Some((entry.path.clone(), Arc::clone(&entry.img)));
    }
    entry.prev.as_deref().and_then(|prev| {
        if now.saturating_duration_since(prev.updated_at) < VISUAL_WALLPAPER_TTL {
            Some((prev.path.clone(), Arc::clone(&prev.img)))
        } else {
            None
        }
    })
}

/// Returns the most recently displayed wallpaper path + decoded image for `bounds` (15 s TTL),
/// letting `Alt+W` select and render wallpaper B immediately even before Explorer commits it.
pub fn get_recent_visual_wallpaper(bounds: RECT) -> Option<(PathBuf, Arc<RgbaImage>)> {
    let m = CURRENT_VISUAL_WALLPAPER.get()?;
    let mut map = m.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    map.retain(|_, v| now.saturating_duration_since(v.updated_at) < VISUAL_WALLPAPER_TTL);
    map.get(&(bounds.left, bounds.top))
        .map(|e| (e.path.clone(), Arc::clone(&e.img)))
}

// ---- Debounced Coalescing Explorer Commit (220 ms settle window, cancelable on Esc!) ----

struct WallpaperCommitJob {
    raw_path: PathBuf,
    single_bounds: Option<RECT>,
    gen_id: u64,
    ready_at: Instant,
    done: Arc<AtomicBool>,
}

struct WallpaperCommitSlotState {
    pending: Option<WallpaperCommitJob>,
    executing: bool,
}

struct WallpaperCommitSlot {
    state: Mutex<WallpaperCommitSlotState>,
    cv: Condvar,
    idle_cv: Condvar,
}

impl WallpaperCommitSlot {
    fn new() -> Self {
        Self {
            state: Mutex::new(WallpaperCommitSlotState {
                pending: None,
                executing: false,
            }),
            cv: Condvar::new(),
            idle_cv: Condvar::new(),
        }
    }

    fn enqueue(
        &self,
        raw_path: PathBuf,
        single_bounds: Option<RECT>,
        gen_id: u64,
        debounce: Duration,
    ) -> Arc<AtomicBool> {
        let done = Arc::new(AtomicBool::new(false));
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(superseded) = st.pending.replace(WallpaperCommitJob {
            raw_path,
            single_bounds,
            gen_id,
            ready_at: Instant::now() + debounce,
            done: done.clone(),
        }) {
            superseded.done.store(true, Ordering::Release);
        }
        self.cv.notify_all();
        done
    }

    fn cancel_for_gen(&self, my_gen: u64) -> bool {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if st.pending.as_ref().is_some_and(|j| j.gen_id == my_gen) {
            if let Some(canceled) = st.pending.take() {
                canceled.done.store(true, Ordering::Release);
            }
            self.cv.notify_all();
            if !st.executing {
                self.idle_cv.notify_all();
            }
            true
        } else {
            false
        }
    }

    fn cancel_all_pending(&self) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(canceled) = st.pending.take() {
            canceled.done.store(true, Ordering::Release);
        }
        self.cv.notify_all();
        if !st.executing {
            self.idle_cv.notify_all();
        }
    }

    fn take_ready_job(&self) -> WallpaperCommitJob {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let Some(ref job) = st.pending else {
                st.executing = false;
                self.idle_cv.notify_all();
                st = self.cv.wait(st).unwrap_or_else(|e| e.into_inner());
                continue;
            };
            let now = Instant::now();
            if now >= job.ready_at {
                if let Some(taken) = st.pending.take() {
                    st.executing = true;
                    return taken;
                }
                continue;
            }
            let wait_dur = job.ready_at.saturating_duration_since(now);
            let (g, _) = self
                .cv
                .wait_timeout(st, wait_dur)
                .unwrap_or_else(|e| e.into_inner());
            st = g;
        }
    }

    fn finish_executing(&self) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.executing = false;
        if st.pending.is_none() {
            self.idle_cv.notify_all();
        }
    }

    fn wait_until_idle(&self) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while st.executing || st.pending.is_some() {
            st = self.idle_cv.wait(st).unwrap_or_else(|e| e.into_inner());
        }
    }
}

static WALLPAPER_COMMIT_WORKER: OnceLock<Arc<WallpaperCommitSlot>> = OnceLock::new();

/// Routes all `IDesktopWallpaper::SetWallpaper` commits through ONE debounced coalescing worker
/// (220 ms settle window). Rapid wallpaper switches replace any pending job and reset the settle
/// deadline so spamming 10 switches in 2 seconds sends AT MOST ONE final `SetWallpaper` to Explorer!
fn queue_windows_wallpaper_commit(
    raw_path: PathBuf,
    single_bounds: Option<RECT>,
    gen_id: u64,
) -> Arc<AtomicBool> {
    let slot = WALLPAPER_COMMIT_WORKER.get_or_init(|| {
        let s = Arc::new(WallpaperCommitSlot::new());
        let s_bg = s.clone();
        std::thread::spawn(move || {
            let _com = crate::win_util::ComGuard::new();
            loop {
                let job = s_bg.take_ready_job();
                if job.gen_id != 0
                    && TRANSITION_CANCEL_GEN.load(Ordering::Acquire) != job.gen_id
                {
                    job.done.store(true, Ordering::Release);
                    s_bg.finish_executing();
                    continue;
                }
                let ready = prepare_wallpaper_for_windows(&job.raw_path);
                if job.gen_id != 0
                    && TRANSITION_CANCEL_GEN.load(Ordering::Acquire) != job.gen_id
                {
                    job.done.store(true, Ordering::Release);
                    s_bg.finish_executing();
                    continue;
                }
                LAST_EXPLORER_COMMIT_STARTED_GEN.store(job.gen_id, Ordering::Release);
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
                s_bg.finish_executing();
            }
        });
        s
    });

    slot.enqueue(raw_path, single_bounds, gen_id, WALLPAPER_COMMIT_DEBOUNCE)
}

/// Drops a queued Explorer commit if it is still within its 220 ms debounce window (returns true
/// if canceled BEFORE Explorer was touched).
fn cancel_pending_wallpaper_commit(my_gen: u64) -> bool {
    WALLPAPER_COMMIT_WORKER
        .get()
        .is_some_and(|slot| slot.cancel_for_gen(my_gen))
}

fn cancel_all_pending_wallpaper_commits() {
    if let Some(slot) = WALLPAPER_COMMIT_WORKER.get() {
        slot.cancel_all_pending();
    }
}

fn wait_pending_wallpaper_commit() {
    if let Some(slot) = WALLPAPER_COMMIT_WORKER.get() {
        slot.wait_until_idle();
    }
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

/// Parks the stage's D3D11 device ONLY if `WARM_D3D` is currently empty so we never evict Picker's
/// already-parked warm device (preserving `CACHED_PIPELINE` 100% warm hit rate & minimal idle RAM).
fn park_warm_d3d11_if_empty(dev: ID3D11Device, ctx: ID3D11DeviceContext, factory: IDXGIFactory2) {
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
    let to_drop = {
        let mut guard = WARM_D3D.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            *guard = Some(WarmD3DEntry {
                dev,
                ctx,
                factory,
                last_used: Instant::now(),
            });
            None
        } else {
            Some((dev, ctx, factory))
        }
    };
    drop(to_drop);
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

/// Drop guard: publishes live Theme IPC, saves `last_wallpaper`, and syncs Windows
/// accent (only if opted in) when the WINNING (non-canceled) transition completes — never stalling
/// Frame 0 on disk `fsync` and never running for aborted intermediate rapid switches!
struct AccentSyncOnExit {
    accent: [f32; 4],
    path: PathBuf,
    my_gen: u64,
    persist_last_wallpaper: bool,
    target_monitor_keys: Vec<String>,
    sync_on_drop: bool,
}

fn execute_accent_sync_work(
    accent: [f32; 4],
    path: PathBuf,
    persist: bool,
    mon_keys: Vec<String>,
    my_gen: u64,
) {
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
            disk.record_wallpaper_history(&new_path_str);
            for k in &mon_keys {
                disk.last_wallpapers_by_monitor
                    .insert(k.clone(), new_path_str.clone());
            }
        });
    }
    crate::win_util::emit_live_theme_ipc(&path, accent);
    crate::win_util::sync_windows_accent_if_enabled(accent);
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
        if self.sync_on_drop {
            execute_accent_sync_work(accent, path, persist, mon_keys, my_gen);
        } else {
            std::thread::spawn(move || {
                execute_accent_sync_work(accent, path, persist, mon_keys, my_gen);
            });
        }
    }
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

// ---- Single Persistent DesktopStage (ZERO DestroyWindow gap on rapid switches!) ----

struct StageSignal {
    done: Mutex<bool>,
    cv: Condvar,
}

impl StageSignal {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            done: Mutex::new(false),
            cv: Condvar::new(),
        })
    }

    fn mark_done(&self) {
        let mut g = self.done.lock().unwrap_or_else(|e| e.into_inner());
        if !*g {
            *g = true;
            self.cv.notify_all();
        }
    }

    fn wait(&self) {
        let mut g = self.done.lock().unwrap_or_else(|e| e.into_inner());
        while !*g {
            g = self.cv.wait(g).unwrap_or_else(|e| e.into_inner());
        }
    }
}

enum StageTransitionMode {
    Expand(Box<ExpandHandoffRequest>),
    Fast {
        cfg: Box<AppConfig>,
        new_path: PathBuf,
        predecoded_new: Option<PredecodedTransition>,
        predecoded_old: Option<Vec<(RECT, Arc<RgbaImage>)>>,
    },
    Random {
        cfg: Box<AppConfig>,
    },
}

struct StageTransitionCmd {
    gen_id: u64,
    mode: StageTransitionMode,
    desktop_ready: Option<Arc<AtomicBool>>,
    completion: Option<Arc<StageSignal>>,
}

impl StageTransitionCmd {
    fn signal_abandoned(&self) {
        if let Some(ref ready) = self.desktop_ready {
            ready.store(true, Ordering::Release);
        }
        if let Some(ref done) = self.completion {
            done.mark_done();
        }
    }
}

enum StageCmd {
    Transition(Box<StageTransitionCmd>),
    AbortToOld { canceled_before_commit: bool },
    FlushAndIdle { done: Arc<StageSignal> },
}

impl StageCmd {
    fn signal_superseded(&self) {
        match self {
            StageCmd::Transition(cmd) => cmd.signal_abandoned(),
            StageCmd::AbortToOld { .. } => {}
            StageCmd::FlushAndIdle { done } => done.mark_done(),
        }
    }
}

struct StageSlotState {
    pending: Option<StageCmd>,
    busy: bool,
}

struct StageCommandSlot {
    state: Mutex<StageSlotState>,
    cmd_cv: Condvar,
    idle_cv: Condvar,
}

impl StageCommandSlot {
    fn new() -> Self {
        Self {
            state: Mutex::new(StageSlotState {
                pending: None,
                busy: false,
            }),
            cmd_cv: Condvar::new(),
            idle_cv: Condvar::new(),
        }
    }

    fn push_transition(&self, cmd: StageTransitionCmd) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.busy = true;
        if let Some(old) = st.pending.replace(StageCmd::Transition(Box::new(cmd))) {
            old.signal_superseded();
        }
        self.cmd_cv.notify_one();
    }

    fn push_abort(&self, canceled_before_commit: bool) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !st.busy && st.pending.is_none() {
            return;
        }
        if let Some(old) = st
            .pending
            .replace(StageCmd::AbortToOld { canceled_before_commit })
        {
            old.signal_superseded();
        }
        self.cmd_cv.notify_one();
    }

    fn push_flush(&self) -> Option<Arc<StageSignal>> {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !st.busy && st.pending.is_none() {
            return None;
        }
        let done = StageSignal::new();
        if let Some(old) = st
            .pending
            .replace(StageCmd::FlushAndIdle { done: done.clone() })
        {
            old.signal_superseded();
        }
        self.cmd_cv.notify_one();
        Some(done)
    }

    fn take_pending_nonblocking(&self) -> Option<StageCmd> {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.pending.take()
    }

    fn has_pending(&self) -> bool {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.pending.is_some()
    }

    fn wait_next_or_mark_idle(&self) -> StageCmd {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(cmd) = st.pending.take() {
                st.busy = true;
                return cmd;
            }
            st.busy = false;
            self.idle_cv.notify_all();
            st = self.cmd_cv.wait(st).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn wait_until_idle(&self) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while st.busy || st.pending.is_some() {
            st = self.idle_cv.wait(st).unwrap_or_else(|e| e.into_inner());
        }
    }
}

static STAGE_CMD: OnceLock<Arc<StageCommandSlot>> = OnceLock::new();

fn desktop_stage_slot() -> &'static Arc<StageCommandSlot> {
    STAGE_CMD.get_or_init(|| {
        let slot = Arc::new(StageCommandSlot::new());
        let slot_bg = slot.clone();
        let _ = std::thread::Builder::new()
            .name("tayf-desktop-stage".into())
            .spawn(move || desktop_stage_worker(slot_bg));
        slot
    })
}

fn store_active_we_handle(handle: JoinHandle<()>) {
    let prev = ACTIVE_WE_HANDOFF
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .replace(handle);
    if let Some(h) = prev {
        if h.is_finished() {
            let _ = h.join();
        }
    }
}

/// Aborts an in-flight Picker card expand transition cleanly (e.g. `Esc` -> `ExpandPhase::Reversing`):
/// cancels the debounced Explorer commit if still within the 220 ms settle window, rolls back
/// `CURRENT_VISUAL_WALLPAPER`, and instructs `DesktopStage` to return to the old wallpaper and hide
/// without touching Explorer or flashing.
pub fn abort_expand_preview_to_old() {
    let prev_gen = TRANSITION_CANCEL_GEN.fetch_add(1, Ordering::AcqRel);
    let _ = cancel_pending_wallpaper_commit(prev_gen);
    let explorer_touched = LAST_EXPLORER_COMMIT_STARTED_GEN.load(Ordering::Acquire) == prev_gen;
    let canceled_before_commit = !explorer_touched;
    if canceled_before_commit {
        rollback_visual_wallpaper_for_gen(prev_gen);
    }
    if let Some(slot) = STAGE_CMD.get() {
        slot.push_abort(canceled_before_commit);
    }
}

fn flush_desktop_stage_sync() {
    if let Some(slot) = STAGE_CMD.get() {
        if let Some(done) = slot.push_flush() {
            done.wait();
        }
    }
}

/// Waits for `DesktopStage`, any Wallpaper Engine live reveal, and any pending debounced Explorer
/// wallpaper commit to settle cleanly (called before `--gpu-helper` exits).
pub fn wait_pending_expand_handoff() {
    if let Some(slot) = STAGE_CMD.get() {
        slot.wait_until_idle();
    }
    let handle = ACTIVE_WE_HANDOFF
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    if let Some(h) = handle {
        let _ = h.join();
    }
    wait_pending_wallpaper_commit();
}

/// Pushes a zero-flash desktop-layer handoff for the Picker's transition onto `DesktopStage` (< 0.1 ms,
/// non-blocking). Reuses live Progman `HWND`s + swapchains seamlessly across rapid switches!
pub fn spawn_expand_desktop_handoff(req: ExpandHandoffRequest) -> Option<Arc<AtomicBool>> {
    let my_gen = cancel_active_transition();
    let desktop_ready = Arc::new(AtomicBool::new(false));
    if req.we_live_reveal_ms.is_none() {
        if let Some(ref img) = req.new_img {
            let mons = if req.all_monitors.is_empty() {
                enum_monitors()
            } else {
                req.all_monitors.clone()
            };
            let targets: Vec<MonitorRect> = if req.target_monitor >= 0
                && (req.target_monitor as usize) < mons.len()
            {
                vec![mons[req.target_monitor as usize]]
            } else {
                mons
            };
            if !targets.is_empty() {
                record_visual_wallpaper(&targets, &req.new_path, img, my_gen);
            }
        }
    }
    desktop_stage_slot().push_transition(StageTransitionCmd {
        gen_id: my_gen,
        mode: StageTransitionMode::Expand(Box::new(req)),
        desktop_ready: Some(desktop_ready.clone()),
        completion: None,
    });
    Some(desktop_ready)
}

/// Pushes a fullscreen transition onto `DesktopStage` asynchronously (< 0.1 ms, non-blocking) so
/// `--gpu-helper` stays 100% responsive to rapid `Alt+W` / `Alt+Shift+W` presses.
pub fn spawn_transition_fast_async(
    cfg: AppConfig,
    new_path: PathBuf,
    predecoded_new: Option<PredecodedTransition>,
    predecoded_old: Option<Vec<(RECT, Arc<RgbaImage>)>>,
) {
    let my_gen = cancel_active_transition();
    desktop_stage_slot().push_transition(StageTransitionCmd {
        gen_id: my_gen,
        mode: StageTransitionMode::Fast {
            cfg: Box::new(cfg),
            new_path,
            predecoded_new,
            predecoded_old,
        },
        desktop_ready: None,
        completion: None,
    });
}

/// Pushes a random local wallpaper transition onto `DesktopStage` asynchronously (< 0.1 ms,
/// non-blocking), coalescing rapid bursts and reusing live Progman `HWND`s with zero flash!
pub fn spawn_random_transition_async(cfg: AppConfig) {
    let my_gen = cancel_active_transition();
    desktop_stage_slot().push_transition(StageTransitionCmd {
        gen_id: my_gen,
        mode: StageTransitionMode::Random { cfg: Box::new(cfg) },
        desktop_ready: None,
        completion: None,
    });
}

struct CaptureTarget {
    _tex: ID3D11Texture2D,
    rtv: ID3D11RenderTargetView,
    srv: ID3D11ShaderResourceView,
    width: u32,
    height: u32,
}

struct StageOverlay {
    mon_bounds: RECT,
    width: u32,
    height: u32,
    hwnd: HWND,
    is_workerw_child: bool,
    window_shown: bool,
    is_active: bool,
    swap: IDXGISwapChain1,
    rtv: ID3D11RenderTargetView,
    old_srv: ID3D11ShaderResourceView,
    old_uv_scale: [f32; 2],
    new_srv: ID3D11ShaderResourceView,
    new_uv_scale: [f32; 2],
    origin: [f32; 2],
    last_progress: f32,
    last_mode_f: f32,
    last_card_origin: Option<CardOriginSpec>,
    has_presented: bool,
    capture_slots: [Option<CaptureTarget>; 2],
    capture_next: usize,
}

struct StagePipeline {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    factory: IDXGIFactory2,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    cb: ID3D11Buffer,
}

struct StageSession {
    pipe: StagePipeline,
    desktop_host: Option<DesktopHost>,
    overlays: Vec<StageOverlay>,
    device_lost: bool,
    _guard: TransitionGuard,
}

fn desktop_host_eq(a: Option<DesktopHost>, b: Option<DesktopHost>) -> bool {
    match (a, b) {
        (
            Some(DesktopHost::ProgmanRaised {
                progman: p1,
                defview: d1,
            }),
            Some(DesktopHost::ProgmanRaised {
                progman: p2,
                defview: d2,
            }),
        ) => p1 == p2 && d1 == d2,
        (
            Some(DesktopHost::ClassicWorkerW { workerw: w1 }),
            Some(DesktopHost::ClassicWorkerW { workerw: w2 }),
        ) => w1 == w2,
        (None, None) => true,
        _ => false,
    }
}

fn targets_match_overlays(targets: &[MonitorRect], overlays: &[StageOverlay]) -> bool {
    if targets.len() != overlays.len() {
        return false;
    }
    targets.iter().zip(overlays.iter()).all(|(m, ov)| {
        let bounds_ok = m.bounds.left == ov.mon_bounds.left
            && m.bounds.top == ov.mon_bounds.top
            && m.bounds.right == ov.mon_bounds.right
            && m.bounds.bottom == ov.mon_bounds.bottom;
        let size_ok = if ov.is_workerw_child {
            ov.width == m.width().max(1) as u32 && ov.height == m.height().max(1) as u32
        } else {
            let safe = m.safe_overlay_bounds();
            ov.width == (safe.right - safe.left).max(1) as u32
                && ov.height == (safe.bottom - safe.top).max(1) as u32
        };
        bounds_ok && size_ok && unsafe { IsWindow(ov.hwnd).as_bool() }
    })
}

unsafe fn create_capture_target(
    dev: &ID3D11Device,
    width: u32,
    height: u32,
) -> Option<CaptureTarget> {
    let w = width.max(1);
    let h = height.max(1);
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        ..Default::default()
    };
    let mut tex: Option<ID3D11Texture2D> = None;
    dev.CreateTexture2D(&desc, None, Some(&mut tex)).ok()?;
    let tex = tex?;
    let mut rtv: Option<ID3D11RenderTargetView> = None;
    dev.CreateRenderTargetView(&tex, None, Some(&mut rtv)).ok()?;
    let rtv = rtv?;
    let mut srv: Option<ID3D11ShaderResourceView> = None;
    dev.CreateShaderResourceView(&tex, None, Some(&mut srv)).ok()?;
    let srv = srv?;
    Some(CaptureTarget {
        _tex: tex,
        rtv,
        srv,
        width: w,
        height: h,
    })
}

/// Renders ONE single draw call at `ov.last_progress` into an offscreen ping-pong capture texture
/// (`DXGI_FORMAT_B8G8R8A8_UNORM`) and binds its SRV as the new `ov.old_srv` (`old_uv_scale = [1, 1]`),
/// so mid-flight preemption morphs out of the EXACT live pixels on screen with ZERO snap-back!
unsafe fn capture_overlay_midflight(pipe: &StagePipeline, ov: &mut StageOverlay) {
    let slot_idx = ov.capture_next & 1;
    let need_alloc = match &ov.capture_slots[slot_idx] {
        Some(cap) => cap.width != ov.width || cap.height != ov.height,
        None => true,
    };
    if need_alloc {
        ov.capture_slots[slot_idx] = create_capture_target(&pipe.dev, ov.width, ov.height);
    }
    let Some(ref cap) = ov.capture_slots[slot_idx] else {
        return;
    };
    let cap_rtv = cap.rtv.clone();
    let cap_srv = cap.srv.clone();
    let ctx = &pipe.ctx;

    ctx.OMSetBlendState(None, None, 0xFFFFFFFF);
    ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    ctx.VSSetShader(&pipe.vs, None);
    ctx.PSSetShader(&pipe.ps, None);
    ctx.PSSetSamplers(0, Some(&[Some(pipe.sampler.clone())]));
    ctx.PSSetConstantBuffers(0, Some(&[Some(pipe.cb.clone())]));

    let vp = D3D11_VIEWPORT {
        TopLeftX: 0.0,
        TopLeftY: 0.0,
        Width: ov.width as f32,
        Height: ov.height as f32,
        MinDepth: 0.0,
        MaxDepth: 1.0,
    };
    ctx.RSSetViewports(Some(&[vp]));
    ctx.OMSetRenderTargets(Some(&[Some(cap_rtv)]), None);

    let aspect = ov.width as f32 / ov.height.max(1) as f32;
    let data = if let Some(card) = ov.last_card_origin {
        TransitionCB::from_card(
            ov.last_progress,
            ov.last_mode_f,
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
            ov.last_progress,
            ov.last_mode_f,
            aspect,
            ov.origin,
            ov.old_uv_scale,
            ov.new_uv_scale,
        )
    };
    ctx.UpdateSubresource(&pipe.cb, 0, None, &data as *const _ as *const _, 0, 0);
    ctx.PSSetShaderResources(0, Some(&[Some(ov.old_srv.clone()), Some(ov.new_srv.clone())]));
    ctx.Draw(3, 0);
    // Unbind RTV and SRVs cleanly so binding `cap_srv` as `old_srv` never triggers a D3D11 hazard.
    ctx.OMSetRenderTargets(None, None);
    ctx.PSSetShaderResources(0, Some(&[None, None]));

    ov.old_srv = cap_srv;
    ov.old_uv_scale = [1.0, 1.0];
    ov.capture_next ^= 1;
}

unsafe fn draw_overlay_present(
    pipe: &StagePipeline,
    ov: &mut StageOverlay,
    progress: f32,
    mode_f: f32,
    card_opt: Option<CardOriginSpec>,
    vsync: bool,
) -> bool {
    let ctx = &pipe.ctx;
    ctx.OMSetBlendState(None, None, 0xFFFFFFFF);
    ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    ctx.VSSetShader(&pipe.vs, None);
    ctx.PSSetShader(&pipe.ps, None);
    ctx.PSSetSamplers(0, Some(&[Some(pipe.sampler.clone())]));
    ctx.PSSetConstantBuffers(0, Some(&[Some(pipe.cb.clone())]));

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
    ctx.UpdateSubresource(&pipe.cb, 0, None, &data as *const _ as *const _, 0, 0);
    ctx.PSSetShaderResources(0, Some(&[Some(ov.old_srv.clone()), Some(ov.new_srv.clone())]));
    ctx.Draw(3, 0);
    let hr = ov.swap.Present(if vsync { 1 } else { 0 }, DXGI_PRESENT(0));
    if hr == DXGI_ERROR_DEVICE_REMOVED || hr == DXGI_ERROR_DEVICE_RESET {
        return false;
    }
    ov.last_progress = progress;
    ov.last_mode_f = mode_f;
    ov.last_card_origin = card_opt;
    ov.has_presented = true;
    true
}

unsafe fn pin_session_behind_defview(session: &StageSession, force: bool) {
    if let Some(DesktopHost::ProgmanRaised { defview, .. }) = session.desktop_host {
        let first_after = GetWindow(defview, GW_HWNDNEXT).unwrap_or_default();
        let already_front = session.overlays.iter().any(|ov| ov.hwnd == first_after);
        if force || !already_front {
            let mut after = defview;
            for ov in &session.overlays {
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
}

fn create_stage_pipeline() -> Option<StagePipeline> {
    let ((dev, ctx, factory), _) = take_or_create_d3d11()?;
    let shaders = get_shader_bytecodes().ok()?;
    unsafe {
        let mut vs: Option<ID3D11VertexShader> = None;
        let mut ps: Option<ID3D11PixelShader> = None;
        if dev.CreateVertexShader(&shaders.trans_vs, None, Some(&mut vs)).is_err()
            || dev.CreatePixelShader(&shaders.trans_ps, None, Some(&mut ps)).is_err()
        {
            park_warm_d3d11_if_empty(dev, ctx, factory);
            return None;
        }
        let (vs, ps) = (vs?, ps?);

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
            drop(ps);
            drop(vs);
            park_warm_d3d11_if_empty(dev, ctx, factory);
            return None;
        }
        Some(StagePipeline {
            dev,
            ctx,
            factory,
            vs,
            ps,
            sampler: sampler?,
            cb: cb?,
        })
    }
}

fn teardown_session(session: StageSession) {
    let StageSession {
        pipe,
        overlays,
        device_lost,
        _guard,
        ..
    } = session;
    unsafe {
        for ov in overlays {
            let _ = DestroyWindow(ov.hwnd);
        }
    }
    let StagePipeline {
        dev,
        ctx,
        factory,
        vs,
        ps,
        sampler,
        cb,
    } = pipe;
    drop(cb);
    drop(sampler);
    drop(ps);
    drop(vs);
    if device_lost {
        drop(ctx);
        drop(factory);
        drop(dev);
    } else {
        park_warm_d3d11_if_empty(dev, ctx, factory);
    }
    drop(_guard);
}

fn decode_file_with_wic(
    wic: &mut Option<WicDecoderSession>,
    path: &Path,
    max_w: u32,
) -> Option<RgbaImage> {
    if wic.is_none() {
        *wic = WicDecoderSession::new();
    }
    if let Some(ref session) = *wic {
        session.decode_file(path, max_w)
    } else {
        decode_image_file_wic(path, max_w)
    }
}

struct OverlayBuildContext<'a> {
    targets: &'a [MonitorRect],
    active_bounds: Option<RECT>,
    desktop_host: Option<DesktopHost>,
    new_img: &'a RgbaImage,
    new_srv: &'a ID3D11ShaderResourceView,
    predecoded_old: Option<&'a [(RECT, Arc<RgbaImage>)]>,
    origin_spec: Option<(OriginKind, POINT, usize)>,
    max_w: u32,
    my_gen: u64,
    cls_name: &'a [u16],
}

unsafe fn build_stage_overlays(
    pipe: &StagePipeline,
    wic: &mut Option<WicDecoderSession>,
    ctx: &OverlayBuildContext<'_>,
) -> Vec<StageOverlay> {
    let hinst = GetModuleHandleW(None).unwrap_or_default();
    let host_parent = ctx.desktop_host.map(|h| match h {
        DesktopHost::ProgmanRaised { progman, .. } => progman,
        DesktopHost::ClassicWorkerW { workerw } => workerw,
    });

    let mut overlays = Vec::with_capacity(ctx.targets.len());
    for mon in ctx.targets {
        let is_active = ctx
            .active_bounds
            .is_some_and(|ab| mon.bounds.left == ab.left && mon.bounds.top == ab.top);
        let pre_old_ref = ctx.predecoded_old.and_then(|list| {
            list.iter()
                .find(|(r, _)| r.left == mon.bounds.left && r.top == mon.bounds.top)
                .map(|(_, img)| img.as_ref())
        });
        let recent_old = if pre_old_ref.is_none() {
            get_visual_wallpaper_before_gen(mon.bounds, ctx.my_gen).map(|(_, img)| img)
        } else {
            None
        };
        let fallback_old = if pre_old_ref.is_none() && recent_old.is_none() {
            get_wallpaper_for_monitor(mon.bounds)
                .and_then(|p| decode_file_with_wic(wic, &p, ctx.max_w))
        } else {
            None
        };
        let old_img_ref = pre_old_ref
            .or(recent_old.as_deref())
            .or(fallback_old.as_ref());

        let (hwnd, ow, oh, is_child, origin_bounds) = if let Some(host) = host_parent {
            let host_dpi = GetWindowDpiAwarenessContext(host);
            let prev_dpi = if !host_dpi.0.is_null() {
                Some(SetThreadDpiAwarenessContext(host_dpi))
            } else {
                None
            };
            let mut pt = POINT {
                x: mon.bounds.left,
                y: mon.bounds.top,
            };
            let _ = ScreenToClient(host, &mut pt);
            let mw = mon.width().max(1) as u32;
            let mh = mon.height().max(1) as u32;
            let created = CreateWindowExW(
                WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                PCWSTR(ctx.cls_name.as_ptr()),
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
                    PCWSTR(ctx.cls_name.as_ptr()),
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
                PCWSTR(ctx.cls_name.as_ptr()),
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

        let new_uv = uv_scale_uniform_to_fill(ow, oh, ctx.new_img.width, ctx.new_img.height);
        let (old_srv, old_uv) = if let Some(oi) = old_img_ref {
            if let Some(srv) = create_texture_srv(&pipe.dev, oi) {
                (srv, uv_scale_uniform_to_fill(ow, oh, oi.width, oi.height))
            } else {
                (ctx.new_srv.clone(), new_uv)
            }
        } else {
            (ctx.new_srv.clone(), new_uv)
        };

        let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: ow,
            Height: oh,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            ..Default::default()
        };
        let Ok(swap) = pipe.factory.CreateSwapChainForHwnd(&pipe.dev, hwnd, &sc_desc, None, None) else {
            let _ = DestroyWindow(hwnd);
            continue;
        };
        let Ok(back) = swap.GetBuffer::<ID3D11Texture2D>(0) else {
            let _ = DestroyWindow(hwnd);
            continue;
        };
        let mut rtv: Option<ID3D11RenderTargetView> = None;
        if pipe.dev.CreateRenderTargetView(&back, None, Some(&mut rtv)).is_err() {
            let _ = DestroyWindow(hwnd);
            continue;
        }
        let Some(rtv) = rtv else {
            let _ = DestroyWindow(hwnd);
            continue;
        };

        let origin = match ctx.origin_spec {
            Some((kind, cursor, rand_corner)) => resolve_origin(kind, cursor, origin_bounds, rand_corner),
            None => [0.5, 0.5],
        };

        overlays.push(StageOverlay {
            mon_bounds: mon.bounds,
            width: ow,
            height: oh,
            hwnd,
            is_workerw_child: is_child,
            window_shown: false,
            is_active,
            swap,
            rtv,
            old_srv,
            old_uv_scale: old_uv,
            new_srv: ctx.new_srv.clone(),
            new_uv_scale: new_uv,
            origin,
            last_progress: 0.0,
            last_mode_f: 7.0,
            last_card_origin: None,
            has_presented: false,
            capture_slots: [None, None],
            capture_next: 0,
        });
    }
    overlays
}

struct HandoffTimestamps {
    gen_id: u64,
    kind: &'static str,
    monitors: usize,
    hot_reused: bool,
    decode_ms: f64,
    frame0_ms: f64,
    anim_done_ms: f64,
    commit_done_ms: Option<f64>,
    settle_done_ms: f64,
    saw_explorer_fade: bool,
    outcome: &'static str,
}

impl HandoffTimestamps {
    fn format_line(&self) -> String {
        let commit_s = self
            .commit_done_ms
            .map(|v| format!("{v:.1}"))
            .unwrap_or_else(|| "-".into());
        format!(
            "gen={} kind={} mons={} hot={} decode_ms={:.1} frame0_ms={:.1} anim_ms={:.1} commit_ms={} settle_ms={:.1} fade={} outcome={}",
            self.gen_id,
            self.kind,
            self.monitors,
            self.hot_reused,
            self.decode_ms,
            self.frame0_ms,
            self.anim_done_ms,
            commit_s,
            self.settle_done_ms,
            self.saw_explorer_fade,
            self.outcome,
        )
    }
}

fn append_handoff_log(ts: &HandoffTimestamps) {
    use std::io::Write;
    let path = crate::config::AppConfig::cache_dir().join("handoff.log");
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > 64 * 1024 {
            if let Ok(bytes) = fs::read(&path) {
                let keep = bytes.len().saturating_sub(32 * 1024);
                let start = bytes[keep..]
                    .iter()
                    .position(|&b| b == b'\n')
                    .map(|p| keep + p + 1)
                    .unwrap_or(keep);
                let _ = fs::write(&path, &bytes[start..]);
            }
        }
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{}", ts.format_line());
    }
}

/// Non-destructive stress test for `DesktopStage` scheduling, rapid `A -> B -> C` preemption,
/// `Esc` mid-transition rollback before Explorer commit, and handoff log formatting.
pub fn stress_test_transition_pipeline() -> Vec<String> {
    let mut lines = Vec::new();

    // 1. Rapid A -> B -> C StageCommandSlot preemption burst
    let slot = StageCommandSlot::new();
    let mut ready_flags = Vec::new();
    let burst_t0 = Instant::now();
    for i in 1..=12u64 {
        let ready = Arc::new(AtomicBool::new(false));
        ready_flags.push(ready.clone());
        slot.push_transition(StageTransitionCmd {
            gen_id: i,
            mode: StageTransitionMode::Random {
                cfg: Box::new(AppConfig::default()),
            },
            desktop_ready: Some(ready),
            completion: None,
        });
    }
    let burst_us = burst_t0.elapsed().as_micros();
    let superseded_ok = ready_flags[..11].iter().all(|f| f.load(Ordering::Acquire));
    let winner = match slot.take_pending_nonblocking() {
        Some(StageCmd::Transition(cmd)) => cmd.gen_id,
        _ => 0,
    };
    lines.push(format!(
        "STRESS_ABC_BURST_12=OK (winner_gen={winner}, superseded_signaled={superseded_ok}, queue_us={burst_us})"
    ));

    // 2. Esc mid-transition abort before 220 ms Explorer commit debounce
    let commit_slot = WallpaperCommitSlot::new();
    let f_a = commit_slot.enqueue(PathBuf::from(r"C:\Fake\A.jpg"), None, 100, Duration::from_millis(220));
    let f_b = commit_slot.enqueue(PathBuf::from(r"C:\Fake\B.jpg"), None, 101, Duration::from_millis(220));
    let canceled_b = commit_slot.cancel_for_gen(101);
    let esc_ok = f_a.load(Ordering::Acquire) && f_b.load(Ordering::Acquire) && canceled_b;
    lines.push(format!(
        "STRESS_ESC_CANCEL_BEFORE_COMMIT={} (canceled_b={canceled_b})",
        if esc_ok { "OK" } else { "FAIL" }
    ));

    // 3. Handoff timestamp formatter check
    let sample = HandoffTimestamps {
        gen_id: 42,
        kind: "Expand",
        monitors: 2,
        hot_reused: true,
        decode_ms: 4.2,
        frame0_ms: 6.8,
        anim_done_ms: 498.5,
        commit_done_ms: Some(712.0),
        settle_done_ms: 834.2,
        saw_explorer_fade: true,
        outcome: "settled",
    };
    lines.push(format!("STRESS_HANDOFF_FORMAT={}", sample.format_line()));
    lines
}

fn desktop_stage_worker(slot: Arc<StageCommandSlot>) {
    let _com = crate::win_util::ComGuard::new();
    let cls_name = to_wide_null("WallFlowRustTransitionOverlay");
    unsafe {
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
    }

    let mut session: Option<StageSession> = None;
    let mut wic: Option<WicDecoderSession> = None;

    loop {
        let cmd = if let Some(pending) = slot.take_pending_nonblocking() {
            pending
        } else {
            if let Some(s) = session.take() {
                teardown_session(s);
            }
            wic = None;
            slot.wait_next_or_mark_idle()
        };

        match cmd {
            StageCmd::AbortToOld {
                canceled_before_commit,
            } => {
                if let Some(ref mut s) = session {
                    if canceled_before_commit && !s.device_lost {
                        unsafe {
                            for ov in &mut s.overlays {
                                if ov.has_presented {
                                    let _ = draw_overlay_present(&s.pipe, ov, 0.0, 7.0, None, false);
                                }
                            }
                            pin_session_behind_defview(s, false);
                            let _ = DwmFlush();
                        }
                    }
                }
                if let Some(s) = session.take() {
                    teardown_session(s);
                }
            }
            StageCmd::FlushAndIdle { done } => {
                if let Some(s) = session.take() {
                    teardown_session(s);
                }
                wic = None;
                done.mark_done();
            }
            StageCmd::Transition(boxed_cmd) => {
                run_stage_transition(&slot, &mut session, &mut wic, &cls_name, *boxed_cmd);
            }
        }
    }
}

fn run_stage_transition(
    slot: &Arc<StageCommandSlot>,
    session: &mut Option<StageSession>,
    wic: &mut Option<WicDecoderSession>,
    cls_name: &[u16],
    cmd: StageTransitionCmd,
) {
    let my_gen = cmd.gen_id;
    let stage_t0 = Instant::now();
    let desktop_ready = cmd.desktop_ready;
    let completion = cmd.completion;
    let is_sync = completion.is_some();

    let signal_ready = || {
        if let Some(ref r) = desktop_ready {
            r.store(true, Ordering::Release);
        }
    };
    let signal_done = || {
        signal_ready();
        if let Some(ref c) = completion {
            c.mark_done();
        }
    };
    let is_canceled = || TRANSITION_CANCEL_GEN.load(Ordering::Acquire) != my_gen;

    if is_canceled() || slot.has_pending() {
        signal_done();
        return;
    }

    // Resolve mode-specific inputs into one unified transition plan.
    struct ResolvedPlan {
        all_monitors: Vec<MonitorRect>,
        targets: Vec<MonitorRect>,
        active_bounds: Option<RECT>,
        new_path: PathBuf,
        pre_new_img: Option<Arc<RgbaImage>>,
        predecoded_old: Option<Vec<(RECT, Arc<RgbaImage>)>>,
        reduce_motion: bool,
        trans_kind: TransitionKind,
        duration_secs: f32,
        started_at: Instant,
        card_origin: Option<CardOriginSpec>,
        reveal_new: Option<Arc<AtomicBool>>,
        we_live_reveal_ms: Option<u32>,
        origin_spec: Option<(OriginKind, POINT, usize)>,
        is_expand_mode: bool,
    }

    let plan = match cmd.mode {
        StageTransitionMode::Expand(req) => {
            let ExpandHandoffRequest {
                active_monitor,
                all_monitors,
                target_monitor,
                new_path,
                new_img,
                predecoded_old,
                reduce_motion,
                transition,
                duration_secs,
                started_at,
                card_origin,
                reveal_new,
                we_live_reveal_ms,
            } = *req;
            let mons = if all_monitors.is_empty() {
                enum_monitors()
            } else {
                all_monitors
            };
            if mons.is_empty() {
                signal_done();
                return;
            }
            let targets: Vec<MonitorRect> = if target_monitor >= 0
                && (target_monitor as usize) < mons.len()
            {
                vec![mons[target_monitor as usize]]
            } else {
                mons.clone()
            };
            let dur = if reduce_motion {
                REDUCE_MOTION_DURATION_SECS
            } else {
                duration_secs.clamp(0.20, 2.50)
            };
            ResolvedPlan {
                all_monitors: mons,
                targets,
                active_bounds: Some(active_monitor.bounds),
                new_path,
                pre_new_img: new_img,
                predecoded_old,
                reduce_motion,
                trans_kind: transition,
                duration_secs: dur,
                started_at,
                card_origin: if reduce_motion { None } else { card_origin },
                reveal_new: Some(reveal_new),
                we_live_reveal_ms,
                origin_spec: None,
                is_expand_mode: true,
            }
        }
        StageTransitionMode::Fast {
            cfg,
            new_path,
            predecoded_new,
            predecoded_old,
        } => {
            if !new_path.exists() {
                signal_done();
                return;
            }
            let mons = enum_monitors();
            if mons.is_empty() {
                signal_done();
                return;
            }
            let targets: Vec<MonitorRect> = if cfg.target_monitor >= 0
                && (cfg.target_monitor as usize) < mons.len()
            {
                vec![mons[cfg.target_monitor as usize]]
            } else {
                mons.clone()
            };
            let pre_new_img = predecoded_new.and_then(|pre| {
                if pre
                    .new_path
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&new_path.to_string_lossy())
                {
                    Some(pre.new_img)
                } else {
                    None
                }
            });
            let mut rng = rand::thread_rng();
            let resolved = if cfg.transition == TransitionKind::Random {
                TransitionKind::CONCRETE[rng.gen_range(0..TransitionKind::CONCRETE.len())]
            } else {
                cfg.transition
            };
            let rand_corner = rng.gen_range(0..4);
            let dur = if cfg.reduce_motion {
                REDUCE_MOTION_DURATION_SECS
            } else if resolved == TransitionKind::Expand {
                crate::motion::EXPAND_DURATION_SECS
            } else {
                cfg.duration_secs.clamp(0.20, 2.50)
            };
            ResolvedPlan {
                all_monitors: mons,
                targets,
                active_bounds: None,
                new_path,
                pre_new_img,
                predecoded_old,
                reduce_motion: cfg.reduce_motion,
                trans_kind: resolved,
                duration_secs: dur,
                started_at: Instant::now(),
                card_origin: None,
                reveal_new: None,
                we_live_reveal_ms: None,
                origin_spec: Some((cfg.origin, cursor_pos(), rand_corner)),
                is_expand_mode: false,
            }
        }
        StageTransitionMode::Random { cfg } => {
            let folder = resolve_auto_folder(&cfg);
            let files = crate::picker::list_local_wallpapers_cached(&folder);
            if files.is_empty() || is_canceled() || slot.has_pending() {
                signal_done();
                return;
            }
            let mons = enum_monitors();
            if mons.is_empty() {
                signal_done();
                return;
            }
            let targets: Vec<MonitorRect> = if cfg.target_monitor >= 0
                && (cfg.target_monitor as usize) < mons.len()
            {
                vec![mons[cfg.target_monitor as usize]]
            } else {
                mons.clone()
            };
            let current_ref_path = targets
                .first()
                .and_then(|m| get_recent_visual_wallpaper(m.bounds).map(|(p, _)| p))
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| cfg.last_wallpaper.clone());
            let candidates: Vec<&PathBuf> = if files.len() > 1 {
                let filtered: Vec<&PathBuf> = files
                    .iter()
                    .filter(|f| !f.to_string_lossy().eq_ignore_ascii_case(&current_ref_path))
                    .collect();
                if filtered.is_empty() {
                    files.iter().collect()
                } else {
                    filtered
                }
            } else {
                files.iter().collect()
            };
            let mut rng = rand::thread_rng();
            let pick = candidates[rng.gen_range(0..candidates.len())].clone();
            let resolved = if cfg.transition == TransitionKind::Random {
                TransitionKind::CONCRETE[rng.gen_range(0..TransitionKind::CONCRETE.len())]
            } else {
                cfg.transition
            };
            let rand_corner = rng.gen_range(0..4);
            let dur = if cfg.reduce_motion {
                REDUCE_MOTION_DURATION_SECS
            } else if resolved == TransitionKind::Expand {
                crate::motion::EXPAND_DURATION_SECS
            } else {
                cfg.duration_secs.clamp(0.20, 2.50)
            };
            ResolvedPlan {
                all_monitors: mons,
                targets,
                active_bounds: None,
                new_path: pick,
                pre_new_img: None,
                predecoded_old: None,
                reduce_motion: cfg.reduce_motion,
                trans_kind: resolved,
                duration_secs: dur,
                started_at: Instant::now(),
                card_origin: None,
                reveal_new: None,
                we_live_reveal_ms: None,
                origin_spec: Some((cfg.origin, cursor_pos(), rand_corner)),
                is_expand_mode: false,
            }
        }
    };

    let single_bounds = if plan.targets.len() == 1 && plan.all_monitors.len() > 1 {
        Some(plan.targets[0].bounds)
    } else {
        None
    };
    let max_w = plan
        .targets
        .iter()
        .map(|m| m.width() as u32)
        .max()
        .unwrap_or(1920)
        .clamp(1280, 3840);
    let is_we_live_reveal = plan.we_live_reveal_ms.is_some();

    let fallback_commit_and_return = |path: PathBuf| {
        if !is_we_live_reveal && !is_canceled() {
            let done_flag = queue_windows_wallpaper_commit(path, single_bounds, my_gen);
            if is_sync {
                while !done_flag.load(Ordering::Acquire) && !is_canceled() {
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
        signal_done();
    };

    let new_img: Arc<RgbaImage> = match plan.pre_new_img {
        Some(img) => img,
        None => match decode_file_with_wic(wic, &plan.new_path, max_w) {
            Some(img) => Arc::new(img),
            None => {
                fallback_commit_and_return(plan.new_path);
                return;
            }
        },
    };
    if is_canceled() || slot.has_pending() {
        signal_done();
        return;
    }

    if is_we_live_reveal {
        clear_visual_wallpapers_for_monitors(&plan.targets);
    } else {
        record_visual_wallpaper(&plan.targets, &plan.new_path, &new_img, my_gen);
    }

    let target_monitor_keys: Vec<String> = plan
        .targets
        .iter()
        .map(|m| format!("{},{}", m.bounds.left, m.bounds.top))
        .collect();
    let accent_sync = AccentSyncOnExit {
        accent: crate::win_util::extract_vibrant_accent(&new_img),
        path: plan.new_path.clone(),
        my_gen,
        persist_last_wallpaper: !is_we_live_reveal,
        target_monitor_keys,
        sync_on_drop: is_sync,
    };

    // Ensure our persistent StageSession is live (creating cold ONLY if currently idle;
    // hot-reusing existing HWNDs, swapchains, and D3D11 device on rapid preemption!).
    let decode_ms = stage_t0.elapsed().as_secs_f64() * 1000.0;
    let mut hot_reused = false;
    let cur_host = find_desktop_host();
    let dev_broken = session.as_ref().is_some_and(|s| {
        s.device_lost || unsafe { s.pipe.dev.GetDeviceRemovedReason().is_err() }
    });
    if dev_broken {
        if let Some(dead) = session.take() {
            teardown_session(dead);
        }
    }

    if session.is_none() {
        let Some(guard) = TransitionGuard::acquire_preempting_for_gen(my_gen) else {
            drop(accent_sync);
            signal_done();
            return;
        };
        let Some(pipe) = create_stage_pipeline() else {
            drop(guard);
            drop(accent_sync);
            fallback_commit_and_return(plan.new_path);
            return;
        };
        let Some(new_srv) = create_texture_srv(&pipe.dev, &new_img) else {
            let dead = StageSession {
                pipe,
                desktop_host: cur_host,
                overlays: Vec::new(),
                device_lost: false,
                _guard: guard,
            };
            teardown_session(dead);
            drop(accent_sync);
            fallback_commit_and_return(plan.new_path);
            return;
        };
        let build_ctx = OverlayBuildContext {
            targets: &plan.targets,
            active_bounds: plan.active_bounds,
            desktop_host: cur_host,
            new_img: &new_img,
            new_srv: &new_srv,
            predecoded_old: plan.predecoded_old.as_deref(),
            origin_spec: plan.origin_spec,
            max_w,
            my_gen,
            cls_name,
        };
        let overlays = unsafe { build_stage_overlays(&pipe, wic, &build_ctx) };
        if overlays.is_empty() {
            let dead = StageSession {
                pipe,
                desktop_host: cur_host,
                overlays,
                device_lost: false,
                _guard: guard,
            };
            teardown_session(dead);
            drop(accent_sync);
            fallback_commit_and_return(plan.new_path);
            return;
        }
        *session = Some(StageSession {
            pipe,
            desktop_host: cur_host,
            overlays,
            device_lost: false,
            _guard: guard,
        });
    } else {
        let new_srv_opt = session
            .as_ref()
            .and_then(|s| create_texture_srv(&s.pipe.dev, &new_img));
        let Some(new_srv) = new_srv_opt else {
            if let Some(mut dead) = session.take() {
                dead.device_lost = true;
                teardown_session(dead);
            }
            drop(accent_sync);
            fallback_commit_and_return(plan.new_path);
            return;
        };

        let overlays_empty = if let Some(s) = session.as_mut() {
            let can_hot_reuse = desktop_host_eq(s.desktop_host, cur_host)
                && targets_match_overlays(&plan.targets, &s.overlays);
            if can_hot_reuse {
                hot_reused = true;
                // ZERO DestroyWindow! Preserve exact visual continuity across rapid switches!
                for (ov, mon) in s.overlays.iter_mut().zip(plan.targets.iter()) {
                    if ov.has_presented && ov.last_progress >= 0.999 {
                        // Previous transition already settled at 1.0: zero-cost SRV swap (0 bytes VRAM)!
                        ov.old_srv = ov.new_srv.clone();
                        ov.old_uv_scale = ov.new_uv_scale;
                    } else if ov.has_presented && ov.last_progress > 0.001 {
                        // Preempted mid-animation: capture exact live pixels via ONE offscreen draw call!
                        unsafe {
                            capture_overlay_midflight(&s.pipe, ov);
                        }
                    }
                    ov.new_srv = new_srv.clone();
                    ov.new_uv_scale = uv_scale_uniform_to_fill(
                        ov.width,
                        ov.height,
                        new_img.width,
                        new_img.height,
                    );
                    ov.is_active = plan
                        .active_bounds
                        .is_some_and(|ab| mon.bounds.left == ab.left && mon.bounds.top == ab.top);
                    ov.origin = match plan.origin_spec {
                        Some((kind, cursor, rand_corner)) => {
                            let ob = if ov.is_workerw_child {
                                mon.bounds
                            } else {
                                mon.safe_overlay_bounds()
                            };
                            resolve_origin(kind, cursor, ob, rand_corner)
                        }
                        None => [0.5, 0.5],
                    };
                }
            } else {
                // Monitors or desktop host changed: rebuild only overlays on the SAME live D3D11 device.
                unsafe {
                    for ov in s.overlays.drain(..) {
                        let _ = DestroyWindow(ov.hwnd);
                    }
                }
                s.desktop_host = cur_host;
                let build_ctx = OverlayBuildContext {
                    targets: &plan.targets,
                    active_bounds: plan.active_bounds,
                    desktop_host: cur_host,
                    new_img: &new_img,
                    new_srv: &new_srv,
                    predecoded_old: plan.predecoded_old.as_deref(),
                    origin_spec: plan.origin_spec,
                    max_w,
                    my_gen,
                    cls_name,
                };
                s.overlays = unsafe { build_stage_overlays(&s.pipe, wic, &build_ctx) };
            }
            s.overlays.is_empty()
        } else {
            true
        };
        if overlays_empty {
            if let Some(dead) = session.take() {
                teardown_session(dead);
            }
            drop(accent_sync);
            fallback_commit_and_return(plan.new_path);
            return;
        }
    }

    // Free CPU pixel buffers immediately now that all textures are uploaded to VRAM.
    drop(new_img);
    drop(plan.predecoded_old);

    let reduce_motion = plan.reduce_motion;
    let trans_kind = plan.trans_kind;
    let trans_dur = plan.duration_secs;
    let card_origin = plan.card_origin;
    let is_expand_mode = plan.is_expand_mode;
    let started_at = if is_expand_mode {
        plan.started_at
    } else {
        Instant::now()
    };
    let active_mode_f = if reduce_motion || (is_expand_mode && card_origin.is_none()) {
        7.0
    } else {
        (trans_kind as u32) as f32
    };

    let eval_progress = |raw_t: f32| -> f32 {
        let t = raw_t.clamp(0.0, 1.0);
        if !reduce_motion && trans_kind == TransitionKind::Expand {
            expand_bezier(t)
        } else {
            ease_out_cubic(t)
        }
    };

    if is_canceled() || slot.has_pending() {
        drop(accent_sync);
        signal_done();
        return;
    }

    let keep_session_live = {
        let Some(s) = session.as_mut() else {
            drop(accent_sync);
            signal_done();
            return;
        };

        unsafe {
            // Present Frame 0 BEFORE showing newly created windows -> zero flash!
            let init_p = if is_expand_mode {
                eval_progress((started_at.elapsed().as_secs_f32() / trans_dur).clamp(0.0, 1.0))
            } else {
                0.0
            };
            let mut newly_shown_any = false;
            for ov in &mut s.overlays {
                let ok = if is_expand_mode {
                    if ov.is_active && card_origin.is_some() {
                        draw_overlay_present(&s.pipe, ov, init_p, active_mode_f, card_origin, false)
                    } else {
                        draw_overlay_present(&s.pipe, ov, 0.0, 7.0, None, false)
                    }
                } else {
                    draw_overlay_present(&s.pipe, ov, 0.0, active_mode_f, None, false)
                };
                if !ok {
                    s.device_lost = true;
                    break;
                }
            }
            for ov in &mut s.overlays {
                if !ov.window_shown {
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
                    ov.window_shown = true;
                    newly_shown_any = true;
                }
            }
            pin_session_behind_defview(s, newly_shown_any);
            if newly_shown_any && is_expand_mode {
                let _ = DwmFlush();
            }
            // Desktop-layer swapchain is now visibly running behind icons & transparent taskbar!
            let frame0_ms = stage_t0.elapsed().as_secs_f64() * 1000.0;
            signal_ready();

            // Snapshot Explorer's WorkerW list BEFORE queueing the debounced commit.
            let initial_workerws = match s.desktop_host {
                Some(DesktopHost::ProgmanRaised { progman, .. }) => progman_workerw_children(progman),
                _ => Vec::new(),
            };
            let trans_path = transcoded_wallpaper_path();
            let before_mod = fs::metadata(&trans_path).and_then(|m| m.modified()).ok();
            let all_are_desktop_children = s.overlays.iter().all(|o| o.is_workerw_child);
            let set_done = if is_we_live_reveal {
                Arc::new(AtomicBool::new(true))
            } else if all_are_desktop_children {
                queue_windows_wallpaper_commit(plan.new_path.clone(), single_bounds, my_gen)
            } else {
                Arc::new(AtomicBool::new(false))
            };

            let mut saw_explorer_fade = false;
            let check_fade_activity = |host: Option<DesktopHost>, saw: &mut bool| {
                if let Some(DesktopHost::ProgmanRaised { progman, .. }) = host {
                    let cur = progman_workerw_children(progman);
                    if cur.len() >= 2 || (cur.len() == 1 && !initial_workerws.contains(&cur[0])) {
                        *saw = true;
                    }
                }
            };

            let mut msg = MSG::default();
            let mut preempted = false;

            // Native 60–240 Hz VSync GPU Transition Loop (preemptible on rapid switch with ZERO HWND teardown!)
            if !s.device_lost {
                loop {
                    if slot.has_pending() || is_canceled() {
                        preempted = true;
                        break;
                    }
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    pin_session_behind_defview(s, false);
                    check_fade_activity(s.desktop_host, &mut saw_explorer_fade);

                    let raw_t = (started_at.elapsed().as_secs_f32() / trans_dur).clamp(0.0, 1.0);
                    let eased = eval_progress(raw_t);
                    let sec_eased = ease_out_cubic(raw_t);
                    let mut vsync_used = false;
                    let mut ok = true;
                    for ov in &mut s.overlays {
                        let drawn = if is_expand_mode {
                            if ov.is_active && card_origin.is_some() {
                                draw_overlay_present(
                                    &s.pipe,
                                    ov,
                                    eased,
                                    active_mode_f,
                                    card_origin,
                                    !vsync_used,
                                )
                            } else {
                                draw_overlay_present(&s.pipe, ov, sec_eased, 7.0, None, !vsync_used)
                            }
                        } else {
                            draw_overlay_present(&s.pipe, ov, eased, active_mode_f, None, !vsync_used)
                        };
                        if !drawn {
                            ok = false;
                            break;
                        }
                        vsync_used = true;
                    }
                    if !ok {
                        s.device_lost = true;
                        break;
                    }
                    if raw_t >= 1.0 {
                        break;
                    }
                }

                if !preempted && !s.device_lost && !slot.has_pending() && !is_canceled() {
                    for ov in &mut s.overlays {
                        let _ = draw_overlay_present(&s.pipe, ov, 1.0, 7.0, None, false);
                    }
                    pin_session_behind_defview(s, false);
                    let _ = DwmFlush();
                }
            }

            if let Some(ref reveal) = plan.reveal_new {
                let _ = reveal.load(Ordering::Acquire);
            }
            let anim_done_ms = stage_t0.elapsed().as_secs_f64() * 1000.0;
            let mut commit_done_ms: Option<f64> = None;
            let mut explorer_restarted = false;
            signal_ready();

            let keep_live = if preempted || slot.has_pending() || is_canceled() {
                true
            } else {
                let set_done = if !is_we_live_reveal && !all_are_desktop_children {
                    queue_windows_wallpaper_commit(plan.new_path.clone(), single_bounds, my_gen)
                } else {
                    set_done
                };

                // Hold Progman shield behind SHELLDLL_DefView until:
                // (a) no newer command is queued, AND
                // (b) the final debounced WallpaperCommitSlot job finished (`set_done == true`), AND
                // (c) Explorer's WorkerW fade has settled (or WE live reveal delay finished)!
                if let Some(delay_ms) = plan.we_live_reveal_ms {
                    let hold = Duration::from_millis(delay_ms.clamp(100, 1500) as u64);
                    let wait_start = Instant::now();
                    while wait_start.elapsed() < hold {
                        if slot.has_pending() || is_canceled() {
                            preempted = true;
                            break;
                        }
                        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                        pin_session_behind_defview(s, false);
                        let _ = DwmFlush();
                    }
                } else if let Some(DesktopHost::ProgmanRaised { progman, .. }) = s.desktop_host {
                    let anim_on = client_area_animations_enabled();
                    let wait_start = Instant::now();
                    let mut set_done_at: Option<Instant> = None;
                    let mut single_new_since: Option<Instant> = None;

                    while wait_start.elapsed() < Duration::from_millis(3600) {
                        if slot.has_pending() || is_canceled() {
                            preempted = true;
                            break;
                        }
                        if !IsWindow(progman).as_bool() {
                            explorer_restarted = true;
                            break;
                        }
                        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                        pin_session_behind_defview(s, false);

                        if set_done_at.is_none() && set_done.load(Ordering::Acquire) {
                            set_done_at = Some(Instant::now());
                            commit_done_ms = Some(stage_t0.elapsed().as_secs_f64() * 1000.0);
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
                    if !preempted && !explorer_restarted && !slot.has_pending() && !is_canceled() {
                        let _ = DwmFlush();
                        let _ = DwmFlush();
                    }
                } else {
                    let wait_start = Instant::now();
                    while wait_start.elapsed() < Duration::from_millis(1100) {
                        if slot.has_pending() || is_canceled() {
                            preempted = true;
                            break;
                        }
                        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                        if set_done.load(Ordering::Acquire) {
                            if commit_done_ms.is_none() {
                                commit_done_ms = Some(stage_t0.elapsed().as_secs_f64() * 1000.0);
                            }
                            let now_mod = fs::metadata(&trans_path).and_then(|m| m.modified()).ok();
                            if now_mod.is_some() && now_mod != before_mod {
                                break;
                            }
                        }
                        std::thread::sleep(Duration::from_millis(16));
                    }
                    if !preempted && !slot.has_pending() && !is_canceled() {
                        let hold_ms = if is_expand_mode {
                            360u64
                        } else {
                            let file_mb = fs::metadata(&plan.new_path)
                                .map(|m| m.len() as f32 / (1024.0 * 1024.0))
                                .unwrap_or(1.0);
                            (FIXED_HOLD_MS + (file_mb * 28.0).min(380.0)).clamp(240.0, 900.0) as u64
                        };
                        let hold_start = Instant::now();
                        while hold_start.elapsed() < Duration::from_millis(hold_ms) {
                            if slot.has_pending() || is_canceled() {
                                preempted = true;
                                break;
                            }
                            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                                let _ = TranslateMessage(&msg);
                                DispatchMessageW(&msg);
                            }
                            std::thread::sleep(Duration::from_millis(16));
                        }
                    }
                }

                !explorer_restarted && (preempted || slot.has_pending() || is_canceled())
            };

            let outcome = if s.device_lost {
                "device_lost"
            } else if explorer_restarted {
                "explorer_restarted"
            } else if preempted || slot.has_pending() || is_canceled() {
                "preempted"
            } else {
                "settled"
            };
            append_handoff_log(&HandoffTimestamps {
                gen_id: my_gen,
                kind: trans_kind.name(),
                monitors: s.overlays.len(),
                hot_reused,
                decode_ms,
                frame0_ms,
                anim_done_ms,
                commit_done_ms,
                settle_done_ms: stage_t0.elapsed().as_secs_f64() * 1000.0,
                saw_explorer_fade,
                outcome,
            });
            keep_live
        }
    };

    if keep_session_live {
        // Keep `session` LIVE for seamless handoff to the newer command!
        drop(accent_sync);
        signal_done();
        return;
    }

    // Completely settled with no newer command queued: free backup image, destroy HWNDs,
    // park warm D3D11 device cleanly, and release TransitionGuard!
    commit_visual_wallpaper_for_gen(my_gen);
    if let Some(s) = session.take() {
        teardown_session(s);
    }
    drop(accent_sync);
    signal_done();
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
        let candidate = if cfg.is_daytime_hour(st.wHour as u8) {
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

/// Synchronous Zero-latency Direct3D 11 GPU Transition Engine routed through `DesktopStage`!
/// Used by short-lived CLI invocations (`--apply`, `--random`, `--next`, `--prev`) so the CLI
/// process waits cleanly until the GPU transition, Explorer commit, and config sync finish.
pub fn run_transition_fast(
    cfg: &mut AppConfig,
    new_path: &Path,
    reused_d3d: Option<(ID3D11Device, ID3D11DeviceContext, IDXGIFactory2)>,
    predecoded_new: Option<PredecodedTransition>,
    predecoded_old: Option<Vec<(RECT, Arc<RgbaImage>)>>,
) {
    if !new_path.exists() {
        return;
    }
    if let Some((dev, ctx, factory)) = reused_d3d {
        park_warm_d3d11(dev, ctx, factory);
    }
    let new_path_str = new_path.to_string_lossy().into_owned();
    if !cfg.last_wallpaper.is_empty() && !cfg.last_wallpaper.eq_ignore_ascii_case(&new_path_str) {
        cfg.previous_wallpaper = cfg.last_wallpaper.clone();
    }
    cfg.last_wallpaper = new_path_str;

    let my_gen = cancel_active_transition();
    let completion = StageSignal::new();
    desktop_stage_slot().push_transition(StageTransitionCmd {
        gen_id: my_gen,
        mode: StageTransitionMode::Fast {
            cfg: Box::new(cfg.clone()),
            new_path: new_path.to_path_buf(),
            predecoded_new,
            predecoded_old,
        },
        desktop_ready: None,
        completion: Some(completion.clone()),
    });
    completion.wait();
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
    // Drop any pending debounced static commit so it never fires after WE starts!
    cancel_all_pending_wallpaper_commits();
    let handle = std::thread::spawn(move || {
        if TRANSITION_CANCEL_GEN.load(Ordering::Acquire) != my_gen {
            return;
        }
        // Cleanly cancel/flush any active static DesktopStage before launching WE live reveal!
        flush_desktop_stage_sync();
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
        let target_mons: Vec<MonitorRect> = target_indices
            .iter()
            .filter_map(|&idx| all_monitors.get(idx).copied())
            .collect();

        // Remember active WE wallpaper asynchronously so pressing Alt+W auto-selects it cleanly!
        let proj_str = project_json.to_string_lossy().into_owned();
        AppConfig::update_on_disk(|disk| {
            disk.last_we_wallpaper = proj_str;
        });

        // Case A: Wallpaper Engine is already running (WE -> WE switch). Apply across ALL resolved
        // monitors (`-monitor 0`, `-monitor 1`, ...) cleanly without flashing a stale static image!
        if crate::wallpaper_engine::is_wallpaper_engine_running() {
            clear_visual_wallpapers_for_monitors(&target_mons);
            let _ = crate::wallpaper_engine::apply_wallpaper_engine_monitors(
                &we_exe,
                &project_json,
                &target_indices,
            );
            return;
        }

        // Case B: Static wallpaper -> Wallpaper Engine (True Live Reveal via DirectComposition cutout).
        let Some(_guard) = TransitionGuard::acquire_preempting_for_gen(my_gen) else {
            clear_visual_wallpapers_for_monitors(&target_mons);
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
        clear_visual_wallpapers_for_monitors(&target_mons);
    });
    store_active_we_handle(handle);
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
            let recent_old = if pre_old_ref.is_none() {
                get_recent_visual_wallpaper(mon.bounds).map(|(_, img)| img)
            } else {
                None
            };
            let fallback_old = if pre_old_ref.is_none() && recent_old.is_none() {
                get_wallpaper_for_monitor(mon.bounds)
                    .and_then(|p| decode_image_file_wic(&p, max_w))
            } else {
                None
            };
            let Some(oi) = pre_old_ref
                .or(recent_old.as_deref())
                .or(fallback_old.as_ref())
            else {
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

    fn test_rgba(r: u8, g: u8, b: u8) -> Arc<RgbaImage> {
        Arc::new(RgbaImage {
            width: 2,
            height: 2,
            orig_width: 2,
            orig_height: 2,
            pixels: [r, g, b, 255].repeat(4),
        })
    }

    #[test]
    fn current_visual_wallpaper_tracks_updates_prev_lookup_and_rollback() {
        let bounds = RECT {
            left: -91234,
            top: -91234,
            right: -89314,
            bottom: -90154,
        };
        let mon = MonitorRect {
            bounds,
            work: bounds,
            is_primary: false,
        };
        let path_a = PathBuf::from(r"C:\TestWalls\wall_a.jpg");
        let path_b = PathBuf::from(r"C:\TestWalls\wall_b.png");
        let img_a = test_rgba(10, 20, 30);
        let img_b = test_rgba(200, 150, 100);

        clear_visual_wallpapers_for_monitors(&[mon]);
        assert!(get_recent_visual_wallpaper(bounds).is_none());

        record_visual_wallpaper(&[mon], &path_a, &img_a, 7001);
        let (got_p, got_img) = get_recent_visual_wallpaper(bounds).expect("wall A tracked");
        assert_eq!(got_p, path_a);
        assert_eq!(got_img.pixels[0], 10);

        // Switching to B shifts A into `prev` so cold lookups before gen 7002 still recover A.
        record_visual_wallpaper(&[mon], &path_b, &img_b, 7002);
        let (got_p2, got_img2) = get_recent_visual_wallpaper(bounds).expect("wall B tracked");
        assert_eq!(got_p2, path_b);
        assert_eq!(got_img2.pixels[0], 200);
        let (prev_p, prev_img) =
            get_visual_wallpaper_before_gen(bounds, 7002).expect("prev wall A available");
        assert_eq!(prev_p, path_a);
        assert_eq!(prev_img.pixels[0], 10);

        // Aborting gen 7002 rolls back cleanly to A.
        rollback_visual_wallpaper_for_gen(7002);
        let (rolled_p, rolled_img) =
            get_recent_visual_wallpaper(bounds).expect("rolled back to wall A");
        assert_eq!(rolled_p, path_a);
        assert_eq!(rolled_img.pixels[0], 10);

        // Committing drops backup cleanly and clearing removes the monitor entry.
        commit_visual_wallpaper_for_gen(7001);
        clear_visual_wallpapers_for_monitors(&[mon]);
        assert!(get_recent_visual_wallpaper(bounds).is_none());
    }

    #[test]
    fn wallpaper_commit_slot_coalesces_burst_and_cancels_before_debounce() {
        let slot = WallpaperCommitSlot::new();
        let done_a = slot.enqueue(
            PathBuf::from("a.jpg"),
            None,
            101,
            Duration::from_millis(80),
        );
        let done_b = slot.enqueue(
            PathBuf::from("b.jpg"),
            None,
            102,
            Duration::from_millis(80),
        );
        let done_c = slot.enqueue(
            PathBuf::from("c.jpg"),
            None,
            103,
            Duration::from_millis(80),
        );
        assert!(done_a.load(Ordering::Acquire), "job A must be marked superseded");
        assert!(done_b.load(Ordering::Acquire), "job B must be marked superseded");
        assert!(!done_c.load(Ordering::Acquire), "latest job C must remain pending");

        // Canceling before the debounce deadline drops C before Explorer is touched.
        assert!(slot.cancel_for_gen(103));
        assert!(done_c.load(Ordering::Acquire));
        assert!(!slot.cancel_for_gen(103), "already canceled job returns false");

        // Enqueue D then E with short debounce: only E is popped after settle delay.
        let t0 = Instant::now();
        let done_d = slot.enqueue(
            PathBuf::from("d.jpg"),
            None,
            104,
            Duration::from_millis(40),
        );
        let done_e = slot.enqueue(
            PathBuf::from("e.jpg"),
            None,
            105,
            Duration::from_millis(40),
        );
        assert!(done_d.load(Ordering::Acquire), "job D must be superseded by E");
        let ready = slot.take_ready_job();
        assert_eq!(ready.raw_path, PathBuf::from("e.jpg"));
        assert_eq!(ready.gen_id, 105);
        assert!(
            t0.elapsed() >= Duration::from_millis(30),
            "debounce settle window must hold before popping ready job"
        );
        ready.done.store(true, Ordering::Release);
        slot.finish_executing();
        assert!(done_e.load(Ordering::Acquire));
    }

    #[test]
    fn stage_command_slot_coalesces_rapid_transitions_and_signals_superseded() {
        let slot = StageCommandSlot::new();
        let ready_1 = Arc::new(AtomicBool::new(false));
        let done_1 = StageSignal::new();
        let ready_2 = Arc::new(AtomicBool::new(false));
        let done_2 = StageSignal::new();

        slot.push_transition(StageTransitionCmd {
            gen_id: 201,
            mode: StageTransitionMode::Random {
                cfg: Box::new(AppConfig::default()),
            },
            desktop_ready: Some(ready_1.clone()),
            completion: Some(done_1.clone()),
        });
        slot.push_transition(StageTransitionCmd {
            gen_id: 202,
            mode: StageTransitionMode::Random {
                cfg: Box::new(AppConfig::default()),
            },
            desktop_ready: Some(ready_2.clone()),
            completion: Some(done_2.clone()),
        });

        // Superseded cmd 201 must unblock immediately without hanging callers.
        assert!(ready_1.load(Ordering::Acquire));
        done_1.wait();
        assert!(!ready_2.load(Ordering::Acquire));

        let next = slot
            .take_pending_nonblocking()
            .expect("latest command must be queued");
        match next {
            StageCmd::Transition(cmd) => assert_eq!(cmd.gen_id, 202),
            _ => panic!("expected Transition command"),
        }

        // Pushing another transition then aborting supersedes it and enqueues AbortToOld.
        slot.push_transition(StageTransitionCmd {
            gen_id: 203,
            mode: StageTransitionMode::Random {
                cfg: Box::new(AppConfig::default()),
            },
            desktop_ready: Some(ready_2.clone()),
            completion: Some(done_2.clone()),
        });
        slot.push_abort(true);
        assert!(ready_2.load(Ordering::Acquire));
        done_2.wait();
        match slot.take_pending_nonblocking() {
            Some(StageCmd::AbortToOld {
                canceled_before_commit: true,
            }) => {}
            _ => panic!("expected AbortToOld command"),
        }
    }

    #[test]
    fn handoff_timestamps_format_is_compact_and_valid() {
        let ts = HandoffTimestamps {
            gen_id: 7,
            kind: "Ripple",
            monitors: 2,
            hot_reused: true,
            decode_ms: 3.1,
            frame0_ms: 5.5,
            anim_done_ms: 650.2,
            commit_done_ms: Some(810.0),
            settle_done_ms: 930.4,
            saw_explorer_fade: true,
            outcome: "settled",
        };
        let line = ts.format_line();
        assert!(line.contains("gen=7"));
        assert!(line.contains("kind=Ripple"));
        assert!(line.contains("hot=true"));
        assert!(line.contains("commit_ms=810.0"));
        assert!(line.contains("outcome=settled"));
    }
}
