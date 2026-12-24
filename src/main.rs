#![windows_subsystem = "windows"]

mod brand_icon;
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
            "--silent" => {
                daemon::run_daemon(true);
                return;
            }
            "--self-test" => {
                let report_path = args.get(2).cloned();
                run_self_test(report_path.as_deref());
                return;
            }
            "--bench" => {
                let report_path = args.get(2).cloned();
                run_benchmark(report_path.as_deref());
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

    // 11. Verify critically damped spring frame-rate independence (60/144/240Hz), zero overshoot,
    //     and 160 ms open / 120 ms close ease-out timing bounds.
    match picker::self_test_spring_and_timings() {
        Ok(()) => lines.push("SPRING_AND_ANIMATION_TIMINGS=OK".into()),
        Err(e) => {
            lines.push(format!("SPRING_AND_ANIMATION_TIMINGS=FAIL ({e})"));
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

fn run_benchmark(out_path: Option<&str>) {
    let mut lines = Vec::new();
    let cfg = config::AppConfig::load();
    let (start_ws, start_priv) = win_util::current_memory_mb();
    lines.push(format!(
        "STARTUP_IDLE_RAM_MB=WS:{start_ws:.2} Private:{start_priv:.2}"
    ));

    match picker::bench_picker_open_states() {
        Ok(b) => {
            lines.push(format!(
                "IDLE_RAM_INITIAL_TRIMMED_MB=WS:{:.2} Private:{:.2}",
                b.initial_ram_mb.0, b.initial_ram_mb.1
            ));
            lines.push(format!(
                "PICKER_OPEN_COLD_MS_MEDIAN={:.2} (runs={:.2}, {:.2}, {:.2})",
                b.cold_median_ms,
                b.cold_runs.first().copied().unwrap_or(0.0),
                b.cold_runs.get(1).copied().unwrap_or(0.0),
                b.cold_runs.get(2).copied().unwrap_or(0.0)
            ));
            lines.push(format!("PICKER_OPEN_COLD_BREAKDOWN={}", b.cold_breakdown));
            lines.push(format!(
                "PICKER_OPEN_WARM_MS_MEDIAN={:.2} (runs={:.2}, {:.2}, {:.2})",
                b.warm_median_ms,
                b.warm_runs.first().copied().unwrap_or(0.0),
                b.warm_runs.get(1).copied().unwrap_or(0.0),
                b.warm_runs.get(2).copied().unwrap_or(0.0)
            ));
            lines.push(format!("PICKER_OPEN_WARM_BREAKDOWN={}", b.warm_breakdown));
            let speedup = if b.warm_median_ms > 0.01 {
                b.cold_median_ms / b.warm_median_ms
            } else {
                0.0
            };
            lines.push(format!("PICKER_OPEN_WARM_SPEEDUP={speedup:.2}x"));
            lines.push(format!(
                "IDLE_RAM_WARM_5MIN_MB=WS:{:.2} Private:{:.2}",
                b.warm_ram_mb.0, b.warm_ram_mb.1
            ));
            lines.push(format!(
                "IDLE_RAM_RELEASED_POST_5MIN_MB=WS:{:.2} Private:{:.2}",
                b.released_ram_mb.0, b.released_ram_mb.1
            ));
        }
        Err(e) => lines.push(format!("PICKER_OPEN_BENCH=ERR ({e})")),
    }

    match transition::bench_click_to_first_frame(&cfg) {
        Ok((before_ms, after_ms, desc)) => {
            let speedup = if after_ms > 0.01 { before_ms / after_ms } else { 0.0 };
            lines.push(format!("BENCH_IMAGE={desc}"));
            lines.push(format!("CLICK_TO_FIRST_FRAME_BEFORE_MS={before_ms:.2}"));
            lines.push(format!("CLICK_TO_FIRST_FRAME_AFTER_MS={after_ms:.2}"));
            lines.push(format!("CLICK_TO_FIRST_FRAME_SPEEDUP={speedup:.2}x"));
        }
        Err(e) => lines.push(format!("CLICK_TO_FIRST_FRAME=ERR ({e})")),
    }

    transition::release_warm_d3d11_now();
    let (end_ws, end_priv) = win_util::current_memory_mb();
    lines.push(format!(
        "POST_BENCH_RELEASED_RAM_MB=WS:{end_ws:.2} Private:{end_priv:.2}"
    ));

    let report = lines.join("\n");
    if let Some(p) = out_path {
        let _ = std::fs::write(p, &report);
    } else {
        let p = config::AppConfig::cache_dir().join("bench.txt");
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(p, &report);
    }
}
