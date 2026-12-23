use crate::config::{AppConfig, PickerStyle, SourceMode};
use crate::daemon::open_or_focus_settings;
use crate::shaders::get_shader_bytecodes;
use crate::transition::{
    create_d3d11_device, create_texture_srv, run_random_transition, run_transition_fast,
    uv_scale_uniform_to_fill, PredecodedTransition,
};
use crate::wallhaven::{
    download_bytes, download_to_folder_with_progress, search_wallhaven, WallhavenEntry,
};
use crate::win_util::{
    decode_image_bytes_wic, decode_image_file_wic, enum_monitors, extract_vibrant_accent,
    get_wallpaper_for_monitor, init_dpi_and_com, list_local_wallpapers, load_or_build_cached_thumb,
    monitor_at_cursor, prepare_wallpaper_for_windows, to_wide_null, trim_working_set, MonitorRect,
    RgbaImage,
};
use rayon::prelude::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1RenderTarget, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP;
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
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGISurface, DXGI_PRESENT, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetWindowLongPtrW,
    LoadCursorW, PeekMessageW, RegisterClassW, SetCursor, SetForegroundWindow, SetWindowLongPtrW,
    ShowWindow, TranslateMessage, CS_DBLCLKS, GWLP_USERDATA, IDC_ARROW, MSG, PM_REMOVE, SW_HIDE,
    SW_SHOW, WM_CHAR, WM_CLOSE, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_SETCURSOR, WNDCLASSW, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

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
    glow_strength: f32,
    shape_kind: f32,

    border_color: [f32; 4],

    wedge_pivot_px: [f32; 2],
    wedge_center_rad: f32,
    wedge_half_rad: f32,

    hub_radius_px: f32,
    pass_mode: f32,
    velocity: f32,
    depth_dim: f32,

    rgb_split: f32,
    shadow_strength: f32,
    flip_v: f32,
    tunnel_mode: f32,
}

// Compile-time verification that Rust CardCB matches HLSL cbuffer CardCB field-by-field.
const _: () = {
    assert!(std::mem::size_of::<CardCB>() == 128);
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
    assert!(std::mem::offset_of!(CardCB, glow_strength) == 56);
    assert!(std::mem::offset_of!(CardCB, shape_kind) == 60);
    assert!(std::mem::offset_of!(CardCB, border_color) == 64);
    assert!(std::mem::offset_of!(CardCB, wedge_pivot_px) == 80);
    assert!(std::mem::offset_of!(CardCB, wedge_center_rad) == 88);
    assert!(std::mem::offset_of!(CardCB, wedge_half_rad) == 92);
    assert!(std::mem::offset_of!(CardCB, hub_radius_px) == 96);
    assert!(std::mem::offset_of!(CardCB, pass_mode) == 100);
    assert!(std::mem::offset_of!(CardCB, velocity) == 104);
    assert!(std::mem::offset_of!(CardCB, depth_dim) == 108);
    assert!(std::mem::offset_of!(CardCB, rgb_split) == 112);
    assert!(std::mem::offset_of!(CardCB, shadow_strength) == 116);
    assert!(std::mem::offset_of!(CardCB, flip_v) == 120);
    assert!(std::mem::offset_of!(CardCB, tunnel_mode) == 124);
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ThumbState {
    Unloaded,
    Queued,
    Loaded,
    Failed,
}

struct PickerItem {
    name: String,
    full_path: PathBuf,
    is_online: bool,
    wh_id: String,
    wh_full_url: String,
    resolution_label: String,
    img_w: u32,
    img_h: u32,
    accent: [f32; 4],
    srv: Option<ID3D11ShaderResourceView>,
    thumb_state: ThumbState,
}

enum SourceMsg {
    LocalPaths {
        gen_id: u64,
        paths: Vec<PathBuf>,
    },
    WallhavenEntries {
        gen_id: u64,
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
    },
}

struct LocalThumbJob {
    gen_id: u64,
    item_idx: usize,
    path: PathBuf,
    max_w: u32,
}

struct LocalThumbResult {
    gen_id: u64,
    item_idx: usize,
    decoded: Option<(RgbaImage, [f32; 4])>,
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
    Error(String),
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
    glow: f32,
    opacity: f32,
    depth_dim: f32,
    z: i32,
    shape: f32,
    wedge_center: f32,
    wedge_half: f32,
    is_hero: bool,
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
            glow: a.glow * u + b.glow * t,
            opacity: a.opacity * u + b.opacity * t,
            depth_dim: a.depth_dim * u + b.depth_dim * t,
            z: if t < 0.5 { a.z } else { b.z },
            shape: if t < 0.5 { a.shape } else { b.shape },
            wedge_center: a.wedge_center * u + b.wedge_center * t,
            wedge_half: a.wedge_half * u + b.wedge_half * t,
            is_hero: b.is_hero,
        }
    }
}

struct DrawnSlot {
    pose: CardPose,
    item_idx: usize,
    rel_step: i32,
}

const POOL_SIZE: usize = 19;

const HEX_COORDS: [(i32, i32); 19] = [
    (0, 0),
    (1, 0), (1, -1), (0, -1), (-1, 0), (-1, 1), (0, 1),
    (2, 0), (2, -1), (2, -2), (1, -2), (0, -2), (-1, -1),
    (-2, 0), (-2, 1), (-2, 2), (-1, 2), (0, 2), (1, 1),
];

const WH_SORTS: [&str; 4] = ["toplist", "hot", "views", "random"];

enum PickerEvent {
    Wheel(i32),
    KeyDown(u32, bool),
    Char(char),
    MouseMove(f32, f32),
    MouseDown(f32, f32),
    MouseUp(f32, f32),
    DoubleClick(f32, f32),
    LostFocus,
    CloseRequested,
}

struct SharedEvents {
    queue: Mutex<Vec<PickerEvent>>,
    opened_at: Instant,
}

type PredecodedOldMonitors = Vec<(RECT, RgbaImage)>;

enum PickerExitAction {
    None,
    ApplyLocal {
        path: PathBuf,
        d3d: (ID3D11Device, ID3D11DeviceContext, IDXGIFactory2),
        predecoded_new: Option<PredecodedTransition>,
        predecoded_old: Option<PredecodedOldMonitors>,
    },
    Random,
    OpenSettings,
}

static PICKER_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn is_picker_active() -> bool {
    PICKER_ACTIVE.load(Ordering::Acquire)
}

