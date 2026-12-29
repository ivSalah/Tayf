#![windows_subsystem = "windows"]

mod brand_icon;
mod config;
mod daemon;
mod desktop_clock;
mod i18n;
mod motion;
mod picker;
mod settings_ui;
mod shaders;
mod theme;
mod transition;
mod updater;
mod wallhaven;
mod wallpaper_engine;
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
            "--clock" => {
                desktop_clock::run_desktop_clock();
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
            "--next" | "--prev" => {
                let mut cfg = config::AppConfig::load();
                let list = win_util::list_local_wallpapers(&cfg.wallpaper_folder);
                if !list.is_empty() {
                    let cur_idx = list
                        .iter()
                        .position(|p| p.to_string_lossy().eq_ignore_ascii_case(&cfg.last_wallpaper))
                        .unwrap_or(0);
                    let target_idx = if args[1] == "--next" {
                        (cur_idx + 1) % list.len()
                    } else {
                        (cur_idx + list.len() - 1) % list.len()
                    };
                    transition::run_transition_for_path(&mut cfg, &list[target_idx]);
                }
                return;
            }
            "--we-apply" => {
                if let Some(arg) = args.get(2) {
                    let cfg = config::AppConfig::load();
                    let mons = win_util::enum_monitors();
                    let targets = wallpaper_engine::resolve_we_target_monitors(
                        cfg.we_monitor_mode,
                        cfg.target_monitor,
                        None,
                        None,
                        &mons,
                    );
                    let p = PathBuf::from(arg);
                    if p.is_file() {
                        if let Some(exe) = wallpaper_engine::find_wallpaper_engine_exe(&cfg.we_exe_path) {
                            let _ = wallpaper_engine::apply_wallpaper_engine_monitors(&exe, &p, &targets);
                            let ps = p.to_string_lossy().into_owned();
                            config::AppConfig::update_on_disk(|d| d.last_we_wallpaper = ps);
                        }
                    } else if let Ok((exe, entries)) = wallpaper_engine::scan_wallpaper_engine(
                        &cfg.we_exe_path,
                        true,
                        &cfg.we_custom_thumbs,
                    ) {
                        if let Some(found) = entries
                            .iter()
                            .find(|e| e.id.eq_ignore_ascii_case(arg) || e.title.eq_ignore_ascii_case(arg))
                        {
                            let _ = wallpaper_engine::apply_wallpaper_engine_monitors(
                                &exe,
                                &found.project_json,
                                &targets,
                            );
                            let ps = found.project_json.to_string_lossy().into_owned();
                            config::AppConfig::update_on_disk(|d| d.last_we_wallpaper = ps);
                        }
                    }
                }
                return;
            }
            "--we-pause" => {
                let cfg = config::AppConfig::load();
                let _ = wallpaper_engine::control_wallpaper_engine(&cfg.we_exe_path, "pause");
                return;
            }
            "--we-play" => {
                let cfg = config::AppConfig::load();
                let _ = wallpaper_engine::control_wallpaper_engine(&cfg.we_exe_path, "play");
                return;
            }
            "--we-stop" => {
                let cfg = config::AppConfig::load();
                wallpaper_engine::stop_or_quit_wallpaper_engine_if_running(&cfg.we_exe_path, None, true);
                return;
            }
            "--silent" => {
                daemon::run_daemon(true);
                return;
            }
            "--gpu-helper" => {
                let action = args
                    .iter()
                    .find_map(|a| a.strip_prefix("--action="));
                daemon::run_gpu_helper(action);
                return;
            }
            "--self-test" => {
                let report_path = args.get(2).cloned();
                run_self_test(report_path.as_deref());
                return;
            }
            "--measure-picker" => {
                let report_path = args.get(2).cloned();
                picker::run_measure_picker(report_path.as_deref());
                return;
            }
            "--stress-test" => {
                let report_path = args.get(2).cloned();
                run_stress_test(report_path.as_deref());
                return;
            }
            _ => {}
        }
    }

    daemon::run_daemon(false);
}

