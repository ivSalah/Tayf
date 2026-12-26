# Changelog

All notable changes to **Tayf (طيف)** will be documented in this file.

## [0.7.1] - 2026-12-26

### Supply-Chain Verification & Distribution
- **GitHub Build Provenance Attestation**: added `actions/attest-build-provenance` to CI releases so every portable archive is cryptographically attested for package managers and registries such as Rustyard.
- **Reproducible `Cargo.lock` & PNG App Icon**: tracked `Cargo.lock` for deterministic builds and RustSec audits, and added a crisp `256×256` transparent PNG brand mark at `assets/icon.png`.

## [0.7.0] - 2026-12-26

### Zero-Glitch Rapid Wallpaper Switching & Transparent Taskbar Lockstep
- **Persistent Single-Stage `DesktopStage` Compositor**: keeps Progman `WS_CHILD` desktop swapchains alive across rapid switch bursts (`A → B → C → D`) instead of tearing down and recreating windows between switches — eliminating every naked-desktop flash, old-wallpaper snap-back, and transparent-taskbar desync.
- **GPU Live-Frame Continuity**: preempting a transition mid-flight captures the exact visible frame on the GPU in `<0.1 ms` (or zero-copy swaps the settled texture in `<0.01 ms`), morphing directly into the next wallpaper from the pixels already on screen.
- **Debounced Coalescing Explorer Commit**: coalesces rapid bursts over a 220 ms settle window so Windows Explorer receives only one final `SetWallpaper` call instead of overlapping multi-second WorkerW fades, while `Alt+W` never tears down an active desktop shield and instantly syncs to `CURRENT_VISUAL_WALLPAPER`.
- **Frame-0 Transparent Taskbar Sync**: launches the Progman desktop-layer transition at `t = 0.0` in lockstep with the Picker work-area animation (and cancels cleanly if dismissed with `Esc`).

### Genuine Transparent HyperGlass Theme (Rusty Files Inspired)
- **True See-Through Windows 11 Acrylic & Mica Alt**: enables transparent OpenGL framebuffer (`with_transparent(true)` + transparent `clear_color()`), extends DWM composition across the entire client area (`DwmExtendFrameIntoClientArea(-1)`), sets a native glass titlebar (`DWMWA_COLOR_NONE`), and layers low-alpha frosted panels with luminous specular refractive rims.
- **Live HyperGlass Controls (`Settings → Appearance`)**: switch between `Acrylic`, `Mica Alt`, and `Clear Glass`, and dial in **Glass Tint** and **Edge Refraction** in real time.

### Adaptive Desktop Clock Widget (`Settings → Clock`)
- **Opt-In Zero-Idle Architecture**: runs in an isolated `--clock` process using `0 MB` RAM and `0%` CPU when turned off, and wakes once per minute (or second) on an exact boundary timer when enabled.
- **Direct2D + DirectWrite Per-Pixel Alpha (`ULW_ALPHA`)**: studio-crisp anti-aliased typography with layered soft shadows (zero jagged color-key fringes), tabular fixed-width digits, full Arabic & English support, drag-to-position + position lock, per-monitor or synced placement, and automatic live wallpaper accent sync via `Local\Tayf.WallpaperChanged`.
- **5 Curated Presets**: `Mond Classic` (Anurati/wide-tracked heading + first-letter spectral accent), `Editorial`, `Glass Pill`, `Stacked Bold`, and `Minimal Line`, complete with a live interactive preview canvas in Settings and quick Tray toggle.

### Codebase Cleanup & Performance
- Pruned ~900+ lines of unused legacy dev/benchmark scaffolding (`--bench`, `--verify-round2`, `--verify-accent`, and hot-loop `WALLFLOW_PERF_LOG` telemetry allocations) while preserving full unit tests and expanding `--self-test` to 17 checks.

## [0.6.0] - 2026-12-26

### Wallpaper Engine Multi-Monitor Sync
- **True Multi-Monitor Wallpaper Engine Apply**: applies `-monitor 0`, `-monitor 1`, ... sequentially across all targeted displays (both when Wallpaper Engine is already running and on cold boot with IPC readiness synchronization), updating all screens together instead of only Monitor 0.
- **New Display Sync Setting (`Settings → Library → Wallpaper Engine`)**: choose between `All Displays` (default), `Match Target`, `Active Display`, or `Primary Only`, while picker keys `1` / `2` still throw scenes to a single display on demand.
- **Active WE Auto-Selection**: persists `last_we_wallpaper` and inspects Wallpaper Engine's `config.json` per monitor so opening `Alt+W` in the WE tab immediately focuses your active scene.

