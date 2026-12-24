# Contributing to Tayf (طيف)

Thank you for your interest in contributing to **Tayf**! We aim to keep Tayf calm, minimal, fast (`~3 MB` idle), and reliable on Windows 10/11.

## Architecture Overview

| File | Responsibility |
| :--- | :--- |
| `src/main.rs` | CLI flags (`--picker`, `--settings`, `--apply`, `--we-*`, `--gpu-helper`) |
| `src/daemon.rs` | Pure Win32 system tray daemon (`~3 MB` idle) + isolated `--gpu-helper` lifecycle |
| `src/picker.rs` | Direct3D 11 + DirectComposition + Direct2D/DirectWrite Picker stage (bound to `mon.work`) |
| `src/transition.rs` | Synchronized `Progman` desktop-layer GPU swapchain & True Live Reveal cutout engine |
| `src/shaders.rs` | Embedded HLSL `ps_5_0` shaders (`Expand`, `Circle`, `Ripple`, `Wave`, `Diagonal`, `Zoom`, `Burn`) |
| `src/settings_ui.rs` | Bilingual Fluent Settings Studio (`egui` / `eframe`) |
| `src/i18n.rs` | Zero-dependency Arabic contextual shaper, BiDi engine, logical line wrapper & translations |
| `src/wallhaven.rs` | Wallhaven API client, progressive 1280 px HD preview fetcher, path sanitization |
| `src/wallpaper_engine.rs` | Zero-idle Steam VDF / `project.json` scanner & Wallpaper Engine lifecycle control |
| `src/motion.rs` | Critically damped spring physics (`Spring1D`, `SpringColor`) & easing curves |
| `src/updater.rs` | Opt-in GitHub Releases update checker |
| `src/brand_icon.rs` | Procedural spectral-prism icon generator (tray + Settings + `.exe` via `build.rs`) |

## Local Development

Requires Rust (`stable-x86_64-pc-windows-msvc`) and Visual Studio C++ Build Tools:

```powershell
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

## Design Principles

1. **Zero Idle Cost**: Background features must never poll or hold resident GPU contexts when idle.
2. **Taskbar-Safe Always**: Transitions and overlays must never cover the taskbar or desktop icons.
3. **Calm & Interruptible Motion**: Use critically damped springs with zero bounce/overshoot.
4. **First-Class Arabic & English**: Every visible string must have clean Arabic and English copy.
5. **No Unnecessary Dependencies**: Keep the dependency graph lean and audit-friendly.
