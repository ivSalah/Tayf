# Changelog

All notable changes to **Tayf (طيف)** will be documented in this file.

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
