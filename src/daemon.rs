use crate::brand_icon::generate_brand_icon_rgba;
use crate::config::AppConfig;
use crate::picker;
use crate::shaders::get_shader_bytecodes;
use crate::transition;
use crate::win_util::{
    is_startup_enabled, set_startup_enabled, should_pause_automation, should_pause_effects,
    to_wide_null, upgrade_startup_registry_if_needed,
};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, POINT,
    WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
    EVENT_MODIFY_STATE, INFINITE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos,
    GetMessageW, KillTimer, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
    SetForegroundWindow, SetTimer, TrackPopupMenu, TranslateMessage, HICON, ICONINFO, MF_CHECKED,
    MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, TPM_BOTTOMALIGN, TPM_LEFTALIGN, WM_APP, WM_CLOSE,
    WM_COMMAND, WM_DESTROY, WM_DISPLAYCHANGE, WM_HOTKEY, WM_LBUTTONDBLCLK, WM_LBUTTONUP,
    WM_POWERBROADCAST, WM_RBUTTONUP, WM_TIMER, WNDCLASSW,
};

const WM_TRAY: u32 = WM_APP + 1;
const WM_IPC_OPEN: u32 = WM_APP + 2;
const WM_RELOAD_HOTKEYS: u32 = WM_APP + 3;

const PBT_APMSUSPEND: usize = 0x0004;
const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;

const HK_PICKER: i32 = 1;
const HK_RANDOM: i32 = 2;

const CMD_OPEN_PICKER: usize = 1001;
const CMD_RANDOM: usize = 1002;
const CMD_SETTINGS: usize = 1003;
const CMD_STARTUP: usize = 1004;
const CMD_EXIT: usize = 1005;
const CMD_STOP_WE: usize = 1006;
const CMD_TOGGLE_CLOCK: usize = 1007;

const AUTO_TIMER_ID: usize = 42;
const SINGLE_MUTEX: &str = "Local\\WallFlow_Rust_Daemon_Mutex_v3";
const SHOW_EVENT: &str = "Local\\WallFlow_Rust_ShowPicker_v3";

// Isolated GPU Helper Process IPC names (keeps the tray daemon pure Win32 at ~3 MB Private Commit)
const GPU_HELPER_MUTEX: &str = "Local\\WallFlow_GpuHelper_Mutex_v1";
const GPU_EVT_SHOW_PICKER: &str = "Local\\WallFlow_GpuCmd_ShowPicker_v1";
const GPU_EVT_RANDOM: &str = "Local\\WallFlow_GpuCmd_Random_v1";
const GPU_EVT_SHUTDOWN: &str = "Local\\WallFlow_GpuCmd_Shutdown_v1";

static SHUTDOWN: AtomicBool = AtomicBool::new(false);
static LAST_AUTO_TICK: Mutex<Option<Instant>> = Mutex::new(None);
static LAST_DAY_PHASE: Mutex<Option<bool>> = Mutex::new(None);
static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);
static TRAY_HICON_RAW: Mutex<isize> = Mutex::new(0);
static LAST_TOGGLE_MS: AtomicU64 = AtomicU64::new(0);
static DAEMON_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

const TOGGLE_DEBOUNCE_MS: u64 = 120;

fn daemon_uptime_ms() -> u64 {
    DAEMON_EPOCH
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis() as u64
}

fn should_accept_toggle(prev_ms: u64, now_ms: u64) -> bool {
    prev_ms == 0 || now_ms.saturating_sub(prev_ms) >= TOGGLE_DEBOUNCE_MS
}

fn needs_auto_timer(cfg: &AppConfig) -> bool {
    cfg.auto_switch_minutes > 0 || cfg.use_day_night_folders
}

unsafe fn sync_auto_timer(hwnd: HWND, cfg: &AppConfig) {
    if needs_auto_timer(cfg) {
        let _ = SetTimer(hwnd, AUTO_TIMER_ID, 30_000, None);
    } else {
        let _ = KillTimer(hwnd, AUTO_TIMER_ID);
    }
}

pub fn spawn_self(arg: &str) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe).arg(arg).spawn();
    }
}

pub fn spawn_self_args(args: &[&str]) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe).args(args).spawn();
    }
}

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