unsafe extern "system" fn picker_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_SETCURSOR {
        if let Ok(arrow) = LoadCursorW(None, IDC_ARROW) {
            SetCursor(arrow);
            return LRESULT(1);
        }
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const SharedEvents;
    if !ptr.is_null() {
        let evs = &*ptr;
        match msg {
            WM_CLOSE => {
                if let Ok(mut q) = evs.queue.lock() {
                    q.push(PickerEvent::CloseRequested);
                }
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
                if let Ok(mut q) = evs.queue.lock() {
                    q.push(PickerEvent::KeyDown(wparam.0 as u32, shift));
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
                    q.push(PickerEvent::MouseMove(x, y));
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
    let action = run_picker_loop(&mut cfg, &mut baseline_cfg, mon, &monitors);
    PICKER_ACTIVE.store(false, Ordering::Release);

    match action {
        PickerExitAction::None => {
            trim_working_set();
        }
        PickerExitAction::ApplyLocal { path, d3d, predecoded_new, predecoded_old } => {
            run_transition_fast(&mut cfg, &path, Some(d3d), predecoded_new, predecoded_old);
        }
        PickerExitAction::Random => {
            run_random_transition(&mut cfg);
        }
        PickerExitAction::OpenSettings => {
            trim_working_set();
            open_or_focus_settings();
        }
    }
}

fn spawn_local_scan(folder: String, gen_id: u64, tx: Sender<SourceMsg>) {
    std::thread::spawn(move || {
        let p = std::path::Path::new(&folder);
        if folder.trim().is_empty() || !p.exists() {
            let _ = tx.send(SourceMsg::Error {
                gen_id,
                message: "Wallpaper folder does not exist. Press C to choose a folder.".into(),
            });
            return;
        }
        let paths = list_local_wallpapers(&folder);
        let _ = tx.send(SourceMsg::LocalPaths { gen_id, paths });
    });
}

fn spawn_local_thumb_workers(
    active_gen: Arc<AtomicU64>,
) -> (Sender<LocalThumbJob>, Receiver<LocalThumbResult>) {
    let (job_tx, job_rx) = mpsc::channel::<LocalThumbJob>();
    let (res_tx, res_rx) = mpsc::channel::<LocalThumbResult>();
    let shared_rx = Arc::new(Mutex::new(job_rx));
    let worker_count = std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 6))
        .unwrap_or(4);

    for _ in 0..worker_count {
        let rx = shared_rx.clone();
        let tx = res_tx.clone();
        let gen_ref = active_gen.clone();
        std::thread::spawn(move || {
            init_dpi_and_com();
            loop {
                let job = match rx.lock() {
                    Ok(guard) => match guard.recv() {
                        Ok(j) => j,
                        Err(_) => break,
                    },
                    Err(_) => break,
                };
                if gen_ref.load(Ordering::Acquire) != job.gen_id {
                    continue;
                }
                let decoded = load_or_build_cached_thumb(&job.path, job.max_w);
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
            }
        });
    }
    (job_tx, res_rx)
}

fn spawn_wallhaven_loader(
    cfg: &AppConfig,
    query_override: Option<String>,
    gen_id: u64,
    active_gen: Arc<AtomicU64>,
    tx: Sender<SourceMsg>,
) {
    let q = query_override.unwrap_or_else(|| cfg.wallhaven_query.clone());
    let sort = cfg.wallhaven_sorting.clone();
    let cats = cfg.wallhaven_categories.clone();
    let pur = cfg.wallhaven_purity.clone();
    let key = cfg.wallhaven_api_key.clone();

    std::thread::spawn(move || {
        init_dpi_and_com();
        match search_wallhaven(&q, &sort, &cats, &pur, &key, 1) {
            Ok(entries) => {
                if active_gen.load(Ordering::Acquire) != gen_id {
                    return;
                }
                let _ = tx.send(SourceMsg::WallhavenEntries {
                    gen_id,
                    entries: entries.clone(),
                });
                entries.into_par_iter().enumerate().for_each(|(idx, e)| {
                    if active_gen.load(Ordering::Acquire) != gen_id {
                        return;
                    }
                    if let Ok(bytes) = download_bytes(&e.thumb_url) {
                        if active_gen.load(Ordering::Acquire) != gen_id {
                            return;
                        }
                        if let Some(img) = decode_image_bytes_wic(&bytes, 800) {
                            let accent = extract_vibrant_accent(&img);
                            let _ = tx.send(SourceMsg::WallhavenThumb {
                                gen_id,
                                index: idx,
                                img,
                                accent,
                            });
                        }
                    }
                });
            }
            Err(message) => {
                if active_gen.load(Ordering::Acquire) == gen_id {
                    let _ = tx.send(SourceMsg::Error { gen_id, message });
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
) -> PickerExitAction {
    let mon_count = all_monitors.len();
    let area = mon.work;
    let w = (area.right - area.left).max(320) as u32;
    let h = (area.bottom - area.top).max(240) as u32;
    let max_mon_w = all_monitors
        .iter()
        .map(|m| m.width() as u32)
        .max()
        .unwrap_or(1920)
        .clamp(1280, 3840);

    // Pre-decode current monitor wallpaper(s) in background on open.
    let predecoded_old_slot: Arc<Mutex<Option<PredecodedOldMonitors>>> = Arc::new(Mutex::new(None));
    {
        let slot = predecoded_old_slot.clone();
        let mon_rects: Vec<RECT> = all_monitors.iter().map(|m| m.bounds).collect();
        std::thread::spawn(move || {
            init_dpi_and_com();
            let mut decoded = Vec::with_capacity(mon_rects.len());
            for r in mon_rects {
                if let Some(p) = get_wallpaper_for_monitor(r) {
                    if let Some(img) = decode_image_file_wic(&p, max_mon_w) {
                        decoded.push((r, img));
                    }
                }
            }
            if let Ok(mut guard) = slot.lock() {
                *guard = Some(decoded);
            }
        });
    }

    let predecoded_new_slot: Arc<Mutex<Option<PredecodedTransition>>> = Arc::new(Mutex::new(None));
    let predecode_gen = Arc::new(AtomicU64::new(0));

    let Some((dev, ctx, factory)) = create_d3d11_device() else {
        return PickerExitAction::None;
    };

    let Ok(shaders) = get_shader_bytecodes() else {
        return PickerExitAction::None;
    };

    unsafe {
        let mut vs: Option<ID3D11VertexShader> = None;
        let mut ps: Option<ID3D11PixelShader> = None;
        if dev.CreateVertexShader(&shaders.picker_vs, None, Some(&mut vs)).is_err()
            || dev.CreatePixelShader(&shaders.picker_ps, None, Some(&mut ps)).is_err()
        {
            return PickerExitAction::None;
        }
        let (Some(vs), Some(ps)) = (vs, ps) else {
            return PickerExitAction::None;
        };

        let samp_desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            ..Default::default()
        };
        let mut sampler: Option<ID3D11SamplerState> = None;
        if dev.CreateSamplerState(&samp_desc, Some(&mut sampler)).is_err() {
            return PickerExitAction::None;
        }
        let Some(sampler) = sampler else {
            return PickerExitAction::None;
        };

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
        if dev.CreateBlendState(&blend_desc, Some(&mut blend)).is_err() {
            return PickerExitAction::None;
        }
        let Some(blend) = blend else {
            return PickerExitAction::None;
        };

        let cb_desc = D3D11_BUFFER_DESC {
            ByteWidth: std::mem::size_of::<CardCB>() as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let mut cb: Option<ID3D11Buffer> = None;
        if dev.CreateBuffer(&cb_desc, None, Some(&mut cb)).is_err() {
            return PickerExitAction::None;
        }
        let Some(cb) = cb else {
            return PickerExitAction::None;
        };

        let dummy_img = RgbaImage {
            width: 1,
            height: 1,
            orig_width: 1,
            orig_height: 1,
            pixels: vec![255, 255, 255, 255],
        };
        let Some(dummy_srv) = create_texture_srv(&dev, &dummy_img) else {
            return PickerExitAction::None;
        };

        // Calm placeholder texture (#17191E) rendered while a card's thumbnail is decoding.
        let placeholder_img = RgbaImage {
            width: 1,
            height: 1,
            orig_width: 1,
            orig_height: 1,
            pixels: vec![23, 25, 30, 255],
        };
        let Some(placeholder_srv) = create_texture_srv(&dev, &placeholder_img) else {
            return PickerExitAction::None;
        };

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

        let shared = Arc::new(SharedEvents {
            queue: Mutex::new(Vec::new()),
            opened_at: Instant::now(),
        });
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Arc::as_ptr(&shared) as isize);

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
            ..Default::default()
        };
        let Ok(swap) = factory.CreateSwapChainForComposition(&dev, &sc_desc, None) else {
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };

        let Ok(dxgi_dev): Result<IDXGIDevice, _> = dev.cast() else {
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };
        let Ok(dcomp): Result<IDCompositionDevice, _> = DCompositionCreateDevice(&dxgi_dev) else {
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };
        let Ok(dcomp_target) = dcomp.CreateTargetForHwnd(hwnd, true) else {
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };
        let Ok(dcomp_visual) = dcomp.CreateVisual() else {
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };
        let _ = dcomp_visual.SetContent(&swap);
        let _ = dcomp_target.SetRoot(&dcomp_visual);
        let _ = dcomp.Commit();

        let Ok(back): Result<ID3D11Texture2D, _> = swap.GetBuffer(0) else {
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };
        let mut rtv: Option<ID3D11RenderTargetView> = None;
        if dev.CreateRenderTargetView(&back, None, Some(&mut rtv)).is_err() {
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        }
        let Some(rtv) = rtv else {
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };

        let Ok(d2d_factory): Result<ID2D1Factory, _> =
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
        else {
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };
        let Ok(dxgi_surface): Result<IDXGISurface, _> = back.cast() else {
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
        let Ok(d2d_rt): Result<ID2D1RenderTarget, _> =
            d2d_factory.CreateDxgiSurfaceRenderTarget(&dxgi_surface, &rt_props)
        else {
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };

        let (Ok(brush_pill), Ok(brush_hint_pill), Ok(brush_text), Ok(brush_muted), Ok(brush_accent)) = (
            d2d_rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.04, g: 0.045, b: 0.068, a: 0.80 }, None),
            d2d_rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.04, g: 0.045, b: 0.068, a: 0.68 }, None),
            d2d_rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.96, g: 0.97, b: 1.0, a: 0.96 }, None),
            d2d_rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.72, g: 0.76, b: 0.84, a: 0.88 }, None),
            d2d_rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.24 }, None),
        ) else {
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };

        let Ok(dwrite): Result<IDWriteFactory, _> = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
        else {
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };
        let font_name = to_wide_null("Segoe UI");
        let locale = to_wide_null("");
        let Ok(fmt_title): Result<IDWriteTextFormat, _> = dwrite.CreateTextFormat(
            PCWSTR(font_name.as_ptr()),
            None,
            DWRITE_FONT_WEIGHT_BOLD,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            14.5,
            PCWSTR(locale.as_ptr()),
        ) else {
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };
        let _ = fmt_title.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        let _ = fmt_title.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);

        let Ok(fmt_hint): Result<IDWriteTextFormat, _> = dwrite.CreateTextFormat(
            PCWSTR(font_name.as_ptr()),
            None,
            DWRITE_FONT_WEIGHT_MEDIUM,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            12.0,
            PCWSTR(locale.as_ptr()),
        ) else {
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };
        let _ = fmt_hint.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        let _ = fmt_hint.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);

        let Ok(fmt_dial_big): Result<IDWriteTextFormat, _> = dwrite.CreateTextFormat(
            PCWSTR(font_name.as_ptr()),
            None,
            DWRITE_FONT_WEIGHT_BOLD,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            30.0,
            PCWSTR(locale.as_ptr()),
        ) else {
            let _ = DestroyWindow(hwnd);
            return PickerExitAction::None;
        };
        let _ = fmt_dial_big.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        let _ = fmt_dial_big.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        SetCursor(arrow);

        // Source channel + on-demand local thumbnail decoder pool (streaming, no 250 cap!)
        let source_gen = Arc::new(AtomicU64::new(1));
        let (src_tx, src_rx) = mpsc::channel::<SourceMsg>();
        let (thumb_job_tx, thumb_res_rx) = spawn_local_thumb_workers(source_gen.clone());

        let start_source_load = |cfg: &AppConfig,
                                 query_override: Option<String>,
                                 gen_counter: &Arc<AtomicU64>,
                                 tx: &Sender<SourceMsg>|
         -> u64 {
            let g = gen_counter.fetch_add(1, Ordering::AcqRel) + 1;
            match cfg.source_mode {
                SourceMode::Local => spawn_local_scan(cfg.wallpaper_folder.clone(), g, tx.clone()),
                SourceMode::Wallhaven => {
                    spawn_wallhaven_loader(cfg, query_override, g, gen_counter.clone(), tx.clone())
                }
            }
            g
        };

        let mut active_gen = start_source_load(cfg, None, &source_gen, &src_tx);
        let mut load_state = LoadState::Loading;

        let mut all_items: Vec<PickerItem> = Vec::new();
        let mut filtered_indices: Vec<usize> = Vec::new();
        let mut favorites_only = false;
        let mut is_searching = false;
        let mut search_query = String::new();

        // In-picker Wallhaven download progress & failure state (never hides picker until ready!)
        let mut download_rx: Option<Receiver<DownloadMsg>> = None;
        let mut download_status: Option<String> = None;

        let mut target_index: f32 = 0.0;
        let mut smooth_index: f32 = 0.0;
        let mut scroll_vel: f32 = 0.0;

        let mut prev_style = cfg.picker_style;
        let mut style_morph_start = Instant::now() - Duration::from_secs(2);

        let mut cur_accent = [0.48f32, 0.64, 0.97, 1.0];
        let mut mouse_x = -1000.0f32;
        let mut mouse_y = -1000.0f32;
        let mut drag_active = false;
        let mut drag_moved = false;
        let mut drag_start_x = 0.0f32;
        let mut drag_last_x = 0.0f32;
        let mut toast_text = String::new();
        let mut toast_until = Instant::now();

        let mut last_predecoded_path = PathBuf::new();
        let mut focus_changed_at = Instant::now();
        let mut last_focus_idx: Option<usize> = None;

        let mut drawn_slots: Vec<DrawnSlot> = Vec::with_capacity(POOL_SIZE);

        let open_time = Instant::now();
        let mut last_frame = Instant::now();
        let mut chosen_local: Option<PathBuf> = None;
        let mut chosen_random = false;
        let mut chosen_settings = false;
        let mut running = true;
        let mut msg = MSG::default();

        let rebuild_filter = |all: &[PickerItem],
                              cfg: &AppConfig,
                              fav_only: bool,
                              query: &str,
                              out: &mut Vec<usize>| {
            out.clear();
            let q = query.trim().to_ascii_lowercase();
            for (i, item) in all.iter().enumerate() {
                if !item.is_online && fav_only && !cfg.is_favorite(&item.full_path.to_string_lossy()) {
                    continue;
                }
                if !q.is_empty() && !item.is_online && !item.name.to_ascii_lowercase().contains(&q) {
                    continue;
                }
                out.push(i);
            }
        };

        let begin_online_download = |id: String,
                                     url: String,
                                     folder: String,
                                     dl_rx: &mut Option<Receiver<DownloadMsg>>,
                                     dl_status: &mut Option<String>| {
            let (tx, rx) = mpsc::channel();
            *dl_rx = Some(rx);
            *dl_status = Some("Downloading wallpaper...".into());
            std::thread::spawn(move || {
                let res = download_to_folder_with_progress(&id, &url, &folder, |got, total| {
                    let _ = tx.send(DownloadMsg::Progress { downloaded: got, total });
                });
                match res {
                    Ok(path) => {
                        let _ = tx.send(DownloadMsg::Done(path));
                    }
                    Err(err) => {
                        let _ = tx.send(DownloadMsg::Failed(err));
                    }
                }
            });
        };

        let wf = w as f32;
        let hf = h as f32;
        let cx = wf * 0.5;
        let cy = hf * 0.48;
        let ui_scale = (wf / 1920.0).clamp(0.78, 1.32);
        let radial_pivot_x = wf;
        let radial_pivot_y = hf * 0.5;
        let radial_hub_r = 92.0 * ui_scale;

        let hit_test_slot = |slots: &[DrawnSlot], style: PickerStyle, mx: f32, my: f32| -> Option<usize> {
            if style == PickerStyle::Radial {
                let vx = mx - radial_pivot_x;
                let vy = my - radial_pivot_y;
                let r = vx.hypot(vy);
                if r < radial_hub_r {
                    return None;
                }
                let ang = vy.atan2(vx);
                let mut best: Option<(usize, f32)> = None;
                for (i, s) in slots.iter().enumerate() {
                    let rel = (ang - s.pose.wedge_center).sin().atan2((ang - s.pose.wedge_center).cos()).abs();
                    if rel <= s.pose.wedge_half && best.map(|(_, d)| rel < d).unwrap_or(true) {
                        best = Some((i, rel));
                    }
                }
                return best.map(|(i, _)| i);
            }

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

        while running {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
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
                            chosen_local = Some(local_path);
                            download_status = None;
                            finished = true;
                            running = false;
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
                    SourceMsg::LocalPaths { gen_id, paths } if gen_id == active_gen => {
                        all_items.clear();
                        all_items.reserve(paths.len());
                        for path in paths {
                            let name = path
                                .file_stem()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned();
                            all_items.push(PickerItem {
                                name,
                                full_path: path,
                                is_online: false,
                                wh_id: String::new(),
                                wh_full_url: String::new(),
                                resolution_label: String::new(),
                                img_w: 16,
                                img_h: 9,
                                accent: [0.48, 0.64, 0.97, 1.0],
                                srv: None,
                                thumb_state: ThumbState::Unloaded,
                            });
                        }
                        rebuild_filter(&all_items, cfg, favorites_only, &search_query, &mut filtered_indices);
                        load_state = if all_items.is_empty() {
                            LoadState::Empty
                        } else {
                            LoadState::Ready
                        };
                        if !cfg.last_wallpaper.is_empty() {
                            if let Some(pos) = filtered_indices.iter().position(|&idx| {
                                all_items[idx]
                                    .full_path
                                    .to_string_lossy()
                                    .eq_ignore_ascii_case(&cfg.last_wallpaper)
                            }) {
                                target_index = pos as f32;
                                smooth_index = pos as f32;
                                scroll_vel = 0.0;
                            }
                        }
                    }
                    SourceMsg::WallhavenEntries { gen_id, entries } if gen_id == active_gen => {
                        all_items.clear();
                        all_items.reserve(entries.len());
                        for e in entries {
                            all_items.push(PickerItem {
                                name: format!("wallhaven-{}", e.id),
                                full_path: PathBuf::new(),
                                is_online: true,
                                wh_id: e.id,
                                wh_full_url: e.full_url,
                                resolution_label: e.resolution,
                                img_w: 16,
                                img_h: 9,
                                accent: [0.48, 0.64, 0.97, 1.0],
                                srv: None,
                                thumb_state: ThumbState::Queued,
                            });
                        }
                        rebuild_filter(&all_items, cfg, favorites_only, &search_query, &mut filtered_indices);
                        load_state = if all_items.is_empty() {
                            LoadState::Empty
                        } else {
                            LoadState::Ready
                        };
                    }
                    SourceMsg::WallhavenThumb { gen_id, index, img, accent } if gen_id == active_gen => {
                        if let Some(item) = all_items.get_mut(index) {
                            if let Some(srv) = create_texture_srv(&dev, &img) {
                                item.img_w = img.width;
                                item.img_h = img.height;
                                item.accent = accent;
                                item.srv = Some(srv);
                                item.thumb_state = ThumbState::Loaded;
                            } else {
                                item.thumb_state = ThumbState::Failed;
                            }
                        }
                    }
                    SourceMsg::Error { gen_id, message } if gen_id == active_gen => {
                        all_items.clear();
                        filtered_indices.clear();
                        load_state = LoadState::Error(message);
                    }
                    _ => {}
                }
            }

            // 3. Stream decoded local thumbnails as they finish (up to 6 uploads per frame).
            for _ in 0..6 {
                match thumb_res_rx.try_recv() {
                    Ok(res) if res.gen_id == active_gen => {
                        if let Some(item) = all_items.get_mut(res.item_idx) {
                            if let Some((img, accent)) = res.decoded {
                                if let Some(srv) = create_texture_srv(&dev, &img) {
                                    item.img_w = img.width;
                                    item.img_h = img.height;
                                    if img.orig_width > 0 && img.orig_height > 0 {
                                        item.resolution_label =
                                            format!("{} × {}", img.orig_width, img.orig_height);
                                    }
                                    item.accent = accent;
                                    item.srv = Some(srv);
                                    item.thumb_state = ThumbState::Loaded;
                                } else {
                                    item.thumb_state = ThumbState::Failed;
                                }
                            } else {
                                item.thumb_state = ThumbState::Failed;
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(_) => break,
                }
            }

            // 4. Windowed on-demand local thumbnail scheduling + VRAM eviction for large folders!
            if cfg.source_mode == SourceMode::Local && !filtered_indices.is_empty() {
                let count = filtered_indices.len();
                let center = wrap_mod(target_index.round() as i32, count);
                let window_radius = 14usize.min(count / 2 + 1);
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
                        if all_items[item_idx].thumb_state == ThumbState::Unloaded {
                            all_items[item_idx].thumb_state = ThumbState::Queued;
                            let _ = thumb_job_tx.send(LocalThumbJob {
                                gen_id: active_gen,
                                item_idx,
                                path: all_items[item_idx].full_path.clone(),
                                max_w: 960,
                            });
                            queued_this_frame += 1;
                            if queued_this_frame >= 8 {
                                break;
                            }
                        }
                    }
                    if queued_this_frame >= 8 {
                        break;
                    }
                }

                // Evict far GPU SRVs when folder is large (>120 images) to keep VRAM bounded.
                if count > 120 {
                    for (pos, &item_idx) in filtered_indices.iter().enumerate() {
                        if all_items[item_idx].srv.is_some() {
                            let fwd = (pos + count - center) % count;
                            let dist = fwd.min(count - fwd);
                            if dist > 48 {
                                all_items[item_idx].srv = None;
                                all_items[item_idx].thumb_state = ThumbState::Unloaded;
                            }
                        }
                    }
                }
            }

            // 5. Predictive 1-slot pre-decode of currently focused local wallpaper.
            if !filtered_indices.is_empty() {
                let ci = wrap_mod(target_index.round() as i32, filtered_indices.len());
                let cur_item_idx = filtered_indices[ci];
                if last_focus_idx != Some(cur_item_idx) {
                    last_focus_idx = Some(cur_item_idx);
                    focus_changed_at = Instant::now();
                } else if focus_changed_at.elapsed() >= Duration::from_millis(55) {
                    let item = &all_items[cur_item_idx];
                    if !item.is_online && item.full_path != last_predecoded_path {
                        last_predecoded_path = item.full_path.clone();
                        let gen_id = predecode_gen.fetch_add(1, Ordering::AcqRel) + 1;
                        let gen_ref = predecode_gen.clone();
                        let slot = predecoded_new_slot.clone();
                        let path = item.full_path.clone();
                        std::thread::spawn(move || {
                            init_dpi_and_com();
                            if gen_ref.load(Ordering::Acquire) != gen_id {
                                return;
                            }
                            if let Some(img) = decode_image_file_wic(&path, max_mon_w) {
                                if gen_ref.load(Ordering::Acquire) != gen_id {
                                    return;
                                }
                                let ready_path = prepare_wallpaper_for_windows(&path);
                                if gen_ref.load(Ordering::Acquire) == gen_id {
                                    if let Ok(mut guard) = slot.lock() {
                                        *guard = Some(PredecodedTransition {
                                            new_path: path,
                                            ready_path,
                                            new_img: img,
                                        });
                                    }
                                }
                            }
                        });
                    }
                }
            }

            let events: Vec<PickerEvent> = {
                let mut q = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
                std::mem::take(&mut *q)
            };
            for ev in events {
                match ev {
                    PickerEvent::LostFocus | PickerEvent::CloseRequested => {
                        running = false;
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
                                let delta_idx = -dx / 185.0;
                                target_index += delta_idx;
                                smooth_index += delta_idx;
                                scroll_vel = (delta_idx * 42.0).clamp(-16.0, 16.0);
                            }
                            drag_last_x = mx;
                        }
                    }
                    PickerEvent::MouseDown(mx, my) => {
                        mouse_x = mx;
                        mouse_y = my;
                        drag_active = true;
                        drag_moved = false;
                        drag_start_x = mx;
                        drag_last_x = mx;
                    }
                    PickerEvent::MouseUp(mx, my) => {
                        let was_drag = drag_moved;
                        drag_active = false;
                        drag_moved = false;
                        if was_drag {
                            target_index = (target_index + scroll_vel * 0.05).round();
                        } else if let Some(slot_i) = hit_test_slot(&drawn_slots, cfg.picker_style, mx, my) {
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
                                    } else {
                                        chosen_local = Some(it.full_path.clone());
                                        running = false;
                                    }
                                }
                            } else {
                                let base_anchor = (smooth_index + 0.5).floor();
                                target_index = base_anchor + ds.rel_step as f32;
                            }
                        } else if download_rx.is_none() {
                            running = false;
                        }
                    }
                    PickerEvent::DoubleClick(mx, my) => {
                        drag_active = false;
                        if download_rx.is_none() {
                            if let Some(slot_i) = hit_test_slot(&drawn_slots, cfg.picker_style, mx, my) {
                                let it = &all_items[drawn_slots[slot_i].item_idx];
                                if it.is_online {
                                    begin_online_download(
                                        it.wh_id.clone(),
                                        it.wh_full_url.clone(),
                                        cfg.wallhaven_download_folder.clone(),
                                        &mut download_rx,
                                        &mut download_status,
                                    );
                                } else {
                                    chosen_local = Some(it.full_path.clone());
                                    running = false;
                                }
                            }
                        }
                    }
                    PickerEvent::Wheel(delta) => {
                        if !filtered_indices.is_empty() {
                            let notches = -(delta as f32 / 120.0);
                            target_index = (target_index + notches).round();
                            scroll_vel += notches * 4.0;
                        }
                    }
                    PickerEvent::KeyDown(vk, shift) => {
                        match vk {
                            0x1B => {
                                if is_searching {
                                    is_searching = false;
                                    search_query.clear();
                                    rebuild_filter(&all_items, cfg, favorites_only, "", &mut filtered_indices);
                                } else {
                                    running = false;
                                }
                            }
                            0x0D | 0x20 if !is_searching || vk == 0x0D => {
                                if is_searching && cfg.source_mode == SourceMode::Wallhaven && !search_query.trim().is_empty() {
                                    let q = search_query.trim().to_string();
                                    cfg.wallhaven_query = q.clone();
                                    cfg.save_diff(baseline_cfg);
                                    is_searching = false;
                                    search_query.clear();
                                    all_items.clear();
                                    filtered_indices.clear();
                                    target_index = 0.0;
                                    smooth_index = 0.0;
                                    scroll_vel = 0.0;
                                    load_state = LoadState::Loading;
                                    active_gen = start_source_load(cfg, Some(q.clone()), &source_gen, &src_tx);
                                    toast_text = format!("Wallhaven · \"{q}\"");
                                    toast_until = Instant::now() + Duration::from_millis(1400);
                                } else if !filtered_indices.is_empty() && download_rx.is_none() {
                                    let ci = wrap_mod(target_index.round() as i32, filtered_indices.len());
                                    let it = &all_items[filtered_indices[ci]];
                                    if it.is_online {
                                        begin_online_download(
                                            it.wh_id.clone(),
                                            it.wh_full_url.clone(),
                                            cfg.wallhaven_download_folder.clone(),
                                            &mut download_rx,
                                            &mut download_status,
                                        );
                                    } else {
                                        chosen_local = Some(it.full_path.clone());
                                        running = false;
                                    }
                                }
                            }
                            0x08 if is_searching => {
                                if search_query.pop().is_none() {
                                    is_searching = false;
                                }
                                rebuild_filter(&all_items, cfg, favorites_only, &search_query, &mut filtered_indices);
                                target_index = 0.0;
                                smooth_index = 0.0;
                            }
                            0x27 | 0x28 | 0x44 if !is_searching || vk != 0x44 => {
                                if !filtered_indices.is_empty() {
                                    let step = if vk == 0x28 && cfg.picker_style == PickerStyle::Fisheye { 5.0 } else { 1.0 };
                                    target_index = target_index.round() + step;
                                    scroll_vel += step * 2.6;
                                }
                            }
                            0x25 | 0x26 | 0x41 if !is_searching || vk != 0x41 => {
                                if !filtered_indices.is_empty() {
                                    let step = if vk == 0x26 && cfg.picker_style == PickerStyle::Fisheye { 5.0 } else { 1.0 };
                                    target_index = target_index.round() - step;
                                    scroll_vel -= step * 2.6;
                                }
                            }
                            0x21 if !filtered_indices.is_empty() => {
                                target_index = target_index.round() - 5.0;
                                scroll_vel -= 6.5;
                            }
                            0x22 if !filtered_indices.is_empty() => {
                                target_index = target_index.round() + 5.0;
                                scroll_vel += 6.5;
                            }
                            0x24 if !filtered_indices.is_empty() => {
                                target_index = 0.0;
                            }
                            0x23 if !filtered_indices.is_empty() => {
                                target_index = (filtered_indices.len() - 1) as f32;
                            }
                            _ if !is_searching => match vk {
                                0x53 => {
                                    prev_style = cfg.picker_style;
                                    cfg.picker_style = if shift {
                                        cfg.picker_style.prev_normal()
                                    } else {
                                        cfg.picker_style.next_normal()
                                    };
                                    style_morph_start = Instant::now();
                                    cfg.save_diff(baseline_cfg);
                                    toast_text = format!("Style · {}", cfg.picker_style.name());
                                    toast_until = Instant::now() + Duration::from_millis(1200);
                                }
                                0x48 => {
                                    prev_style = cfg.picker_style;
                                    cfg.picker_style = if shift {
                                        cfg.picker_style.prev_fullscreen()
                                    } else {
                                        cfg.picker_style.next_fullscreen()
                                    };
                                    style_morph_start = Instant::now();
                                    cfg.save_diff(baseline_cfg);
                                    toast_text = format!("Full-Screen · {}", cfg.picker_style.name());
                                    toast_until = Instant::now() + Duration::from_millis(1200);
                                }
                                0x54 => {
                                    cfg.transition = if shift { cfg.transition.prev() } else { cfg.transition.next() };
                                    cfg.save_diff(baseline_cfg);
                                    toast_text = format!("Shader · {}", cfg.transition.name());
                                    toast_until = Instant::now() + Duration::from_millis(1200);
                                }
                                0x57 => {
                                    cfg.source_mode = match cfg.source_mode {
                                        SourceMode::Local => SourceMode::Wallhaven,
                                        SourceMode::Wallhaven => SourceMode::Local,
                                    };
                                    cfg.save_diff(baseline_cfg);
                                    all_items.clear();
                                    filtered_indices.clear();
                                    target_index = 0.0;
                                    smooth_index = 0.0;
                                    scroll_vel = 0.0;
                                    download_rx = None;
                                    download_status = None;
                                    load_state = LoadState::Loading;
                                    active_gen = start_source_load(cfg, None, &source_gen, &src_tx);
                                    toast_text = match cfg.source_mode {
                                        SourceMode::Local => "Source · Local".into(),
                                        SourceMode::Wallhaven => format!("Source · Wallhaven ({})", cfg.wallhaven_sorting),
                                    };
                                    toast_until = Instant::now() + Duration::from_millis(1300);
                                }
                                0x4F if cfg.source_mode == SourceMode::Wallhaven => {
                                    let idx = WH_SORTS.iter().position(|&s| s == cfg.wallhaven_sorting).unwrap_or(0);
                                    cfg.wallhaven_sorting = WH_SORTS[(idx + 1) % WH_SORTS.len()].into();
                                    cfg.save_diff(baseline_cfg);
                                    all_items.clear();
                                    filtered_indices.clear();
                                    target_index = 0.0;
                                    smooth_index = 0.0;
                                    scroll_vel = 0.0;
                                    load_state = LoadState::Loading;
                                    active_gen = start_source_load(cfg, None, &source_gen, &src_tx);
                                    toast_text = format!("Wallhaven · {}", cfg.wallhaven_sorting);
                                    toast_until = Instant::now() + Duration::from_millis(1200);
                                }
                                0x4D if mon_count > 1 => {
                                    let mut next = cfg.target_monitor + 1;
                                    if next >= mon_count as i32 {
                                        next = -1;
                                    }
                                    cfg.target_monitor = next;
                                    cfg.save_diff(baseline_cfg);
                                    toast_text = if next < 0 {
                                        "Target · All Monitors".into()
                                    } else {
                                        format!("Target · Monitor {}", next + 1)
                                    };
                                    toast_until = Instant::now() + Duration::from_millis(1200);
                                }
                                0x56 if cfg.source_mode == SourceMode::Local && !filtered_indices.is_empty() => {
                                    let ci = wrap_mod(target_index.round() as i32, filtered_indices.len());
                                    let p = all_items[filtered_indices[ci]].full_path.to_string_lossy().into_owned();
                                    let now_fav = cfg.toggle_favorite(&p, baseline_cfg);
                                    toast_text = if now_fav { "★ Added to Favorites".into() } else { "Removed ★ Favorite".into() };
                                    toast_until = Instant::now() + Duration::from_millis(1100);
                                    if favorites_only {
                                        rebuild_filter(&all_items, cfg, favorites_only, &search_query, &mut filtered_indices);
                                    }
                                }
                                0x51 if cfg.source_mode == SourceMode::Local => {
                                    favorites_only = !favorites_only;
                                    rebuild_filter(&all_items, cfg, favorites_only, &search_query, &mut filtered_indices);
                                    if favorites_only && filtered_indices.is_empty() {
                                        favorites_only = false;
                                        rebuild_filter(&all_items, cfg, false, &search_query, &mut filtered_indices);
                                        toast_text = "No ★ Favorites yet (press V)".into();
                                    } else {
                                        toast_text = if favorites_only {
                                            format!("★ Favorites ({})", filtered_indices.len())
                                        } else {
                                            "All Wallpapers".into()
                                        };
                                    }
                                    toast_until = Instant::now() + Duration::from_millis(1200);
                                }
                                // R: Retry on error, or Random Wallpaper when ready
                                0x52 => {
                                    if matches!(load_state, LoadState::Error(_)) {
                                        load_state = LoadState::Loading;
                                        active_gen = start_source_load(cfg, None, &source_gen, &src_tx);
                                    } else {
                                        chosen_random = true;
                                        running = false;
                                    }
                                }
                                0x43 => {
                                    chosen_settings = true;
                                    running = false;
                                }
                                0xBF => {
                                    is_searching = true;
                                    search_query.clear();
                                }
                                _ => {}
                            },
                            _ => {}
                        }
                    }
                    PickerEvent::Char(ch) if is_searching && !ch.is_control() && ch != '/' => {
                        search_query.push(ch);
                        if cfg.source_mode == SourceMode::Local {
                            rebuild_filter(&all_items, cfg, favorites_only, &search_query, &mut filtered_indices);
                            target_index = 0.0;
                            smooth_index = 0.0;
                            scroll_vel = 0.0;
                        }
                    }
                    _ => {}
                }
            }

            let now = Instant::now();
            let dt = (now - last_frame).as_secs_f32().clamp(0.001, 0.033);
            last_frame = now;

            let open_t = (open_time.elapsed().as_secs_f32() / 0.14).clamp(0.0, 1.0);
            let open_ease = 1.0 - (1.0 - open_t).powi(3);

            if !drag_active {
                let stiffness = 205.0f32;
                let damping = 28.0f32;
                let force = (target_index - smooth_index) * stiffness - scroll_vel * damping;
                scroll_vel += force * dt;
                smooth_index += scroll_vel * dt;
                if (target_index - smooth_index).abs() < 0.0004 && scroll_vel.abs() < 0.001 {
                    smooth_index = target_index;
                    scroll_vel = 0.0;
                }
            }

            let morph_raw = (style_morph_start.elapsed().as_secs_f32() / 0.24).clamp(0.0, 1.0);
            let morph_t = 1.0 - (1.0 - morph_raw).powi(3);

            let count = filtered_indices.len();
            let target_accent = if count > 0 && cfg.dynamic_accent {
                let ci = wrap_mod(target_index.round() as i32, count);
                all_items[filtered_indices[ci]].accent
            } else {
                [0.48, 0.64, 0.97, 1.0]
            };
            let c_alpha = 1.0 - (-10.0 * dt).exp();
            for k in 0..3 {
                cur_accent[k] += (target_accent[k] - cur_accent[k]) * c_alpha;
            }

            drawn_slots.clear();
            if count > 0 {
                let is_radial_transition =
                    cfg.picker_style == PickerStyle::Radial || prev_style == PickerStyle::Radial;
                let vis_count = visible_slot_count(cfg.picker_style, count).max(
                    if morph_t < 0.99 && !is_radial_transition {
                        visible_slot_count(prev_style, count)
                    } else {
                        0
                    },
                );
                let base_anchor = (smooth_index + 0.5).floor() as i32;
                let frac = smooth_index - base_anchor as f32;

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
                        s,
                        offset,
                        scroll_vel,
                        cx,
                        cy,
                        wf,
                        hf,
                        ui_scale,
                        mouse_x,
                        mouse_y,
                    );
                    let mut pose = if morph_t < 0.999
                        && prev_style != cfg.picker_style
                        && !is_radial_transition
                    {
                        let old_pose = compute_style_pose(
                            prev_style,
                            s,
                            offset,
                            scroll_vel,
                            cx,
                            cy,
                            wf,
                            hf,
                            ui_scale,
                            mouse_x,
                            mouse_y,
                        );
                        CardPose::lerp(old_pose, cur_pose, morph_t)
                    } else {
                        cur_pose
                    };

                    if cfg.picker_style != PickerStyle::Radial && !pose.is_hero {
                        let hw = pose.w * pose.scale * 0.5;
                        let hh = pose.h * pose.scale * 0.5;
                        let dx = mouse_x - pose.x - (mouse_y - pose.y) * pose.skew_x;
                        let dy = mouse_y - pose.y;
                        if dx.abs() <= hw && dy.abs() <= hh {
                            pose.scale *= 1.035;
                            pose.depth_dim = (pose.depth_dim + 0.14).min(1.0);
                            pose.opacity = (pose.opacity + 0.14).min(1.0);
                        }
                    }

                    drawn_slots.push(DrawnSlot { pose, item_idx, rel_step: rel });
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

            let bg_dim = if cfg.picker_style == PickerStyle::Tunnel {
                0.58
            } else if cfg.picker_style == PickerStyle::Radial {
                0.28
            } else if cfg.picker_style.is_fullscreen() {
                cfg.dim_opacity.clamp(0.18, 0.65)
            } else {
                0.0
            };
            if bg_dim > 0.005 || cfg.picker_style == PickerStyle::Tunnel {
                let bg_cb = CardCB {
                    viewport_size: [wf, hf],
                    center_px: [cx, cy],
                    half_size_px: [wf * 0.225, hf * 0.235],
                    uv_scale: [1.0, 1.0],
                    rotation_rad: 0.0,
                    skew_x: 0.0,
                    tilt_y: 0.0,
                    corner_rad_px: 0.0,
                    opacity: bg_dim * open_ease,
                    border_px: 0.0,
                    glow_strength: 0.0,
                    shape_kind: 0.0,
                    border_color: [1.0, 1.0, 1.0, 1.0],
                    wedge_pivot_px: [radial_pivot_x, radial_pivot_y],
                    wedge_center_rad: 0.0,
                    wedge_half_rad: 0.0,
                    hub_radius_px: radial_hub_r,
                    pass_mode: 1.0,
                    velocity: 0.0,
                    depth_dim: 1.0,
                    rgb_split: 0.0,
                    shadow_strength: 0.0,
                    flip_v: 0.0,
                    tunnel_mode: if cfg.picker_style == PickerStyle::Tunnel { 1.0 } else { 0.0 },
                };
                ctx.UpdateSubresource(&cb, 0, None, &bg_cb as *const _ as *const _, 0, 0);
                ctx.PSSetShaderResources(0, Some(&[Some(dummy_srv.clone())]));
                ctx.Draw(4, 0);
            }

            let liquid_split = if cfg.picker_style == PickerStyle::Liquid { 1.0 } else { 0.0 };
            for ds in &drawn_slots {
                let it = &all_items[ds.item_idx];
                let p = ds.pose;
                let final_scale = p.scale * (0.94 + 0.06 * open_ease);
                let half_w = (p.w * final_scale * 0.5).max(8.0);
                let half_h = (p.h * final_scale * 0.5).max(8.0);

                let (tex_srv, uv_sc) = if let Some(ref srv) = it.srv {
                    let uv = if p.shape > 2.5 {
                        uv_scale_uniform_to_fill(w, h, it.img_w, it.img_h)
                    } else {
                        uv_scale_uniform_to_fill((half_w * 2.0) as u32, (half_h * 2.0) as u32, it.img_w, it.img_h)
                    };
                    (srv.clone(), uv)
                } else {
                    (placeholder_srv.clone(), [1.0, 1.0])
                };

                let border_col = if cfg.picker_style == PickerStyle::Coverflow && p.is_hero {
                    [cur_accent[0], cur_accent[1], cur_accent[2], 0.92]
                } else if p.is_hero {
                    [1.0, 1.0, 1.0, 0.90]
                } else {
                    [1.0, 1.0, 1.0, 0.14]
                };

                if cfg.picker_style == PickerStyle::Coverflow {
                    let refl_cb = CardCB {
                        viewport_size: [wf, hf],
                        center_px: [p.x, p.y + half_h * 2.0 + 4.0],
                        half_size_px: [half_w, half_h],
                        uv_scale: uv_sc,
                        rotation_rad: 0.0,
                        skew_x: 0.0,
                        tilt_y: p.tilt_y,
                        corner_rad_px: p.corner_rad,
                        opacity: p.opacity * open_ease,
                        border_px: 0.0,
                        glow_strength: 0.0,
                        shape_kind: 0.0,
                        border_color: [0.0, 0.0, 0.0, 0.0],
                        wedge_pivot_px: [0.0, 0.0],
                        wedge_center_rad: 0.0,
                        wedge_half_rad: 0.0,
                        hub_radius_px: 0.0,
                        pass_mode: 0.0,
                        velocity: 0.0,
                        depth_dim: p.depth_dim * 0.85,
                        rgb_split: 0.0,
                        shadow_strength: 0.0,
                        flip_v: 1.0,
                        tunnel_mode: 0.0,
                    };
                    ctx.UpdateSubresource(&cb, 0, None, &refl_cb as *const _ as *const _, 0, 0);
                    ctx.PSSetShaderResources(0, Some(&[Some(tex_srv.clone())]));
                    ctx.Draw(4, 0);
                }

                let card_cb = CardCB {
                    viewport_size: [wf, hf],
                    center_px: [p.x, p.y],
                    half_size_px: [half_w, half_h],
                    uv_scale: uv_sc,
                    rotation_rad: p.rot.to_radians(),
                    skew_x: p.skew_x,
                    tilt_y: p.tilt_y,
                    corner_rad_px: p.corner_rad,
                    opacity: p.opacity * open_ease,
                    border_px: p.border_px,
                    glow_strength: p.glow,
                    shape_kind: p.shape,
                    border_color: border_col,
                    wedge_pivot_px: [radial_pivot_x, radial_pivot_y],
                    wedge_center_rad: p.wedge_center,
                    wedge_half_rad: p.wedge_half,
                    hub_radius_px: radial_hub_r,
                    pass_mode: 0.0,
                    velocity: scroll_vel,
                    depth_dim: p.depth_dim,
                    rgb_split: liquid_split,
                    shadow_strength: if p.shape > 2.5 {
                        0.0
                    } else if p.is_hero {
                        0.45
                    } else {
                        0.28
                    },
                    flip_v: 0.0,
                    tunnel_mode: 0.0,
                };
                ctx.UpdateSubresource(&cb, 0, None, &card_cb as *const _ as *const _, 0, 0);
                ctx.PSSetShaderResources(0, Some(&[Some(tex_srv)]));
                ctx.Draw(4, 0);
            }

            if cfg.picker_style == PickerStyle::Radial {
                let hub_cb = CardCB {
                    viewport_size: [wf, hf],
                    center_px: [cx, cy],
                    half_size_px: [wf * 0.5, hf * 0.5],
                    uv_scale: [1.0, 1.0],
                    rotation_rad: 0.0,
                    skew_x: 0.0,
                    tilt_y: 0.0,
                    corner_rad_px: 0.0,
                    opacity: open_ease,
                    border_px: 0.0,
                    glow_strength: 0.0,
                    shape_kind: 0.0,
                    border_color: [1.0, 1.0, 1.0, 1.0],
                    wedge_pivot_px: [radial_pivot_x, radial_pivot_y],
                    wedge_center_rad: 0.0,
                    wedge_half_rad: 0.0,
                    hub_radius_px: radial_hub_r,
                    pass_mode: 2.0,
                    velocity: 0.0,
                    depth_dim: 1.0,
                    rgb_split: 0.0,
                    shadow_strength: 0.0,
                    flip_v: 0.0,
                    tunnel_mode: 0.0,
                };
                ctx.UpdateSubresource(&cb, 0, None, &hub_cb as *const _ as *const _, 0, 0);
                ctx.PSSetShaderResources(0, Some(&[Some(dummy_srv.clone())]));
                ctx.Draw(4, 0);
            }

            ctx.OMSetRenderTargets(None, None);
            ctx.Flush();

            brush_pill.SetColor(&D2D1_COLOR_F { r: 0.04, g: 0.045, b: 0.068, a: 0.82 * open_ease });
            brush_hint_pill.SetColor(&D2D1_COLOR_F { r: 0.04, g: 0.045, b: 0.068, a: 0.68 * open_ease });
            brush_text.SetColor(&D2D1_COLOR_F { r: 0.96, g: 0.97, b: 1.0, a: 0.96 * open_ease });
            brush_muted.SetColor(&D2D1_COLOR_F { r: 0.72, g: 0.76, b: 0.84, a: 0.88 * open_ease });
            brush_accent.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.22 * open_ease });

            d2d_rt.BeginDraw();

            if cfg.picker_style == PickerStyle::Radial && count > 0 {
                let ci = wrap_mod(target_index.round() as i32, count);
                let num_s = format!("{}", ci + 1);
                let tot_s = format!("{count}");
                let num_r = D2D_RECT_F {
                    left: radial_pivot_x - radial_hub_r + 6.0,
                    top: radial_pivot_y - 30.0,
                    right: radial_pivot_x - 8.0,
                    bottom: radial_pivot_y + 10.0,
                };
                let tot_r = D2D_RECT_F {
                    left: radial_pivot_x - radial_hub_r + 6.0,
                    top: radial_pivot_y + 8.0,
                    right: radial_pivot_x - 8.0,
                    bottom: radial_pivot_y + 32.0,
                };
                let num_w: Vec<u16> = num_s.encode_utf16().collect();
                let tot_w: Vec<u16> = tot_s.encode_utf16().collect();
                d2d_rt.DrawText(&num_w, &fmt_dial_big, &num_r, &brush_text, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                d2d_rt.DrawText(&tot_w, &fmt_hint, &tot_r, &brush_muted, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
            }

            let caption = if let Some(ref dl) = download_status {
                dl.clone()
            } else if count > 0 {
                let ci = wrap_mod(target_index.round() as i32, count);
                let it = &all_items[filtered_indices[ci]];
                let star = if !it.is_online && cfg.is_favorite(&it.full_path.to_string_lossy()) { "★ " } else { "" };
                if it.resolution_label.is_empty() {
                    format!("{}{}  ·  {} / {}", star, it.name, ci + 1, count)
                } else {
                    format!("{}{}  ·  {}  ·  {} / {}", star, it.name, it.resolution_label, ci + 1, count)
                }
            } else {
                match &load_state {
                    LoadState::Loading => match cfg.source_mode {
                        SourceMode::Local => "Loading wallpapers...".into(),
                        SourceMode::Wallhaven => format!("Loading Wallhaven ({})...", cfg.wallhaven_sorting),
                    },
                    LoadState::Error(msg) => format!("{msg}  ·  R Retry · C Settings"),
                    LoadState::Empty | LoadState::Ready => {
                        if !search_query.is_empty() {
                            "No matching wallpapers — press Esc to clear search".into()
                        } else {
                            "No wallpapers found — press C to choose a folder".into()
                        }
                    }
                }
            };

            let cap_top = match cfg.picker_style {
                PickerStyle::Orbit => (cy + hf * 0.28 + 34.0).min(hf - 92.0),
                PickerStyle::Cards | PickerStyle::Slant | PickerStyle::Liquid | PickerStyle::Strip => {
                    (cy + hf * 0.19 + 34.0).min(hf - 92.0)
                }
                PickerStyle::Coverflow => (cy + hf * 0.21 + 36.0).min(hf - 92.0),
                _ => hf - 90.0,
            };

            let cap_chars = caption.chars().count();
            let cap_w = (cap_chars as f32 * 8.4 + 44.0).clamp(220.0, (wf - 48.0).min(760.0));
            let cap_rect = D2D_RECT_F {
                left: cx - cap_w * 0.5,
                top: cap_top,
                right: cx + cap_w * 0.5,
                bottom: cap_top + 32.0,
            };
            d2d_rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: cap_rect, radiusX: 11.0, radiusY: 11.0 },
                &brush_pill,
            );
            d2d_rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: cap_rect, radiusX: 11.0, radiusY: 11.0 },
                &brush_accent,
                1.0,
                None,
            );
            let cap_wide: Vec<u16> = caption.encode_utf16().collect();
            d2d_rt.DrawText(
                &cap_wide,
                &fmt_title,
                &cap_rect,
                &brush_text,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            let src_lbl = match cfg.source_mode {
                SourceMode::Local => "Local",
                SourceMode::Wallhaven => "Wallhaven",
            };
            let mon_hint = if mon_count > 1 {
                if cfg.target_monitor < 0 { "  ·  M All" } else { "  ·  M Single" }
            } else {
                ""
            };
            let hint_str = format!(
                "← → browse  ·  Enter set  ·  T {}  ·  S {}  ·  H Fullscreen  ·  W {}{}  ·  V ★  ·  C Settings  ·  Esc",
                cfg.transition.name(),
                cfg.picker_style.name(),
                src_lbl,
                mon_hint
            );
            let hint_w = (hint_str.chars().count() as f32 * 6.6 + 32.0).clamp(480.0, wf - 40.0);
            let hint_rect = D2D_RECT_F {
                left: cx - hint_w * 0.5,
                top: cap_top + 40.0,
                right: cx + hint_w * 0.5,
                bottom: cap_top + 66.0,
            };
            d2d_rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: hint_rect, radiusX: 9.0, radiusY: 9.0 },
                &brush_hint_pill,
            );
            let hint_wide: Vec<u16> = hint_str.encode_utf16().collect();
            d2d_rt.DrawText(
                &hint_wide,
                &fmt_hint,
                &hint_rect,
                &brush_muted,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            if is_searching {
                let s_txt = format!("⌕  {}  (Enter)", search_query);
                let sw = (s_txt.chars().count() as f32 * 8.6 + 48.0).clamp(220.0, 520.0);
                let sr = D2D_RECT_F { left: cx - sw * 0.5, top: 32.0, right: cx + sw * 0.5, bottom: 66.0 };
                d2d_rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: sr, radiusX: 15.0, radiusY: 15.0 }, &brush_pill);
                d2d_rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: sr, radiusX: 15.0, radiusY: 15.0 }, &brush_accent, 1.3, None);
                let s_w: Vec<u16> = s_txt.encode_utf16().collect();
                d2d_rt.DrawText(&s_w, &fmt_title, &sr, &brush_text, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
            } else if now < toast_until && !toast_text.is_empty() {
                let tw = (toast_text.chars().count() as f32 * 8.6 + 42.0).clamp(160.0, (wf - 64.0).min(620.0));
                let tr = D2D_RECT_F { left: cx - tw * 0.5, top: 32.0, right: cx + tw * 0.5, bottom: 64.0 };
                d2d_rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: tr, radiusX: 14.0, radiusY: 14.0 }, &brush_pill);
                d2d_rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: tr, radiusX: 14.0, radiusY: 14.0 }, &brush_accent, 1.1, None);
                let t_w: Vec<u16> = toast_text.encode_utf16().collect();
                d2d_rt.DrawText(&t_w, &fmt_title, &tr, &brush_text, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
            }

            let _ = d2d_rt.EndDraw(None, None);
            let _ = swap.Present(1, DXGI_PRESENT(0));
        }

        // Cancel background workers cleanly before dropping picker GPU resources.
        source_gen.fetch_add(1, Ordering::AcqRel);
        let _ = ShowWindow(hwnd, SW_HIDE);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = DestroyWindow(hwnd);

        drop(all_items);
        drop(d2d_rt);
        drop(dxgi_surface);
        drop(d2d_factory);
        drop(rtv);
        drop(back);
        drop(dcomp_visual);
        drop(dcomp_target);
        drop(dcomp);
        drop(swap);

        let pre_new = predecoded_new_slot.lock().ok().and_then(|mut g| g.take());
        let pre_old = predecoded_old_slot.lock().ok().and_then(|mut g| g.take());

        if let Some(path) = chosen_local {
            PickerExitAction::ApplyLocal {
                path,
                d3d: (dev, ctx, factory),
                predecoded_new: pre_new,
                predecoded_old: pre_old,
            }
        } else if chosen_random {
            drop(dev);
            drop(ctx);
            drop(factory);
            PickerExitAction::Random
        } else if chosen_settings {
            drop(dev);
            drop(ctx);
            drop(factory);
            PickerExitAction::OpenSettings
        } else {
            drop(dev);
            drop(ctx);
            drop(factory);
            PickerExitAction::None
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
        PickerStyle::Strip => 5,
        PickerStyle::Orbit => 7,
        PickerStyle::Fan | PickerStyle::Deck | PickerStyle::Flow | PickerStyle::Liquid | PickerStyle::Cascade => 9,
        PickerStyle::Slant | PickerStyle::Cards | PickerStyle::Coverflow | PickerStyle::Tunnel | PickerStyle::Radial => 11,
        PickerStyle::Spiral | PickerStyle::Fisheye => 15,
        PickerStyle::Hexagons => 19,
    };
    POOL_SIZE.min(desired).min(count.max(1))
}

