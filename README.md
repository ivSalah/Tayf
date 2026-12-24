# WallFlow

**Ultra-lightweight native Rust wallpaper picker and GPU transition engine for Windows 10/11.**

Built with Win32, Direct3D 11, DirectComposition, Direct2D/DirectWrite, and `egui` — designed to stay calm, fast, and nearly invisible (`~3 MB` idle tray RAM, `0.0%` idle CPU/GPU).

---

## Highlights

- **Taskbar-Safe, Unified Card-Origin Transitions (7 GPU HLSL Shaders)**:
  Every transition — `Expand`, `Ripple`, `Circle`, `Wave`, `Diagonal`, `Zoom`, and `Burn` (plus `Random`) — morphs directly from the selected card's exact position, size, and tilt into the full desktop wallpaper as one continuous motion. The picker stage is strictly bound to each monitor's work area (`mon.work`), while the `Progman` desktop layer runs the same shader simultaneously behind desktop icons and transparent taskbars with zero old-wallpaper flash.
- **6 Fluid Picker Styles (`S` / `Shift+S`)**:
  `Coverflow` · `Cards` · `Orbit` · `Accordion` · `Film Roll` · `Radial Fan` — powered by critically damped, interruptible spring physics with zero overshoot, continuous depth/scale/brightness/accent interpolation, subtle 3D mouse-follow hero tilt & specular sheen, and per-style scroll position memory.
- **Raycast-Inspired Obsidian Glass HUD**:
  1 px top-edge specular hairline borders, clickable `All | M1 | M2` multi-monitor target pill, `Local | Wallhaven` source toggle, type-to-search, Color Mood dominant-color filter dots, `?` hint toggle, and a calm skippable 2-step first-run intro.
- **Precision Fluent Settings Studio (`C` or tray menu)**:
  Monoline icon sidebar with live `Ctrl+F` search, hover-animated visual tiles for picker styles and transitions, a live `Current look` preview, custom global hotkeys (`Alt+W` / `Alt+Shift+W` by default, live-reloaded), DPAPI-encrypted Wallhaven API key storage, smart fullscreen-aware auto-switch, day/night folders, optional whisper-quiet procedural UI sounds (off by default, zero cost when off), and secret-free preset export/import.
- **Live Desktop Theme IPC**:
  Every applied wallpaper atomically writes `%LOCALAPPDATA%\WallFlow\theme_state.json` (`wallpaper_path`, `accent_hex`, 5-color `palette_hex`, `applied_unix_ms`) and signals `Local\WallFlow.WallpaperChanged` so external widgets, status bars, or terminals can re-theme in real time. Optional opt-in Windows Accent Sync with clean restoration is also included.
- **Zero-Lag Rapid Switching**:
  Instant preemption (`TRANSITION_CANCEL_GEN`), single coalescing wallpaper commit worker, center-nearest priority thumbnail decoding with WIC decoder reuse, and a warm-helper process that exits cleanly when idle.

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
| `W` | Switch between Local and Wallhaven |
| `B` | Cycle backdrop (`Transparent`, `Blurred`, `Wallpaper`) |
| `V` / `Q` | Favorite wallpaper / filter favorites |
| `R` | Surprise me (decelerating spin to a random pick) |
| `Z` | Undo to previous wallpaper |
| `Type anything` | Instant live search (works with English & Arabic filenames) |
| `?` (`Shift+/`) | Show / hide bottom keycap hints |
| `C` | Open Settings Studio |
| `Esc` | Close picker |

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

## Credits & Inspiration

- Picker layout concepts (such as Coverflow, Orbit, and Radial Fan) and several transition ideas were inspired by [Fast Wallpaper Switcher](https://github.com/sarthakaksh/windhawk-wallpaper-adaptive-widgets) by **sarthakaksh** (GPL-3.0). WallFlow is an independent, clean-room Rust + Direct3D 11 + DirectComposition implementation written from scratch with no copied code or artwork.
- Motion and UI craft inspired by critically damped spring principles and modern desktop utility interfaces (Raycast, Linear, Windows 11 Fluent Design).

## License

MIT License — see [LICENSE](LICENSE).