/// Signals the isolated warm GPU helper to shut down immediately (used on sleep/exit/display change).
pub fn shutdown_gpu_helper() {
    let _ = signal_named_event(GPU_EVT_SHUTDOWN);
}

/// Toggles the Picker via the isolated GPU helper process:
/// - If Picker window is open -> post `WM_CLOSE` for smooth dismiss.
/// - If warm GPU helper is alive -> signal `GPU_EVT_SHOW_PICKER` (~0.05 ms IPC -> <10 ms open!).
/// - Otherwise -> spawn `wallflow.exe --gpu-helper --action=picker`.
pub fn toggle_picker_process() {
    let now_ms = daemon_uptime_ms().max(1);
    let prev_ms = LAST_TOGGLE_MS.load(Ordering::Acquire);
    if !should_accept_toggle(prev_ms, now_ms) {
        return;
    }
    LAST_TOGGLE_MS.store(now_ms, Ordering::Release);

    unsafe {
        let cls = to_wide_null("WallFlowRustPickerStage");
        if let Ok(hwnd) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()) {
            if !hwnd.0.is_null() {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                return;
            }
        }
    }
    if signal_named_event(GPU_EVT_SHOW_PICKER) {
        return;
    }
    spawn_self_args(&["--gpu-helper", "--action=picker"]);
}

/// Triggers a random wallpaper transition via the isolated GPU helper process.
pub fn trigger_random_inprocess() {
    if signal_named_event(GPU_EVT_RANDOM) {
        return;
    }
    spawn_self_args(&["--gpu-helper", "--action=random"]);
}

pub fn open_or_focus_settings() {
    unsafe {
        for title_s in ["Tayf — Settings", "طيف — الإعدادات"] {
            let title = to_wide_null(title_s);
            if let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) {
                if !hwnd.0.is_null() {
                    let _ = SetForegroundWindow(hwnd);
                    return;
                }
            }
        }
    }
    spawn_self("--settings");
}

