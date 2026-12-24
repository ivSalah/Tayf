# WallFlow

**Ultra-lightweight native Rust wallpaper picker and GPU transition engine for Windows 10/11.**

Built with Win32, Direct3D 11, DirectComposition, Direct2D/DirectWrite, and `egui` — designed to stay calm, fast, and nearly invisible (`~3 MB` idle tray RAM, `0.0%` idle CPU/GPU).

---

## Highlights

- **Taskbar-Safe, Unified Card-Origin Transitions (7 GPU HLSL Shaders)**:
  Every transition — `Expand`, `Ripple`, `Circle`, `Wave`, `Diagonal`, `Zoom`, and `Burn` (plus `Random`) — morphs directly from the selected card's exact position, size, and tilt into the full desktop wallpaper as one continuous motion. The picker stage is strictly bound to each monitor's work area (`mon.work`), while the `Progman` desktop layer runs the same shader simultaneously behind desktop icons and transparent taskbars with zero old-wallpaper flash.
- **6 Fluid Picker Styles (`S` / `Shift+S`)**:
  `Coverflow` · `Cards` · `Orbit` · `Accordion` · `Film Roll` · `Radial Fan` — powered by critically damped, interruptible spring physics with zero overshoot, continuous depth/scale/brightness/accent interpolation, subtle 3D mouse-follow hero tilt & specular sheen, and per-style scroll position memory.
- **3 Seamless Sources (`Local | Wallhaven | WE`)**:
  - **Local**: Streams unlimited folders with `Tab` quick-switch across up to 9 saved folders.
  - **Wallhaven**: Instant thumbnails with automatic progressive **1280 px HD** wheel upgrades, DPAPI-encrypted API key, and multi-page browsing (`]` / `[` or `N` / `P`).
  - **Wallpaper Engine (Zero-Idle-Cost)**: Auto-discovers Steam libraries and Workshop `project.json` wallpapers directly from disk (**never launches Wallpaper Engine while browsing**). Applies via official `-control openWallpaper` with GPU live-reveal, supports custom HD previews (`U` / `Shift+U`), and **completely exits Wallpaper Engine (`0 MB` / `0%` CPU/GPU)** whenever you switch back to a static Local or Wallhaven wallpaper.
- **Precision Fluent Settings Studio (`C` or tray menu)**:
  Monoline icon sidebar with live `Ctrl+F` search, hover-animated visual tiles, live `Current look` preview, custom global hotkeys, optional whisper-quiet procedural UI sounds (off by default), and secret-free preset export/import.
- **Live Desktop Theme IPC & CLI**:
  Every applied wallpaper atomically writes `%LOCALAPPDATA%\WallFlow\theme_state.json` (`wallpaper_path`, `accent_hex`, 5-color `palette_hex`, `applied_unix_ms`) and signals `Local\WallFlow.WallpaperChanged`. Includes CLI flags (`--apply`, `--next`, `--prev`, `--random`, `--we-apply`, `--we-pause`, `--we-play`, `--we-stop`) for GlazeWM, Komorebi, and Stream Deck.

---

## Picker Shortcuts

| Key / Input | Action |
|---|---|
| `Alt+W` *(customizable)* | Open / close picker |
| `Alt+Shift+W` *(customizable)* | Random wallpaper |
| `Left` / `Right`, scroll wheel, drag | Browse with momentum |
| `Enter` / click center card | Apply wallpaper with selected transition |
| `Space` (hold) | Peek selected wallpaper full-screen |
| `1` / `2` | Monitor throw (apply to Monitor 1 or 2 only) |
| `S` / `Shift+S` | Cycle picker style (`Coverflow`, `Cards`, `Orbit`, `Accordion`, `Film Roll`, `Radial Fan`) |
| `T` / `Shift+T` | Cycle GPU transition effect |
| `W` / `Shift+W` | Switch source (`Local` ⇄ `Wallhaven` ⇄ `Wallpaper Engine`) |
| `Tab` | Local: quick-switch saved folders (`1`–`9` or click) |
| `]` / `[` *(or `N` / `P`)* | Wallhaven: next / previous page |
| `U` / `Shift+U` | Wallpaper Engine: set / reset custom HD preview image |
| `B` | Cycle backdrop (`Transparent`, `Blurred`, `Wallpaper`) |
| `V` / `Q` | Favorite wallpaper / filter favorites |
| `R` | Surprise me (decelerating spin to a random pick) |
| `Z` | Undo to previous wallpaper |
| `Type anything` | Instant live search (English & Arabic supported) |
| `?` (`Shift+/`) | Show / hide bottom keycap hints |
| `C` | Open Settings Studio |
| `Esc` | Close picker / overlay |

---

## Build from Source

Requires Rust (MSVC toolchain) and Windows 10/11 SDK / Build Tools:

```powershell
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

Output binary: `target\release\wallflow.exe`

---

## License

MIT License — see [LICENSE](LICENSE).
