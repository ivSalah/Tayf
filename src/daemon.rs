use crate::config::AppConfig;
use crate::picker;
use crate::shaders::get_shader_bytecodes;
use crate::transition;
use crate::win_util::{
    init_dpi_and_com, is_fullscreen_app_active, is_startup_enabled, set_startup_enabled,
    to_wide_null, trim_working_set, upgrade_startup_registry_if_needed,
};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, OpenEventW, SetEvent, EVENT_MODIFY_STATE};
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
    GetMessageW, KillTimer, PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow,
    SetTimer, TrackPopupMenu, TranslateMessage, HICON, ICONINFO, MF_CHECKED, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, MSG, TPM_BOTTOMALIGN, TPM_LEFTALIGN, WM_APP, WM_CLOSE, WM_COMMAND,
    WM_DESTROY, WM_HOTKEY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP, WM_TIMER, WNDCLASSW,
};

const WM_TRAY: u32 = WM_APP + 1;
const WM_IPC_OPEN: u32 = WM_APP + 2;

const HK_PICKER: i32 = 1;
const HK_RANDOM: i32 = 2;

const CMD_OPEN_PICKER: usize = 1001;
const CMD_RANDOM: usize = 1002;
const CMD_SETTINGS: usize = 1003;
const CMD_STARTUP: usize = 1004;
const CMD_EXIT: usize = 1005;

const AUTO_TIMER_ID: usize = 42;
const SINGLE_MUTEX: &str = "Local\\WallFlow_Rust_Daemon_Mutex_v3";
const SHOW_EVENT: &str = "Local\\WallFlow_Rust_ShowPicker_v3";

static SHUTDOWN: AtomicBool = AtomicBool::new(false);
static LAST_AUTO_TICK: Mutex<Option<Instant>> = Mutex::new(None);

pub fn spawn_self(arg: &str) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe).arg(arg).spawn();
    }
}

pub fn toggle_picker_process() {
    unsafe {
        let cls = to_wide_null("WallFlowRustPickerStage");
        if let Ok(hwnd) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()) {
            if !hwnd.0.is_null() {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                return;
            }
        }
    }
    if picker::is_picker_active() {
        return;
    }
    // Run Picker IN-PROCESS on a dedicated thread -> ZERO process spawn latency & ZERO blue spinning cursor!
    std::thread::spawn(|| {
        picker::run_picker();
    });
}

pub fn trigger_random_inprocess() {
    std::thread::spawn(|| {
        init_dpi_and_com();
        let mut cfg = AppConfig::load();
        transition::run_random_transition(&mut cfg);
    });
}

pub fn open_or_focus_settings() {
    unsafe {
        let title = to_wide_null("WallFlow Studio — Settings");
        if let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) {
            if !hwnd.0.is_null() {
                let _ = SetForegroundWindow(hwnd);
                return;
            }
        }
    }
    spawn_self("--settings");
}

pub fn run_daemon(start_silent: bool) {
    // Automatically upgrade any older HKCU Run entry that lacks `--silent`.
    upgrade_startup_registry_if_needed();

    unsafe {
        let mname = to_wide_null(SINGLE_MUTEX);
        let _mutex = CreateMutexW(None, true, PCWSTR(mname.as_ptr()));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if !start_silent {
                let ename = to_wide_null(SHOW_EVENT);
                if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(ename.as_ptr())) {
                    let _ = SetEvent(ev);
                    let _ = windows::Win32::Foundation::CloseHandle(ev);
                }
            }
            return;
        }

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
            return;
        };

        // Background single-instance event listener (zero CPU while waiting!)
        let ename = to_wide_null(SHOW_EVENT);
        if let Ok(ev) = CreateEventW(None, false, false, PCWSTR(ename.as_ptr())) {
            let hwnd_val = hwnd.0 as isize;
            let ev_val = ev.0 as isize;
            std::thread::spawn(move || {
                let ev_h = windows::Win32::Foundation::HANDLE(ev_val as *mut _);
                let target = HWND(hwnd_val as *mut _);
                while !SHUTDOWN.load(Ordering::Relaxed) {
                    let res = windows::Win32::System::Threading::WaitForSingleObject(ev_h, 1000);
                    if res == windows::Win32::Foundation::WAIT_OBJECT_0 {
                        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                            target,
                            WM_IPC_OPEN,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            });
        }

        // Register global hotkeys (Alt+W with Ctrl+Alt+W fallback, Alt+Shift+W)
        if RegisterHotKey(hwnd, HK_PICKER, HOT_KEY_MODIFIERS(MOD_ALT.0 | MOD_NOREPEAT.0), b'W' as u32).is_err() {
            let _ = RegisterHotKey(
                hwnd,
                HK_PICKER,
                HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0 | MOD_NOREPEAT.0),
                b'W' as u32,
            );
        }
        if RegisterHotKey(
            hwnd,
            HK_RANDOM,
            HOT_KEY_MODIFIERS(MOD_ALT.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0),
            b'W' as u32,
        )
        .is_err()
        {
            let _ = RegisterHotKey(
                hwnd,
                HK_RANDOM,
                HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0),
                b'W' as u32,
            );
        }

        // Setup crisp WallFlow tray icon
        let hicon = create_brand_hicon();
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: hicon,
            ..Default::default()
        };
        let tip = to_wide_null("WallFlow (Alt+W: Picker | Alt+Shift+W: Random)");
        let copy_len = tip.len().min(nid.szTip.len());
        nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);

        if let Ok(mut guard) = LAST_AUTO_TICK.lock() {
            *guard = Some(Instant::now());
        }
        let _ = SetTimer(hwnd, AUTO_TIMER_ID, 30_000, None);

        // Warm precompiled HLSL shader bytecodes on background thread (0.2ms from disk cache!)
        std::thread::spawn(|| {
            let _ = get_shader_bytecodes();
            trim_working_set();
        });

        // Trim daemon working set right away.
        trim_working_set();

        // Only open the picker immediately on manual launch; boot launches pass `--silent`.
        if !start_silent {
            toggle_picker_process();
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        SHUTDOWN.store(true, Ordering::Relaxed);
        let _ = KillTimer(hwnd, AUTO_TIMER_ID);
        let _ = UnregisterHotKey(hwnd, HK_PICKER);
        let _ = UnregisterHotKey(hwnd, HK_RANDOM);
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        if !hicon.is_invalid() {
            let _ = DestroyIcon(hicon);
        }
        let _ = DestroyWindow(hwnd);
    }
}

