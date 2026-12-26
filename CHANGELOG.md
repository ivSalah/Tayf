# Changelog

All notable changes to **Tayf (طيف)** will be documented in this file.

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