fn run_self_test(out_path: Option<&str>) {
    let mut lines = Vec::new();
    let mut ok = true;

    // 1. Report startup process working set before D3D11 loads.
    let startup_mb = win_util::current_working_set_mb();
    lines.push(format!("STARTUP_WORKING_SET_MB={startup_mb:.2}"));

    // 2. Verify PerMonitorV2 monitor enumeration.
    let mons = win_util::enum_monitors();
    lines.push(format!("MONITORS={}", mons.len()));
    for (i, m) in mons.iter().enumerate() {
        let safe = m.safe_overlay_bounds();
        lines.push(format!(
            "  M{}: {}x{} @ ({},{}) -> SafeOverlay {}x{}",
            i + 1,
            m.width(),
            m.height(),
            m.bounds.left,
            m.bounds.top,
            safe.right - safe.left,
            safe.bottom - safe.top
        ));
    }

    // 3. Verify HLSL compile + source-hash keyed disk cache round-trip & mismatch rejection.
    let hash_hex = shaders::shader_source_hash_hex();
    lines.push(format!("SHADER_SOURCE_HASH={hash_hex}"));
    match shaders::get_shader_bytecodes() {
        Ok(sc) => {
            lines.push(format!("TRANSITION_VS=OK ({} bytes)", sc.trans_vs.len()));
            lines.push(format!("TRANSITION_PS=OK ({} bytes)", sc.trans_ps.len()));
            lines.push(format!("PICKER_VS=OK ({} bytes)", sc.picker_vs.len()));
            lines.push(format!("PICKER_PS=OK ({} bytes)", sc.picker_ps.len()));
            lines.push(format!("SHADER_INITIAL_LOAD={}", if sc.loaded_from_cache { "CACHE_HIT" } else { "COMPILED" }));

            let mut wrong_hash = sc.source_hash;
            wrong_hash[0] ^= 0xFF;
            let hit_ok = shaders::load_shader_cache_for_hash(sc.source_hash).is_some();
            let miss_ok = shaders::load_shader_cache_for_hash(wrong_hash).is_none();
            if hit_ok && miss_ok {
                lines.push("SHADER_CACHE_HASH_VALIDATION=OK".into());
            } else {
                lines.push(format!("SHADER_CACHE_HASH_VALIDATION=FAIL (hit={hit_ok}, miss={miss_ok})"));
                ok = false;
            }
        }
        Err(e) => {
            lines.push(format!("SHADER_COMPILE=FAIL ({e})"));
            ok = false;
        }
    }

    // 4. Verify CardCB + PICKER_CARD_HLSL actually draws visible card pixels AND DirectComposition + D2D present cleanly.
    match picker::self_test_directcomposition() {
        Ok(bgra) => lines.push(format!(
            "PICKER_CARD_DRAW_AND_DCOMP=OK (center_bgra=[{},{},{},{}])",
            bgra[0], bgra[1], bgra[2], bgra[3]
        )),
        Err(e) => {
            lines.push(format!("PICKER_CARD_DRAW_AND_DCOMP=FAIL ({e})"));
            ok = false;
        }
    }

    // 5. Verify TransitionCB + TRANSITION_HLSL draws expected blended pixels.
    match transition::self_test_transition_shader() {
        Ok(bgra) => lines.push(format!(
            "TRANSITION_SHADER_DRAW=OK (center_bgra=[{},{},{},{}])",
            bgra[0], bgra[1], bgra[2], bgra[3]
        )),
        Err(e) => {
            lines.push(format!("TRANSITION_SHADER_DRAW=FAIL ({e})"));
            ok = false;
        }
    }

    // 6. Verify Windows 11 Desktop WorkerW Child SwapChain.
    match transition::self_test_workerw_overlay() {
        Ok(msg) => lines.push(format!("WORKERW_DESKTOP_LAYER={msg}")),
        Err(e) => {
            lines.push(format!("WORKERW_DESKTOP_LAYER=FAIL ({e})"));
            ok = false;
        }
    }

    // 7. Verify atomic config diff-merge and corrupt backup in isolated temp folder.
    match config::self_test_config_persistence() {
        Ok(()) => lines.push("CONFIG_ATOMIC_MERGE_AND_BACKUP=OK".into()),
        Err(e) => {
            lines.push(format!("CONFIG_ATOMIC_MERGE_AND_BACKUP=FAIL ({e})"));
            ok = false;
        }
    }

    // 8. Verify single-transition cross-process lock ignores concurrent requests.
    match transition::self_test_transition_lock() {
        Ok(()) => lines.push("TRANSITION_SINGLE_LOCK=OK".into()),
        Err(e) => {
            lines.push(format!("TRANSITION_SINGLE_LOCK=FAIL ({e})"));
            ok = false;
        }
    }

    // 9. Verify startup `--silent` command format and upgrade detection.
    let cmd_ok = win_util::startup_command_for_exe(std::path::Path::new("C:\\App\\wallflow.exe"))
        == "\"C:\\App\\wallflow.exe\" --silent";
    let upg_ok = win_util::needs_silent_upgrade("\"C:\\App\\wallflow.exe\"")
        && !win_util::needs_silent_upgrade("\"C:\\App\\wallflow.exe\" --silent");
    if cmd_ok && upg_ok {
        lines.push("STARTUP_SILENT_UPGRADE_LOGIC=OK".into());
    } else {
        lines.push("STARTUP_SILENT_UPGRADE_LOGIC=FAIL".into());
        ok = false;
    }

    // 10. Verify local wallpaper listing handles >250 files (no silent 250-image cap).
    let tmp_list_dir = config::AppConfig::cache_dir().join("selftest_list_tmp");
    let _ = std::fs::remove_dir_all(&tmp_list_dir);
    let list_res: Result<usize, String> = (|| {
        std::fs::create_dir_all(&tmp_list_dir).map_err(|e| format!("mkdir: {e}"))?;
        for i in 0..300usize {
            let p = tmp_list_dir.join(format!("wall_{i:04}.jpg"));
            std::fs::write(&p, b"").map_err(|e| format!("write: {e}"))?;
        }
        let listed = win_util::list_local_wallpapers(&tmp_list_dir.to_string_lossy());
        Ok(listed.len())
    })();
    let _ = std::fs::remove_dir_all(&tmp_list_dir);
    match list_res {
        Ok(300) => lines.push("LIST_OVER_250_WALLPAPERS=OK (300/300)".into()),
        Ok(n) => {
            lines.push(format!("LIST_OVER_250_WALLPAPERS=FAIL (expected 300, got {n})"));
            ok = false;
        }
        Err(e) => {
            lines.push(format!("LIST_OVER_250_WALLPAPERS=FAIL ({e})"));
            ok = false;
        }
    }

    // 11. Verify shared critically damped spring physics (60–240Hz, zero overshoot, interruptibility)
    //     and Expand cubic-bezier(0.65, 0, 0.35, 1) accuracy.
    match motion::self_test_motion() {
        Ok(()) => lines.push("SHARED_SPRING_AND_EXPAND_CURVE=OK (60/120/144/165/240Hz)".into()),
        Err(e) => {
            lines.push(format!("SHARED_SPRING_AND_EXPAND_CURVE=FAIL ({e})"));
            ok = false;
        }
    }

    // 12. Verify picker chrome (day, date, search, toggle, bottom bar) never overlaps cards at any resolution/DPI.
    match picker::self_test_picker_layout() {
        Ok(()) => lines.push("PICKER_LAYOUT_NO_OVERLAP=OK (12 res/DPI x 3 styles x 2 edge modes)".into()),
        Err(e) => {
            lines.push(format!("PICKER_LAYOUT_NO_OVERLAP=FAIL ({e})"));
            ok = false;
        }
    }

    // 13. Verify embedded Win32 .exe icon resource ID 1 loads cleanly from the binary.
    match win_util::self_test_embedded_exe_icon() {
        Ok((w, h)) => lines.push(format!("EXE_EMBEDDED_ICON=OK ({w}x{h})")),
        Err(e) => {
            lines.push(format!("EXE_EMBEDDED_ICON=FAIL ({e})"));
            ok = false;
        }
    }

    // 14. Verify 5-minute warm D3D11 device cache lifecycle (cold -> park -> warm reuse -> expiry release).
    match transition::self_test_warm_d3d_cache() {
        Ok(()) => lines.push("WARM_D3D_CACHE_LIFECYCLE=OK (TTL=300s)".into()),
        Err(e) => {
            lines.push(format!("WARM_D3D_CACHE_LIFECYCLE=FAIL ({e})"));
            ok = false;
        }
    }

    // 15. Verify Wallhaven path/URL/magic security validation and desktop wallpaper position query.
    let wp_pos = win_util::get_desktop_wallpaper_position();
    lines.push(format!("DESKTOP_WALLPAPER_POSITION={wp_pos:?}"));
    match wallhaven::self_test_wallhaven_security() {
        Ok(()) => lines.push("WALLHAVEN_SECURITY_VALIDATION=OK".into()),
        Err(e) => {
            lines.push(format!("WALLHAVEN_SECURITY_VALIDATION=FAIL ({e})"));
            ok = false;
        }
    }

    // 16. Verify Accent sync registry encodings (pure math; never touches the live registry).
    match win_util::self_test_accent_color_conversion() {
        Ok(()) => lines.push("ACCENT_SYNC_ENCODING=OK".into()),
        Err(e) => {
            lines.push(format!("ACCENT_SYNC_ENCODING=FAIL ({e})"));
            ok = false;
        }
    }

    // 17. Verify Adaptive Desktop Clock offscreen Direct2D/DirectWrite premultiplied-alpha rendering.
    match desktop_clock::self_test_desktop_clock() {
        Ok(()) => lines.push("DESKTOP_CLOCK_D2D_RENDER=OK (5 presets, EN+AR)".into()),
        Err(e) => {
            lines.push(format!("DESKTOP_CLOCK_D2D_RENDER=FAIL ({e})"));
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

fn run_stress_test(out_path: Option<&str>) {
    let mut lines = Vec::new();
    let cfg = config::AppConfig::load();
    lines.extend(transition::stress_test_transition_pipeline());
    lines.extend(picker::run_stress_picker_cycles(6));
    let we_running = wallpaper_engine::is_wallpaper_engine_running();
    let we_exe = wallpaper_engine::find_wallpaper_engine_exe(&cfg.we_exe_path);
    lines.push(format!(
        "STRESS_WALLPAPER_ENGINE=OK (running={we_running}, exe_detected={})",
        we_exe.is_some()
    ));
    let report = lines.join("\n");
    if let Some(p) = out_path {
        let _ = std::fs::write(p, &report);
    } else {
        let p = config::AppConfig::cache_dir().join("stress_test.txt");
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(p, &report);
    }
}