unsafe extern "system" fn daemon_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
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
        WM_TIMER if wparam.0 == AUTO_TIMER_ID => {
            let cfg = AppConfig::load();
            if cfg.auto_switch_minutes > 0 {
                let due = LAST_AUTO_TICK
                    .lock()
                    .ok()
                    .and_then(|g| g.map(|t| t.elapsed()))
                    .unwrap_or_default()
                    >= Duration::from_secs(u64::from(cfg.auto_switch_minutes) * 60);
                if due && (!cfg.pause_when_fullscreen || !is_fullscreen_app_active()) {
                    if let Ok(mut guard) = LAST_AUTO_TICK.lock() {
                        *guard = Some(Instant::now());
                    }
                    trigger_random_inprocess();
                }
            }
            trim_working_set();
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
        WM_COMMAND => {
            match wparam.0 & 0xFFFF {
                CMD_OPEN_PICKER => toggle_picker_process(),
                CMD_RANDOM => trigger_random_inprocess(),
                CMD_SETTINGS => open_or_focus_settings(),
                CMD_STARTUP => {
                    let cur = is_startup_enabled();
                    set_startup_enabled(!cur);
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

    add(CMD_OPEN_PICKER, "Open WallFlow Picker  (Alt+W)", MF_STRING);
    add(CMD_RANDOM, "Random Wallpaper  (Alt+Shift+W)", MF_STRING);
    add(CMD_SETTINGS, "Settings Studio (API, Styles, Automation)...", MF_STRING);
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let startup_flag = if is_startup_enabled() { MF_STRING | MF_CHECKED } else { MF_STRING | MF_UNCHECKED };
    add(CMD_STARTUP, "Start with Windows", startup_flag);
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    add(CMD_EXIT, "Exit WallFlow", MF_STRING);

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let _ = TrackPopupMenu(menu, TPM_LEFTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, None);
    let _ = DestroyMenu(menu);
}

unsafe fn create_brand_hicon() -> HICON {
    let w = 32i32;
    let h = 32i32;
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
        for y in 0..h {
            for x in 0..w {
                let fx = (x as f32 - 15.5) / 14.5;
                let fy = (y as f32 - 15.5) / 14.5;
                // Squircle SDF
                let d = (fx.abs().powf(3.2) + fy.abs().powf(3.2)).powf(1.0 / 3.2) - 1.0;
                let alpha = ((-d * 10.0) + 0.5).clamp(0.0, 1.0);
                // Gradient sky blue -> mauve
                let t = ((x + y) as f32 / 64.0).clamp(0.0, 1.0);
                let mut r = 137.0 + (203.0 - 137.0) * t;
                let mut g = 180.0 + (166.0 - 180.0) * t;
                let mut b = 250.0 + (247.0 - 250.0) * t;
                // Smooth dark wave curve inside emblem
                let wave_y = 16.0 - ((x as f32 - 16.0) * 0.25).sin() * 5.2;
                let wave_dist = (y as f32 - wave_y).abs();
                if wave_dist < 2.2 && x > 5 && x < 26 {
                    r = 12.0;
                    g = 14.0;
                    b = 22.0;
                }
                let i = ((y * w + x) * 4) as usize;
                pixels[i] = (b * alpha) as u8;
                pixels[i + 1] = (g * alpha) as u8;
                pixels[i + 2] = (r * alpha) as u8;
                pixels[i + 3] = (255.0 * alpha) as u8;
            }
        }
    }
    let mask = CreateCompatibleBitmap(hdc, w, h);
    let old = SelectObject(hdc, mask);
    let _ = SelectObject(hdc, old);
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