/// Tells the running tray daemon to immediately re-register custom global hotkeys from config.json.
pub fn notify_daemon_reload_hotkeys() {
    unsafe {
        let cls = to_wide_null("WallFlowRustDaemonHost");
        if let Ok(hwnd) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()) {
            if !hwnd.0.is_null() {
                let _ = PostMessageW(hwnd, WM_RELOAD_HOTKEYS, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Isolated GPU Helper Process (`--gpu-helper`):
/// Keeps one warm D3D11 device + compiled shaders + reusable D2D/DWrite factories ready for
/// <16 ms warm Picker opens while `instant_mode` is enabled, sleeping at 0% CPU / 0% GPU in
/// `WaitForMultipleObjects`, and exits cleanly after 5 minutes of idle (or immediately when
/// `instant_mode` is OFF) so the OS reclaims 100% of GPU driver commit while the tray daemon
/// remains permanently near ~3 MB Private Commit.
pub fn run_gpu_helper(initial_action: Option<&str>) {
    unsafe {
        let mname = to_wide_null(GPU_HELPER_MUTEX);
        let Ok(hmutex) = CreateMutexW(None, true, PCWSTR(mname.as_ptr())) else {
            return;
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(hmutex);
            match initial_action {
                Some("picker") => {
                    let _ = signal_named_event(GPU_EVT_SHOW_PICKER);
                }
                Some("random") => {
                    let _ = signal_named_event(GPU_EVT_RANDOM);
                }
                _ => {}
            }
            return;
        }

        let e_picker_w = to_wide_null(GPU_EVT_SHOW_PICKER);
        let e_random_w = to_wide_null(GPU_EVT_RANDOM);
        let e_shutdown_w = to_wide_null(GPU_EVT_SHUTDOWN);

        let Ok(e_picker) = CreateEventW(None, false, false, PCWSTR(e_picker_w.as_ptr())) else {
            let _ = CloseHandle(hmutex);
            return;
        };
        let Ok(e_random) = CreateEventW(None, false, false, PCWSTR(e_random_w.as_ptr())) else {
            let _ = CloseHandle(e_picker);
            let _ = CloseHandle(hmutex);
            return;
        };
        let Ok(e_shutdown) = CreateEventW(None, false, false, PCWSTR(e_shutdown_w.as_ptr())) else {
            let _ = CloseHandle(e_random);
            let _ = CloseHandle(e_picker);
            let _ = CloseHandle(hmutex);
            return;
        };

        // Pre-load precompiled shader bytecodes from disk cache once (<0.2 ms)
        let _ = get_shader_bytecodes();

        match initial_action {
            Some("picker") => {
                picker::run_picker();
            }
            Some("random") => {
                let mut cfg = AppConfig::load();
                if should_pause_effects(&cfg) {
                    cfg.reduce_motion = true;
                }
                transition::spawn_random_transition_async(cfg);
            }
            _ => {}
        }

        // If Instant Mode is OFF, exit immediately so total WallFlow RAM returns straight to ~3 MB.
        let mut cfg = AppConfig::load();
        if cfg.instant_mode {
            let handles = [e_picker, e_random, e_shutdown];
            let idle_ms = transition::WARM_D3D_TTL.as_millis() as u32;
            loop {
                let res = WaitForMultipleObjects(&handles, false, idle_ms);
                if res == WAIT_OBJECT_0 {
                    picker::run_picker();
                    cfg = AppConfig::load();
                    if !cfg.instant_mode {
                        break;
                    }
                } else if res.0 == WAIT_OBJECT_0.0 + 1 {
                    cfg = AppConfig::load();
                    let mut run_cfg = cfg.clone();
                    if should_pause_effects(&run_cfg) {
                        run_cfg.reduce_motion = true;
                    }
                    transition::spawn_random_transition_async(run_cfg);
                    if !cfg.instant_mode {
                        break;
                    }
                } else {
                    // Shutdown event, 5-minute idle timeout, or wait error -> exit cleanly!
                    break;
                }
            }
        }

        picker::release_cached_picker_factories();
        transition::wait_pending_expand_handoff();
        transition::release_warm_d3d11_now();
        let _ = CloseHandle(e_shutdown);
        let _ = CloseHandle(e_random);
        let _ = CloseHandle(e_picker);
        let _ = CloseHandle(hmutex);
    }
}

unsafe fn add_tray_icon(hwnd: HWND, hicon: HICON) {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: hicon,
        ..Default::default()
    };
    let tip = to_wide_null("Tayf · طيف (Alt+W)");
    let copy_len = tip.len().min(nid.szTip.len());
    nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);
    let _ = Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn register_global_hotkeys(hwnd: HWND) {
    let _ = UnregisterHotKey(hwnd, HK_PICKER);
    let _ = UnregisterHotKey(hwnd, HK_RANDOM);
    let cfg = AppConfig::load();

    let (p_mods, p_vk) = crate::win_util::parse_hotkey_spec(&cfg.hotkey_picker)
        .unwrap_or((MOD_ALT.0, b'W' as u32));
    if RegisterHotKey(hwnd, HK_PICKER, HOT_KEY_MODIFIERS(p_mods | MOD_NOREPEAT.0), p_vk).is_err() {
        let _ = RegisterHotKey(
            hwnd,
            HK_PICKER,
            HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0 | MOD_NOREPEAT.0),
            b'W' as u32,
        );
    }

    let (r_mods, r_vk) = crate::win_util::parse_hotkey_spec(&cfg.hotkey_random)
        .unwrap_or((MOD_ALT.0 | MOD_SHIFT.0, b'W' as u32));
    if RegisterHotKey(hwnd, HK_RANDOM, HOT_KEY_MODIFIERS(r_mods | MOD_NOREPEAT.0), r_vk).is_err() {
        let _ = RegisterHotKey(
            hwnd,
            HK_RANDOM,
            HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0),
            b'W' as u32,
        );
    }
}

/// Pure-Win32 Tray Daemon (~3 MB Private Commit, 0% CPU, 0% GPU).
/// Never loads D3D11/DXGI/D2D/DWrite/WIC; delegates all GPU work to `--gpu-helper`.
pub fn run_daemon(start_silent: bool) {
    upgrade_startup_registry_if_needed();

    unsafe {
        let mname = to_wide_null(SINGLE_MUTEX);
        let Ok(hmutex) = CreateMutexW(None, true, PCWSTR(mname.as_ptr())) else {
            return;
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(hmutex);
            if !start_silent {
                let _ = signal_named_event(SHOW_EVENT);
            }
            return;
        }

        let tb_msg_w = to_wide_null("TaskbarCreated");
        let tb_msg = RegisterWindowMessageW(PCWSTR(tb_msg_w.as_ptr()));
        TASKBAR_CREATED_MSG.store(tb_msg, Ordering::Release);

        let cls = to_wide_null("WallFlowRustDaemonHost");
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(daemon_wndproc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(cls.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let Ok(hwnd) = CreateWindowExW(
            Default::default(),
            PCWSTR(cls.as_ptr()),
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

        // Background single-instance event listener (zero CPU while waiting, handle closed on exit)
        let ename = to_wide_null(SHOW_EVENT);
        let mut ipc_ev_handle: Option<HANDLE> = None;
        let mut ipc_thread = None;
        if let Ok(ev) = CreateEventW(None, false, false, PCWSTR(ename.as_ptr())) {
            ipc_ev_handle = Some(ev);
            let hwnd_val = hwnd.0 as isize;
            let ev_val = ev.0 as isize;
            ipc_thread = Some(std::thread::spawn(move || {
                let ev_h = HANDLE(ev_val as *mut _);
                let target = HWND(hwnd_val as *mut _);
                while !SHUTDOWN.load(Ordering::Acquire) {
                    let res = WaitForSingleObject(ev_h, INFINITE);
                    if SHUTDOWN.load(Ordering::Acquire) {
                        break;
                    }
                    if res == WAIT_OBJECT_0 {
                        let _ = PostMessageW(target, WM_IPC_OPEN, WPARAM(0), LPARAM(0));
                    } else {
                        break;
                    }
                }
            }));
        }

        register_global_hotkeys(hwnd);

        let hicon = create_brand_hicon();
        if let Ok(mut g) = TRAY_HICON_RAW.lock() {
            *g = hicon.0 as isize;
        }
        add_tray_icon(hwnd, hicon);

        if let Ok(mut guard) = LAST_AUTO_TICK.lock() {
            *guard = Some(Instant::now());
        }
        let init_cfg = AppConfig::load();
        sync_auto_timer(hwnd, &init_cfg);

        // Start isolated Adaptive Desktop Clock ONLY if user opted in (0 MB / 0% CPU when disabled).
        if init_cfg.clock.enabled {
            crate::desktop_clock::sync_clock_process(true);
        }

        // Only open the picker immediately on manual launch; boot launches pass `--silent`.
        if !start_silent {
            toggle_picker_process();
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        SHUTDOWN.store(true, Ordering::Release);
        shutdown_gpu_helper();
        crate::desktop_clock::shutdown_clock_process();
        if let Some(ev) = ipc_ev_handle {
            let _ = SetEvent(ev);
        }
        if let Some(th) = ipc_thread {
            let _ = th.join();
        }
        if let Some(ev) = ipc_ev_handle {
            let _ = CloseHandle(ev);
        }

        let _ = KillTimer(hwnd, AUTO_TIMER_ID);
        let _ = UnregisterHotKey(hwnd, HK_PICKER);
        let _ = UnregisterHotKey(hwnd, HK_RANDOM);
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        if !hicon.is_invalid() {
            let _ = DestroyIcon(hicon);
        }
        let _ = DestroyWindow(hwnd);
        let _ = CloseHandle(hmutex);
    }
}

unsafe extern "system" fn daemon_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let tb_msg = TASKBAR_CREATED_MSG.load(Ordering::Acquire);
    if tb_msg != 0 && msg == tb_msg {
        // Explorer restarted: restore tray icon immediately and recycle any idle GPU helper
        // so stale Progman/WorkerW handles are refreshed cleanly on the next open!
        if let Ok(raw) = TRAY_HICON_RAW.lock() {
            if *raw != 0 {
                add_tray_icon(hwnd, HICON(*raw as *mut _));
            }
        }
        let cls = to_wide_null("WallFlowRustPickerStage");
        let picker_open = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null())
            .ok()
            .is_some_and(|h| !h.0.is_null());
        if !picker_open {
            shutdown_gpu_helper();
        }
        return LRESULT(0);
    }

    match msg {
        WM_HOTKEY => {
            match wparam.0 as i32 {
                HK_PICKER => toggle_picker_process(),
                HK_RANDOM => trigger_random_inprocess(),
                _ => {}
            }
            return LRESULT(0);
        }
        WM_IPC_OPEN => {
            toggle_picker_process();
            return LRESULT(0);
        }
        WM_POWERBROADCAST => {
            if wparam.0 == PBT_APMSUSPEND {
                // Release warm GPU helper cleanly before sleep/hibernation so no stale D3D device persists.
                shutdown_gpu_helper();
            } else if wparam.0 == PBT_APMRESUMEAUTOMATIC {
                register_global_hotkeys(hwnd);
                sync_auto_timer(hwnd, &AppConfig::load());
            }
            return LRESULT(1);
        }
        WM_DISPLAYCHANGE => {
            // If no picker is open, recycle warm GPU helper so next open binds fresh monitor/DXGI topology.
            let cls = to_wide_null("WallFlowRustPickerStage");
            let picker_open = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null())
                .ok()
                .is_some_and(|h| !h.0.is_null());
            if !picker_open {
                shutdown_gpu_helper();
            }
            return LRESULT(0);
        }
        WM_TIMER if wparam.0 == AUTO_TIMER_ID => {
            let cfg = AppConfig::load();
            let mut switched_now = false;

            // Scheduled Day/Night boundary switch (fires automatically when crossing day/night hour)
            if cfg.use_day_night_folders {
                let st = windows::Win32::System::SystemInformation::GetLocalTime();
                let is_day = cfg.is_daytime_hour(st.wHour as u8);
                let target_dir = if is_day { &cfg.day_folder } else { &cfg.night_folder };
                let phase_changed = LAST_DAY_PHASE
                    .lock()
                    .ok()
                    .map(|mut g| {
                        let changed = g.is_some_and(|prev| prev != is_day);
                        *g = Some(is_day);
                        changed
                    })
                    .unwrap_or(false);
                if phase_changed
                    && !target_dir.trim().is_empty()
                    && std::path::Path::new(target_dir).exists()
                    && !should_pause_automation(&cfg)
                {
                    if let Ok(mut guard) = LAST_AUTO_TICK.lock() {
                        *guard = Some(Instant::now());
                    }
                    trigger_random_inprocess();
                    switched_now = true;
                }
            } else if let Ok(mut g) = LAST_DAY_PHASE.lock() {
                *g = None;
            }

            if !switched_now && cfg.auto_switch_minutes > 0 {
                let due = LAST_AUTO_TICK
                    .lock()
                    .ok()
                    .and_then(|g| g.map(|t| t.elapsed()))
                    .unwrap_or_default()
                    >= Duration::from_secs(u64::from(cfg.auto_switch_minutes) * 60);
                if due && !should_pause_automation(&cfg) {
                    if let Ok(mut guard) = LAST_AUTO_TICK.lock() {
                        *guard = Some(Instant::now());
                    }
                    trigger_random_inprocess();
                }
            }
            return LRESULT(0);
        }
        WM_TRAY => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK {
                toggle_picker_process();
            } else if ev == WM_RBUTTONUP {
                show_tray_menu(hwnd);
            }
            return LRESULT(0);
        }
        WM_RELOAD_HOTKEYS => {
            register_global_hotkeys(hwnd);
            sync_auto_timer(hwnd, &AppConfig::load());
            return LRESULT(0);
        }
        WM_COMMAND => {
            match wparam.0 & 0xFFFF {
                CMD_OPEN_PICKER => toggle_picker_process(),
                CMD_RANDOM => trigger_random_inprocess(),
                CMD_SETTINGS => open_or_focus_settings(),
                CMD_STARTUP => {
                    let cur = is_startup_enabled();
                    set_startup_enabled(!cur);
                }
                CMD_STOP_WE => {
                    let exe = AppConfig::load().we_exe_path;
                    std::thread::spawn(move || {
                        crate::wallpaper_engine::stop_or_quit_wallpaper_engine_if_running(
                            &exe, None, true,
                        );
                    });
                }
                CMD_TOGGLE_CLOCK => {
                    let updated = AppConfig::update_on_disk(|d| {
                        d.clock.enabled = !d.clock.enabled;
                    });
                    crate::desktop_clock::sync_clock_process(updated.clock.enabled);
                }
                CMD_EXIT => PostQuitMessage(0),
                _ => {}
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn show_tray_menu(hwnd: HWND) {
    let Ok(menu) = CreatePopupMenu() else { return; };
    let add = |id: usize, text: &str, flags: windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_FLAGS| {
        let w = to_wide_null(text);
        let _ = AppendMenuW(menu, flags, id, PCWSTR(w.as_ptr()));
    };

    let cfg = AppConfig::load();
    let lang = cfg.language;
    let t = |en: &'static str, ar: &'static str| crate::i18n::tr(lang, en, ar);
    add(
        CMD_OPEN_PICKER,
        &format!("{}  ({})", t("Open Tayf", "فتح طيف"), cfg.hotkey_picker),
        MF_STRING,
    );
    add(
        CMD_RANDOM,
        &format!("{}  ({})", t("Random Wallpaper", "خلفية عشوائية"), cfg.hotkey_random),
        MF_STRING,
    );
    add(CMD_SETTINGS, t("Settings...", "الإعدادات..."), MF_STRING);
    let clock_flag = if cfg.clock.enabled {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING | MF_UNCHECKED
    };
    add(CMD_TOGGLE_CLOCK, t("Desktop Clock", "ساعة سطح المكتب"), clock_flag);
    if crate::wallpaper_engine::is_wallpaper_engine_running() {
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        add(
            CMD_STOP_WE,
            t("Stop && Quit Wallpaper Engine", "إيقاف وإنهاء Wallpaper Engine"),
            MF_STRING,
        );
    }
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let startup_flag = if is_startup_enabled() { MF_STRING | MF_CHECKED } else { MF_STRING | MF_UNCHECKED };
    add(CMD_STARTUP, t("Start with Windows", "التشغيل مع ويندوز"), startup_flag);
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    add(CMD_EXIT, t("Exit Tayf", "إغلاق طيف"), MF_STRING);

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let _ = TrackPopupMenu(menu, TPM_LEFTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, None);
    let _ = DestroyMenu(menu);
}

unsafe fn create_brand_hicon() -> HICON {
    let w = 32i32;
    let h = 32i32;
    let rgba = generate_brand_icon_rgba(32);
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let hdc = CreateCompatibleDC(None);
    let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
    let Ok(hbmp) = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0) else {
        let _ = DeleteDC(hdc);
        return HICON::default();
    };
    if !bits_ptr.is_null() {
        let pixels = std::slice::from_raw_parts_mut(bits_ptr as *mut u8, (w * h * 4) as usize);
        for i in (0..rgba.len()).step_by(4) {
            pixels[i] = rgba[i + 2];     // B
            pixels[i + 1] = rgba[i + 1]; // G
            pixels[i + 2] = rgba[i];     // R
            pixels[i + 3] = rgba[i + 3]; // A
        }
    }
    let mask_zeros = [0u8; 32 * 4]; // 32x32 1-bpp zeroed mask (alpha comes from 32-bpp DIB)
    let mask = CreateBitmap(w, h, 1, 1, Some(mask_zeros.as_ptr() as *const _));
    let ii = ICONINFO {
        fIcon: true.into(),
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask,
        hbmColor: hbmp,
    };
    let hicon = CreateIconIndirect(&ii).unwrap_or_default();
    let _ = DeleteObject(mask);
    let _ = DeleteObject(hbmp);
    let _ = DeleteDC(hdc);
    hicon
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_debounce_blocks_open_close_spam_within_window() {
        assert!(should_accept_toggle(0, 10));
        assert!(!should_accept_toggle(100, 150));
        assert!(!should_accept_toggle(100, 219));
        assert!(should_accept_toggle(100, 220));
        assert!(should_accept_toggle(100, 500));
    }

    #[test]
    fn auto_timer_stays_disabled_when_automation_is_off() {
        let mut cfg = AppConfig {
            auto_switch_minutes: 0,
            use_day_night_folders: false,
            ..Default::default()
        };
        assert!(!needs_auto_timer(&cfg));

        cfg.auto_switch_minutes = 15;
        assert!(needs_auto_timer(&cfg));

        cfg.auto_switch_minutes = 0;
        cfg.use_day_night_folders = true;
        assert!(needs_auto_timer(&cfg));
    }
}
