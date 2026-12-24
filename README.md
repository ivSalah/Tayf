<div align="center">

# Tayf · طيف

**Ultra-lightweight native Rust wallpaper picker, Direct3D 11 GPU shader transition engine, and zero-idle Wallpaper Engine controller for Windows 10/11.**

*طيف — محرك خلفيات وانتقالات GPU فائق الخفة لويندوز 10 و 11 (`~3 MB` بالخمول، 0% معالج، سلاسة 180Hz+).*

![Version](https://img.shields.io/badge/version-0.5.0-7AA2F7?style=flat-square)
![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-17191E?style=flat-square)
![Built with Rust](https://img.shields.io/badge/built%20with-Rust%20%2B%20Direct3D%2011-7DCFFF?style=flat-square)
![License: MIT](https://img.shields.io/badge/license-MIT-BB9AF7?style=flat-square)

</div>

---

## Highlights

- **Tiny Idle Footprint (`~3 MB` RAM, `0.0%` CPU/GPU)**:
  The background tray daemon stays pure Win32 with zero resident GPU context. An isolated GPU helper wakes for instant `< 16 ms` opens and exits cleanly after 5 minutes of idle so the OS reclaims 100% of GPU memory.
- **7 Distinct Direct3D 11 HLSL `ps_5_0` GPU Transitions (`T` / `Shift+T`)**:
  `Expand` · `Circle` · `Ripple` · `Wave` · `Diagonal` · `Zoom` · `Burn` (+ `Random`).
  Strictly taskbar-safe: the Picker stage is bound to `mon.work` while a synchronized `Progman` desktop-layer swapchain runs behind desktop icons and transparent taskbars with zero old-wallpaper flash.
- **6 Fluid Picker Layouts (`S` / `Shift+S`)**:
  `Coverflow` · `Cards` · `Orbit` · `Accordion` · `Film Roll` · `Radial Fan` — powered by critically damped, interruptible spring physics with zero overshoot, continuous depth/scale/brightness/accent interpolation, subtle 3D mouse-follow tilt & specular sheen, and per-style scroll memory.
- **3 Seamless Sources (`Local | Wallhaven | WE`)**:
  - **Local**: Streams unlimited local folders with `Tab` quick-switch across up to 9 saved folders.
  - **Wallhaven**: Instant thumbnails with automatic progressive **1280 px HD** wheel upgrades, DPAPI-encrypted API key storage, and multi-page browsing (`‹ P1 ›` or `[` / `]`).
  - **Wallpaper Engine (Zero-Idle-Cost + True Live Reveal)**:
    - Scans Steam Workshop `project.json` libraries directly from disk — **never launches `wallpaper64.exe` while browsing**.
    - Uses a DirectComposition premultiplied-alpha **True Live Reveal cutout shader** to reveal the real live 16:9 running scene directly underneath your previous wallpaper (never stretching 1:1 square previews).
    - **Automatically exits Wallpaper Engine completely (`0 MB` RAM / `0%` GPU)** whenever you switch back to a static Local or Wallhaven wallpaper.
- **Bilingual Arabic & English (`العربية` / `English`)**:
  Switch the entire Settings Studio, Picker HUD, clock, shortcuts, and tray menu live between English and Arabic — with full Arabic contextual shaping and Windows Arabic keyboard shortcut support.
- **Precision Fluent Settings Studio (`C`) & Opt-In Update Checker**:
  Live `Ctrl+F` search, hover-animated visual tiles, live `Current look` preview, custom global hotkeys, optional whisper-quiet procedural UI sounds (off by default), secret-free preset export/import, and one-click GitHub Releases update check.
- **Live Desktop Theme IPC & CLI**:
  Atomically writes `%LOCALAPPDATA%\Tayf\theme_state.json` (`wallpaper_path`, `accent_hex`, 5-color `palette_hex`, `applied_unix_ms`) and signals `Local\Tayf.WallpaperChanged` on every switch. Includes full CLI flags for GlazeWM, Komorebi, and Stream Deck.

---

## Quick Start

1. Download `Tayf-v0.5.0-win64.zip` from [**GitHub Releases**](https://github.com/ivSalah/Tayf/releases/latest) and extract `tayf.exe`.
2. Run `tayf.exe` (starts quietly in the system tray).
3. Press **`Alt+W`** to open Tayf, browse with mouse wheel or arrows, and press **`Enter`** to apply.
4. Press **`C`** (or right-click the tray icon → **Settings**) to choose your folders, language (`English` / `العربية`), layout, and transitions.

---

## Keyboard Shortcuts

| Key / Input | Action |
|---|---|
| `Alt+W` *(customizable)* | Open / close Tayf |
| `Alt+Shift+W` *(customizable)* | Random wallpaper |
| `←` / `→`, scroll wheel, drag | Browse with momentum |
| `Enter` / click center card | Apply wallpaper |
| `Space` (hold) | Peek selected wallpaper full-screen |
| `1` / `2` | Throw wallpaper to Monitor 1 or 2 only |
| `S` / `Shift+S` | Cycle picker style (`Coverflow`, `Cards`, `Orbit`, `Accordion`, `Film Roll`, `Radial Fan`) |
| `T` / `Shift+T` | Cycle GPU transition (`Expand`, `Circle`, `Ripple`, `Wave`, `Diagonal`, `Zoom`, `Burn`, `Random`) |
| `W` / `Shift+W` | Switch source (`Local` ⇄ `Wallhaven` ⇄ `WE`) |
| `Tab` | Local: quick-switch saved folders (`1`–`9` or click) |
| `]` / `[` *(or `N` / `P`)* | Wallhaven: next / previous page |
| `U` / `Shift+U` | Wallpaper Engine: set / reset custom HD preview |
| `B` | Cycle backdrop (`Transparent`, `Blurred`, `Wallpaper`) |
| `V` / `Q` | Favorite / show favorites only |
| `R` | Surprise me (decelerating random spin) |
| `Z` | Undo to previous wallpaper |
| `Type anything` | Instant live search (English & Arabic) |
| `?` (`Shift+/`) | Show / hide bottom keycap hints |
| `C` | Open Settings Studio |
| `Esc` | Close / cancel |

---

## CLI Automation

Drive Tayf directly from GlazeWM, Komorebi, Stream Deck, or scripts:

```powershell
tayf.exe --picker                 # Open the Picker UI
tayf.exe --settings               # Open Settings Studio
tayf.exe --apply "C:\path\bg.jpg" # Apply a specific image with configured GPU shader
tayf.exe --next                   # Next local wallpaper
tayf.exe --prev                   # Previous local wallpaper
tayf.exe --random                 # Random local wallpaper
tayf.exe --we-apply <id_or_json>  # Apply Wallpaper Engine item by Workshop ID or project.json
tayf.exe --we-pause               # Pause Wallpaper Engine
tayf.exe --we-play                # Resume Wallpaper Engine
tayf.exe --we-stop                # Stop & completely exit Wallpaper Engine (0 MB)
```

---

## Build from Source

Requires Rust (MSVC toolchain) and Windows 10/11 Build Tools:

```powershell
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

Output binary: `target\release\tayf.exe`

To build a clean GitHub Release archive with SHA-256 checksum:

```powershell
pwsh .\scripts\package-release.ps1
```

---

## License

MIT License — see [LICENSE](LICENSE).
