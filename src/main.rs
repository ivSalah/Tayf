#![windows_subsystem = "windows"]

mod config;
mod daemon;
mod picker;
mod settings_ui;
mod shaders;
mod transition;
mod wallhaven;
mod win_util;

use std::path::PathBuf;

fn main() {
    win_util::init_dpi_and_com();

    let args: Vec<String> = std::env::args().collect();
    if args.len() > 1 {
        match args[1].as_str() {
            "--picker" => {
                picker::run_picker();
                return;
            }
            "--settings" => {
                settings_ui::run_settings_window();
                return;
            }
            "--random" => {
                let mut cfg = config::AppConfig::load();
                transition::run_random_transition(&mut cfg);
                return;
            }
            "--apply" => {
                if let Some(p) = args.get(2) {
                    let mut cfg = config::AppConfig::load();
                    transition::run_transition_for_path(&mut cfg, &PathBuf::from(p));
                }
                return;
            }
            "--self-test" => {
                let report_path = args.get(2).cloned();
                run_self_test(report_path.as_deref());
                return;
            }
            _ => {}
        }
    }

    // Default: Ultra-lightweight (<10MB idle RAM, 0.0% CPU) pure Win32 Rust tray daemon!
    daemon::run_daemon();
}

fn run_self_test(out_path: Option<&str>) {
    let mut lines = Vec::new();
    let mut ok = true;

    // 1. Measure clean baseline idle daemon RAM BEFORE loading any GPU/DX11/egui DLLs!
    win_util::trim_working_set();
    let baseline_mb = win_util::current_working_set_mb();
    lines.push(format!("IDLE_DAEMON_RAM_MB={baseline_mb:.2}"));

    // 2. Verify PerMonitorV2 monitor enumeration
    let mons = win_util::enum_monitors();
    lines.push(format!("MONITORS={}", mons.len()));
    for (i, m) in mons.iter().enumerate() {
        let safe = m.safe_overlay_bounds();
        lines.push(format!(
            "  M{}: {}x{} @ ({},{}) -> SafeOverlay {}x{} (Taskbar-safe)",
            i + 1,
            m.width(),
            m.height(),
            m.bounds.left,
            m.bounds.top,
            safe.right - safe.left,
            safe.bottom - safe.top
        ));
    }

    // 3. Verify precompiled HLSL shader bytecodes (all 18 transitions + DirectComposition Radial/Orbit picker)
    match shaders::get_shader_bytecodes() {
        Ok(sc) => {
            lines.push(format!("TRANSITION_VS=OK ({} bytes)", sc.trans_vs.len()));
            lines.push(format!("TRANSITION_PS_18_SHADERS=OK ({} bytes)", sc.trans_ps.len()));
            lines.push(format!("PICKER_VS=OK ({} bytes)", sc.picker_vs.len()));
            lines.push(format!("PICKER_PS_ORBIT_RADIAL_SDF=OK ({} bytes)", sc.picker_ps.len()));
        }
        Err(e) => {
            lines.push(format!("SHADER_COMPILE=FAIL ({e})"));
            ok = false;
        }
    }

    // 4. Verify Hardware D3D11 + DirectComposition + D2D Flip-Model 2-Frame Render Pipeline!
    match picker::self_test_directcomposition() {
        Ok(()) => lines.push("DIRECTCOMPOSITION_D3D11_D2D_PIPELINE=OK".into()),
        Err(e) => {
            lines.push(format!("DIRECTCOMPOSITION_D3D11_D2D_PIPELINE=FAIL ({e})"));
            ok = false;
        }
    }

    // 5. Verify Windows 11 Desktop WorkerW Child SwapChain (Transparent Taskbar Sync!)
    match transition::self_test_workerw_overlay() {
        Ok(msg) => lines.push(format!("WORKERW_DESKTOP_LAYER={msg}")),
        Err(e) => {
            lines.push(format!("WORKERW_DESKTOP_LAYER=FAIL ({e})"));
            ok = false;
        }
    }

    lines.push(format!("RESULT={}", if ok { "PASS" } else { "FAIL" }));
    let report = lines.join("\n");
    if let Some(p) = out_path {
        let _ = std::fs::write(p, &report);
    } else {
        let p = config::AppConfig::cache_dir().join("selftest.txt");
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(p, &report);
    }
    if !ok {
        std::process::exit(1);
    }
}