### Open Animation & Initial Selection Sync
- **Instant Synchronous Active-Wallpaper Matching**: resolves the live monitor wallpaper path before Frame 1 — including per-monitor history (`last_wallpapers_by_monitor`) and `WallpaperCache` hash matching — so `Alt+W` always opens centered on your real active wallpaper instead of item #0.
- **Zero-Glitch Truthful Open Motion**: full-screen zoom-out runs only when the center card matches the visible desktop wallpaper; in Wallpaper Engine, Wallhaven, or external folders, cards lift in smoothly with zero mismatched zoom-out or mid-animation cut.
- **Smart On-Demand Backdrop Decode**: skips unnecessary 4K static wallpaper decode and Gaussian blur in `Transparent` mode when not needed, cutting open CPU/RAM overhead and decoding lazily if you toggle `B`.

### Redesigned Brand Mark & Settings Studio Themes
- **All-New Spectral Cascade Brand Mark**: redesigned from scratch as three layered floating gallery cards (violet, aurora-teal, and sapphire hero with sweeping spectral horizon & pearl orb) embedded across `.exe` (16–128 px), tray icon, Settings Studio, and `assets/logo.svg`.
- **4 Studio Themes + 5 Spectral Accents (`Settings → Appearance`)**: `Dark`, pitch-black `OLED Dark`, crisp `Light`, and translucent `Hyperglass` with native Windows 11 DWM titlebar/backdrop sync, 5 curated gradient accents (`Spectral Indigo`, `Aurora Teal`, `Violet Prism`, `Rose Sunset`, `Emerald Glow`), visual mini-window theme cards, gradient CTA buttons, physical keycap badges, and full RTL Arabic / LTR English parity.

## [0.5.0] - 2026-12-25

### Brand & Localization
- **Rebranded to Tayf (طيف)** with a new procedural spectral-prism icon embedded across `.exe` (16–128 px), system tray, and Settings Studio.
- **Full Arabic & English Support (`العربية` / `English`)**: live language switcher in Settings Studio (with zero-dependency Arabic contextual shaping & BiDi reordering for `egui`), native Arabic DirectWrite rendering in the Picker HUD/clock/hints/intro, and localized Win32 system tray menu.
- **Seamless Migration**: automatically migrates existing `%APPDATA%\WallFlow\config.json` to `%APPDATA%\Tayf\config.json` on first run while preserving DPAPI-encrypted API keys and favorites.

### Transitions & Engine
- **7 Distinct Direct3D 11 HLSL GPU Transitions**: `Expand`, `Circle`, `Ripple`, `Wave`, `Diagonal`, `Zoom`, and `Burn` (+ `Random`), each with unmistakable geometry and zero unintended zoom.
- **Taskbar-Safe Multi-Monitor Rendering**: Picker stage bound strictly to `mon.work` with synchronized `Progman` desktop-layer handoff underneath desktop icons and transparent taskbars.
- **Zero-Stall Rapid Switching**: 100% non-blocking mid-flight interruptibility, generation-based preemption before WIC/D3D11 work, coalesced Explorer wallpaper commit worker, and async config persistence.

### Sources & Creative Features
- **Zero-Idle Wallpaper Engine Integration (`WE` tab)**: reads Steam `libraryfolders.vdf` & Workshop `project.json` directly from disk (never launches WE while browsing), uses a DirectComposition premultiplied-alpha **True Live Reveal** cutout shader, supports custom HD previews (`U`), and completely exits Wallpaper Engine (`0 MB` / `0%` GPU) when switching back to a static image.
- **Wallhaven Pro**: progressive automatic **1280 px HD** wheel upgrades, DPAPI-encrypted API key storage, and clickable multi-page browsing (`‹ P1 ›` / `[` `]`).
- **Saved Folders (`Tab`)**: quick-switch across up to 9 local wallpaper folders.
- **6 Fluid Picker Layouts**: `Coverflow`, `Cards`, `Orbit`, `Accordion`, `Film Roll`, and `Radial Fan`.
- **Precision Fluent Settings Studio & Opt-In GitHub Update Checker**: `Ctrl+F` search, hover-animated tiles, custom hotkeys, optional procedural micro-sounds, safe secret-free presets, Live Theme IPC (`theme_state.json`), and CLI automation flags.