fn radial_wedge_edge_angle(u: f32) -> f32 {
    let s = u.signum();
    let a = u.abs();
    std::f32::consts::PI + s * (0.64 * a.powf(0.76) + 0.14 * a)
}

#[allow(clippy::too_many_arguments)]
fn compute_style_pose(
    style: PickerStyle,
    slot_idx: usize,
    offset: f32,
    scroll_vel: f32,
    cx: f32,
    cy: f32,
    stage_w: f32,
    stage_h: f32,
    s: f32,
    mouse_x: f32,
    mouse_y: f32,
) -> CardPose {
    let abs_off = offset.abs();
    let focus = (-(offset * offset) * 2.35).exp();
    let is_hero = abs_off < 0.48;

    match style {
        PickerStyle::Orbit => {
            let hero_w = (stage_w * 0.178).clamp(240.0, 460.0);
            let hero_h = (stage_h * 0.54).clamp(420.0, 790.0);
            let theta = offset * 0.58;
            let cos_t = theta.cos().max(0.0);
            let sin_t = theta.sin();
            let scale = (0.70 + 0.30 * cos_t.powf(0.85)).clamp(0.62, 1.0);
            let op = if abs_off < 1.35 {
                (1.0 - (abs_off * 0.08)).clamp(0.82, 1.0)
            } else {
                (1.0 - (abs_off - 1.0) * 0.62).clamp(0.0, 0.82)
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
                corner_rad: 0.0,
                border_px: 0.0,
                glow: 0.0,
                opacity: op,
                depth_dim: (0.48 + 0.52 * cos_t.powf(1.3)).clamp(0.45, 1.0),
                z: 200 - (abs_off * 40.0) as i32,
                shape: 0.0,
                wedge_center: 0.0,
                wedge_half: 0.0,
                is_hero,
            }
        }
        PickerStyle::Cards => {
            let hero_w = (stage_w * 0.355).clamp(480.0, 920.0);
            let slice_w = (stage_w * 0.056).clamp(76.0, 145.0);
            let gap = 12.0 * s;
            let h = (stage_h * 0.355).clamp(320.0, 520.0);
            CardPose {
                x: cx + offset * (slice_w + gap) + (hero_w - slice_w) * 0.5 * (offset * 1.75).tanh(),
                y: cy,
                w: slice_w + (hero_w - slice_w) * focus,
                h,
                scale: 1.0,
                rot: 0.0,
                skew_x: 0.0,
                tilt_y: 0.0,
                corner_rad: 12.0 * s,
                border_px: if is_hero { 1.6 } else { 0.0 },
                glow: 0.0,
                opacity: (1.0 - (abs_off - 3.5).max(0.0) * 0.35).clamp(0.25, 1.0),
                depth_dim: (0.64 + 0.36 * focus).clamp(0.62, 1.0),
                z: 200 - (abs_off * 20.0) as i32,
                shape: 0.0,
                wedge_center: 0.0,
                wedge_half: 0.0,
                is_hero,
            }
        }
        PickerStyle::Slant => {
            let hero_w = (stage_w * 0.375).clamp(500.0, 960.0);
            let slice_w = (stage_w * 0.068).clamp(90.0, 175.0);
            let gap = 8.0 * s;
            let h = (stage_h * 0.355).clamp(320.0, 520.0);
            CardPose {
                x: cx + offset * (slice_w + gap) + (hero_w - slice_w) * 0.5 * (offset * 1.75).tanh(),
                y: cy,
                w: slice_w + (hero_w - slice_w) * focus,
                h,
                scale: 1.0,
                rot: 0.0,
                skew_x: -0.32,
                tilt_y: 0.0,
                corner_rad: 0.0,
                border_px: if is_hero { 1.6 } else { 0.0 },
                glow: 0.0,
                opacity: (1.0 - (abs_off - 3.8).max(0.0) * 0.35).clamp(0.28, 1.0),
                depth_dim: (0.62 + 0.38 * focus).clamp(0.60, 1.0),
                z: 200 - (abs_off * 20.0) as i32,
                shape: 0.0,
                wedge_center: 0.0,
                wedge_half: 0.0,
                is_hero,
            }
        }
        PickerStyle::Coverflow => {
            let sign = offset.signum();
            let hero_w = (stage_w * 0.285).clamp(420.0, 740.0);
            let hero_h = (stage_h * 0.295).clamp(260.0, 440.0);
            CardPose {
                x: cx + sign * (hero_w * 0.58 * abs_off.min(1.0) + (abs_off - 1.0).max(0.0) * (hero_w * 0.24)),
                y: cy - 18.0 * s,
                w: hero_w * (0.48 + 0.52 * focus),
                h: hero_h,
                scale: 0.80 + 0.20 * (-abs_off * 0.55).exp(),
                rot: 0.0,
                skew_x: 0.0,
                tilt_y: -sign * (abs_off.min(1.2) * 1.05),
                corner_rad: 10.0 * s,
                border_px: if is_hero { 1.8 } else { 0.0 },
                glow: if is_hero { 0.25 } else { 0.0 },
                opacity: (1.0 - abs_off * 0.12).clamp(0.32, 1.0),
                depth_dim: (0.55 + 0.45 * (-abs_off * 0.65).exp()).clamp(0.50, 1.0),
                z: 220 - (abs_off * 30.0) as i32,
                shape: 0.0,
                wedge_center: 0.0,
                wedge_half: 0.0,
                is_hero,
            }
        }
        PickerStyle::Liquid => {
            let vel_bend = (scroll_vel * 0.022).clamp(-0.22, 0.22);
            let hero_w = (stage_w * 0.39).clamp(500.0, 980.0);
            let slice_w = (stage_w * 0.075).clamp(95.0, 190.0);
            let h = (stage_h * 0.36).clamp(320.0, 520.0);
            CardPose {
                x: cx + offset * (slice_w + 18.0 * s) + (hero_w - slice_w) * 0.48 * (offset * 1.55).tanh(),
                y: cy + (offset * 0.6).sin() * 14.0 * s,
                w: slice_w + (hero_w - slice_w) * focus,
                h: h * (0.86 + 0.14 * focus),
                scale: 1.0,
                rot: vel_bend * 8.0,
                skew_x: -0.28 - vel_bend,
                tilt_y: 0.0,
                corner_rad: 14.0 * s,
                border_px: if is_hero { 1.6 } else { 0.0 },
                glow: 0.0,
                opacity: (0.16 + 0.84 * (-abs_off * 0.62).exp()).clamp(0.14, 1.0),
                depth_dim: (0.60 + 0.40 * focus).clamp(0.58, 1.0),
                z: 200 - (abs_off * 25.0) as i32,
                shape: 0.0,
                wedge_center: 0.0,
                wedge_half: 0.0,
                is_hero,
            }
        }
        PickerStyle::Radial => {
            let a0 = radial_wedge_edge_angle(offset - 0.5);
            let a1 = radial_wedge_edge_angle(offset + 0.5);
            let center_ang = (a0 + a1) * 0.5;
            let half_ang = ((a1 - a0) * 0.5).abs().max(0.02);
            CardPose {
                x: cx,
                y: cy,
                w: stage_w,
                h: stage_h,
                scale: 1.0,
                rot: 0.0,
                skew_x: 0.0,
                tilt_y: 0.0,
                corner_rad: 0.0,
                border_px: 0.0,
                glow: 0.0,
                opacity: 1.0,
                depth_dim: if is_hero { 1.0 } else { (0.76 - abs_off * 0.06).clamp(0.46, 0.80) },
                z: 200 - (abs_off * 10.0) as i32,
                shape: 3.0,
                wedge_center: center_ang,
                wedge_half: half_ang,
                is_hero,
            }
        }
        PickerStyle::Tunnel => {
            let depth = abs_off;
            let side = offset.signum();
            let hero_w = stage_w * 0.45;
            let hero_h = stage_h * 0.47;
            if is_hero {
                CardPose {
                    x: cx + offset * 260.0 * s,
                    y: cy,
                    w: hero_w,
                    h: hero_h,
                    scale: 1.0 - depth * 0.18,
                    rot: 0.0,
                    skew_x: 0.0,
                    tilt_y: -offset * 0.45,
                    corner_rad: 12.0 * s,
                    border_px: 2.0,
                    glow: 0.35,
                    opacity: 1.0,
                    depth_dim: 1.0,
                    z: 260,
                    shape: 0.0,
                    wedge_center: 0.0,
                    wedge_half: 0.0,
                    is_hero: true,
                }
            } else {
                let persp = 0.72f32.powf((depth - 1.0).max(0.0));
                CardPose {
                    x: cx + side * (stage_w * 0.34 + (1.0 - persp) * 140.0 * s),
                    y: cy - 12.0 * s,
                    w: hero_w * 0.42 * persp,
                    h: hero_h * 0.56 * persp,
                    scale: 1.0,
                    rot: 0.0,
                    skew_x: 0.0,
                    tilt_y: side * 1.35,
                    corner_rad: 4.0 * s,
                    border_px: 0.8,
                    glow: 0.0,
                    opacity: (0.85 - (depth - 1.0) * 0.18).clamp(0.18, 0.85),
                    depth_dim: (0.72 * persp).clamp(0.32, 0.78),
                    z: 220 - (depth * 30.0) as i32,
                    shape: 0.0,
                    wedge_center: 0.0,
                    wedge_half: 0.0,
                    is_hero: false,
                }
            }
        }
        PickerStyle::Fan => CardPose {
            x: cx + offset * 175.0 * s,
            y: cy + (offset * offset) * 20.0 * s - 16.0 * focus * s,
            w: 330.0 * s,
            h: 260.0 * s,
            scale: 0.84 + 0.24 * focus,
            rot: offset * 8.4,
            skew_x: 0.0,
            tilt_y: 0.0,
            corner_rad: 12.0 * s,
            border_px: if is_hero { 1.6 } else { 0.0 },
            glow: 0.0,
            opacity: (1.0 - abs_off * 0.12).clamp(0.35, 1.0),
            depth_dim: (0.66 + 0.34 * focus).clamp(0.62, 1.0),
            z: 200 - (abs_off * 20.0) as i32,
            shape: 0.0,
            wedge_center: 0.0,
            wedge_half: 0.0,
            is_hero,
        },
        PickerStyle::Strip => CardPose {
            x: cx + offset * 465.0 * s,
            y: cy,
            w: 445.0 * s,
            h: 262.0 * s,
            scale: 0.84 + 0.24 * focus,
            rot: 0.0,
            skew_x: 0.0,
            tilt_y: 0.0,
            corner_rad: 12.0 * s,
            border_px: if is_hero { 1.6 } else { 0.0 },
            glow: 0.0,
            opacity: (1.0 - abs_off * 0.24).clamp(0.32, 1.0),
            depth_dim: (0.66 + 0.34 * focus).clamp(0.62, 1.0),
            z: 200 - (abs_off * 20.0) as i32,
            shape: 0.0,
            wedge_center: 0.0,
            wedge_half: 0.0,
            is_hero,
        },
        PickerStyle::Deck => CardPose {
            x: cx + offset * 108.0 * s,
            y: cy + abs_off * 6.0 * s,
            w: 470.0 * s,
            h: 274.0 * s,
            scale: (1.05 - abs_off * 0.11).max(0.55),
            rot: 0.0,
            skew_x: 0.0,
            tilt_y: -offset.signum() * abs_off.min(1.0) * 0.45,
            corner_rad: 12.0 * s,
            border_px: if is_hero { 1.6 } else { 0.0 },
            glow: 0.0,
            opacity: (1.0 - abs_off * 0.18).clamp(0.24, 1.0),
            depth_dim: (0.55 + 0.45 * (-abs_off * 0.7).exp()).clamp(0.50, 1.0),
            z: 200 - (abs_off * 30.0) as i32,
            shape: 0.0,
            wedge_center: 0.0,
            wedge_half: 0.0,
            is_hero,
        },
        PickerStyle::Flow => CardPose {
            x: cx + offset * 258.0 * s,
            y: cy + (offset * 0.95).sin() * 62.0 * s - 12.0 * focus * s,
            w: 382.0 * s,
            h: 228.0 * s,
            scale: 0.72 + 0.42 * focus,
            rot: (offset * 0.95).cos() * 5.0 * abs_off.min(1.0),
            skew_x: 0.0,
            tilt_y: 0.0,
            corner_rad: 12.0 * s,
            border_px: if is_hero { 1.6 } else { 0.0 },
            glow: 0.0,
            opacity: (1.0 - abs_off * 0.16).clamp(0.28, 1.0),
            depth_dim: (0.62 + 0.38 * focus).clamp(0.60, 1.0),
            z: 200 - (abs_off * 20.0) as i32,
            shape: 0.0,
            wedge_center: 0.0,
            wedge_half: 0.0,
            is_hero,
        },
        PickerStyle::Cascade => CardPose {
            x: cx + offset * 188.0 * s,
            y: cy + offset * 52.0 * s,
            w: 440.0 * s,
            h: 254.0 * s,
            scale: 0.66 + 0.44 * focus,
            rot: 0.0,
            skew_x: -0.14,
            tilt_y: 0.0,
            corner_rad: 10.0 * s,
            border_px: if is_hero { 1.6 } else { 0.0 },
            glow: 0.0,
            opacity: (1.0 - abs_off * 0.17).clamp(0.24, 1.0),
            depth_dim: (0.58 + 0.42 * focus).clamp(0.56, 1.0),
            z: 200 - (abs_off * 25.0) as i32,
            shape: 0.0,
            wedge_center: 0.0,
            wedge_half: 0.0,
            is_hero,
        },
        PickerStyle::Hexagons => {
            let (q, r) = HEX_COORDS[slot_idx.min(HEX_COORDS.len() - 1)];
            let (qf, rf) = (q as f32, r as f32);
            let hex_r = 84.0 * s;
            let dist = (qf * qf + rf * rf + qf * rf).sqrt();
            let px = cx + (qf + rf * 0.5) * (hex_r * 1.84);
            let py = cy + rf * (hex_r * 1.60);
            let md = ((mouse_x - px).hypot(mouse_y - py) / (220.0 * s)).min(2.5);
            let hover_boost = 0.18 * (-(md * md) * 1.8).exp();
            CardPose {
                x: px,
                y: py,
                w: hex_r * 1.98,
                h: hex_r * 1.98,
                scale: if slot_idx == 0 { 1.15 } else { (1.0 - dist * 0.08 + hover_boost).max(0.76) },
                rot: 0.0,
                skew_x: 0.0,
                tilt_y: 0.0,
                corner_rad: 0.0,
                border_px: if slot_idx == 0 { 2.0 } else { 0.8 },
                glow: if slot_idx == 0 { 0.25 } else { 0.0 },
                opacity: if slot_idx == 0 { 1.0 } else { (0.94 - dist * 0.16 + hover_boost).clamp(0.45, 1.0) },
                depth_dim: if slot_idx == 0 { 1.0 } else { (0.86 - dist * 0.10 + hover_boost).clamp(0.65, 1.0) },
                z: if slot_idx == 0 { 250 } else { 180 - (dist * 20.0) as i32 + (hover_boost * 80.0) as i32 },
                shape: 1.0,
                wedge_center: 0.0,
                wedge_half: 0.0,
                is_hero: slot_idx == 0,
            }
        }
        PickerStyle::Spiral => {
            let arm_t = abs_off;
            let sign = if offset >= 0.0 { 1.0 } else { -1.0 };
            let angle = arm_t * 0.88 + if sign < 0.0 { std::f32::consts::PI } else { 0.0 };
            let radius = (arm_t * 78.0 + (1.0 - focus) * 115.0) * s;
            let d = (148.0 + 112.0 * focus - arm_t * 7.5).clamp(80.0, 265.0) * s;
            CardPose {
                x: cx + angle.cos() * radius * 1.32,
                y: cy + angle.sin() * radius * 0.78,
                w: d,
                h: d,
                scale: 1.0 + 0.06 * focus,
                rot: 0.0,
                skew_x: 0.0,
                tilt_y: 0.0,
                corner_rad: 0.0,
                border_px: if is_hero { 2.0 } else { 0.8 },
                glow: if is_hero { 0.25 } else { 0.0 },
                opacity: (1.0 - arm_t * 0.10).clamp(0.32, 1.0),
                depth_dim: (0.64 + 0.36 * focus).clamp(0.60, 1.0),
                z: 250 - (arm_t * 25.0) as i32,
                shape: 2.0,
                wedge_center: 0.0,
                wedge_half: 0.0,
                is_hero,
            }
        }
        PickerStyle::Fisheye => {
            let rel = slot_to_rel_step(slot_idx);
            let grid_lin = rel + 7;
            let col = ((grid_lin % 5) - 2) as f32;
            let row = ((grid_lin / 5) - 1) as f32;
            let base_w = 256.0 * s;
            let base_h = 154.0 * s;
            let gx = cx + col * (base_w + 18.0 * s);
            let gy = cy + row * (base_h + 18.0 * s);
            let focus_x = if mouse_x > 0.0 { mouse_x } else { cx };
            let focus_y = if mouse_y > 0.0 { mouse_y } else { cy };
            let mdist = (gx - focus_x).hypot(gy - focus_y) / (280.0 * s);
            let mag = 1.0 + 0.34 * (-(mdist * mdist) * 1.1).exp();
            let push = 1.0 + 0.055 * (-(mdist * mdist) * 0.5).exp();
            CardPose {
                x: cx + col * (base_w + 18.0 * s) * push,
                y: cy + row * (base_h + 18.0 * s) * push,
                w: base_w,
                h: base_h,
                scale: mag * if slot_idx == 0 { 1.05 } else { 0.94 },
                rot: 0.0,
                skew_x: 0.0,
                tilt_y: 0.0,
                corner_rad: 10.0 * s,
                border_px: if slot_idx == 0 { 1.8 } else { 0.0 },
                glow: 0.0,
                opacity: if slot_idx == 0 { 1.0 } else { (0.72 + 0.28 * (-(mdist * mdist) * 0.8).exp()).clamp(0.55, 1.0) },
                depth_dim: if slot_idx == 0 { 1.0 } else { (0.74 + 0.26 * (-(mdist * mdist) * 0.9).exp()).clamp(0.68, 1.0) },
                z: if slot_idx == 0 { 250 } else { 150 + (mag * 60.0) as i32 },
                shape: 0.0,
                wedge_center: 0.0,
                wedge_half: 0.0,
                is_hero: slot_idx == 0,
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
            glow_strength: 0.0,
            shape_kind: 0.0,
            border_color: [1.0, 1.0, 1.0, 1.0],
            wedge_pivot_px: [0.0, 0.0],
            wedge_center_rad: 0.0,
            wedge_half_rad: 0.0,
            hub_radius_px: 0.0,
            pass_mode: 0.0,
            velocity: 0.0,
            depth_dim: 1.0,
            rgb_split: 0.0,
            shadow_strength: 0.0,
            flip_v: 0.0,
            tunnel_mode: 0.0,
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
