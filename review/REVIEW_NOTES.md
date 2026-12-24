# WallFlow Phase 5 — Visual Self-Review & Performance Budget Log

Hardware tested: Windows 11 Pro 26H2, AMD Ryzen 5 5600X, NVIDIA GeForce RTX 4060, **M1: `2560×1440 @ 180 Hz` (5.556 ms frame budget)** + **M2: `1680×1050 @ 59 Hz`** (with Windhawk `LiquidGlass` transparent taskbar and a live open app window behind Transparent mode).

## Performance Budgets — Before vs. After

| Budget | Target | Round 1 (Before) | Round 3 (After) | Status |
|---|---|---|---|---|
| **Warm hotkey-to-first-frame** | `< 16 ms` | `17.34 ms` (29.48 ms max) | **`7.66–8.31 ms`** (`12.57 ms` max; offscreen `5.18 ms`) | **PASS** |
| **Cold start** (reported) | — | `260.59 ms` (IPC `265 ms`) | **`205.33 ms`** (IPC `240 ms`) | Reported |
| **Input-to-screen latency** | `<= 1 frame` (`5.56 ms` @ 180 Hz) | `4.48 ms` p50 / `50.14 ms` max | **`1.15 ms` p50 / `1.13–1.62 ms` max** (`0.21` frames) | **PASS** |
| **Frame pacing at native 180 Hz** | `0` dropped frames (`5.56 ms`) | Unpaced `~1,700 FPS` (`dt_p50=0.58 ms`, `dt_max=50.54 ms`, `cpu_max=50.15 ms`, `dropped=2`) | **`180.0 Hz` locked (`dt_p50=5.55 ms`, `cpu_p95=1.44 ms`, `cpu_max=3.53 ms`, `dropped=0` / 286 frames)** | **PASS** |
| **Disk / network I/O on UI thread** | `0` calls | `cfg.save_diff()` / `sync_all()` ran on UI thread; `get_desktop_wallpaper_position()` COM RPC ran before Frame 0 | **0 calls** — sequential background config saver thread + background backdrop/position/scan/thumb/predecode threads | **PASS** |
| **Idle CPU & GPU usage** | `0%` | `0.0 ms` CPU delta / 3 s | **`0.0 ms` CPU delta / 3 s (`0%` CPU, `0` active swapchains / `0%` GPU)** | **PASS** |
| **Instant mode ON RAM** | Report exact | Daemon `2.89 MB` + Helper `63.24 MB` (jumped to `138.62 MB` during Expand) | Daemon **`2.90 MB`** Private (`14.79 MB` WS) + Warm Helper **`59.65 MB`** Private (`61.60 MB` WS) for 5 min -> **`2.90 MB`** after idle exit | **PASS** |
| **Instant mode OFF RAM** | Report exact | Failed to exit when PowerShell 5.1 wrote UTF-8 BOM + mangled `favorites` | Helper exits immediately -> Daemon only at **`2.90 MB`** Private (`14.79 MB` WS) | **PASS** |

## Visual Self-Review Rounds (`round1_before/` -> `round3_final/`)

### Round 1 (`review/round1_before/`) — Defects Identified Visually
1. **350 ms margin double-crop seam (`expand_350ms_m1.png`)**: Desktop-layer handoff flipped the active monitor to 100% NEW wallpaper at 220 ms, causing the new wallpaper to bleed into the exposed margins around the 86%-expanded card at 350 ms (violating Storyboard Panel 3).
2. **D2D chrome drop after ~1,000 unpaced frames (`expand_000ms_m1.png`)**: Unpaced ~1,700 FPS DirectComposition spinning caused D2D chrome (`THURSDAY`, search box, `Local | Wallhaven`, bottom keycaps) to vanish on `expand_000ms_m1.png`.
3. **Open shrink showed wrong image + stamped chrome over shrinking card (`open_055ms_m1.png`)**: Shrinking card showed item #0 from a subfolder instead of the actual live desktop wallpaper, and top/bottom chrome appeared while the shrinking card still overlapped them.
4. **Warm open over budget (`17.34 ms > 16 ms`)**: Pipeline shaders, DComp device, 9 DirectWrite TextFormats, and `get_desktop_wallpaper_position()` COM RPC all ran before Frame 0.

### Round 2 Fixes Applied
- Added `reveal_new: Arc<AtomicBool>` gating on `ExpandHandoffRequest`: active monitor desktop layer holds 100% OLD during `0..490 ms`, flipping to 100% NEW in 1 frame at `490 ms` right before `500 ms` Soft Return (smooth S-curve `500..660 ms`).
- Locked DirectComposition pacing 1:1 to native `180 Hz` VBlank via `DwmFlush()` + waitable `IDXGISwapChain2` (`SetMaximumFrameLatency(1)`) + `Present(0, 0)`, eliminating the 1,700 FPS spin and D2D drop (`d2d_err = 0`).
- Cached D3D11 pipeline state, `IDCompositionDevice`, 9 `IDWriteTextFormat`s, static bottom keycap layouts, and metadata layout; presented Frame 0 immediately before spawning background workers.
- Moved all `cfg.save_diff` writes off the UI thread to a sequential background saver thread; stripped UTF-8 BOM in `AppConfig::load_unlocked`.
- Matched live desktop wallpaper on Open and delayed chrome entry until `p_open >= 0.36`.

### Round 3 (`review/round3_final/`) — Final Polish & Verification
- Split `sharp_rx` (~12 ms) from `blur_rx` (~25 ms later) and capped `sharp` decode width to `1600` in `Transparent` mode + 1 thumb upload/frame -> **`open_055ms_m1.png` now cleanly shows the live desktop wallpaper shrinking at 55 ms**, `open_135ms_m1.png` shows crisp emerging side cards + calm chrome, `expand_000ms/150ms/350ms/500ms/680ms/1450ms` match the storyboard cleanly on M1 & M2 with zero seam and zero old-wallpaper flash, and pure 180 Hz run achieved **`first_present_ms = 7.66 ms`**, **`inp_max = 1.38 ms`**, **`cpu_max = 3.53 ms`**, **`dropped = 0 / 286 frames`**!
