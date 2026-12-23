# WallFlow (Rust + Direct3D 11 + DirectComposition + egui)

**Ultra-lightweight (`~5–10 MB` idle RAM, `0.0%` idle CPU) native Rust wallpaper engine, 144Hz–240Hz DirectComposition Hyprland picker, 18 HLSL Shader Model 5.0 GPU transitions & egui Settings Studio for Windows 10/11.**

---

## Architecture Highlights

- **Tiny Pure-Win32 Tray Daemon (`~5–10 MB` idle RAM, `0.0%` CPU)**: Default `wallflow.exe` only handles global hotkeys (`Alt+W`, `Alt+Shift+W`), tray icon, and fullscreen-aware automation — **zero GPU/driver memory sits resident when idle!**
- **144Hz–240Hz Direct3D 11 + DirectComposition Floating Picker (`--picker`)**: Hardware transparent GPU compositing (`WS_EX_NOREDIRECTIONBITMAP` + `CreateSwapChainForComposition`), harmonic spring-damper velocity physics, SDF anti-aliased cards + GPU neon aura glow, DirectWrite crisp typography, and a binary NVMe thumbnail cache for `<35ms` open times.
- **15 Live-Morphing Picker Formations (`S` / `Shift+S`)**:
  `Orbit` *(3D cylinder inside a fixed slanted glowing window!)* · `Slant` · `Cards` · `Coverflow` · `Fan` · `Strip` · `Deck` · `Flow` · `Liquid` · `Cascade` · `Hexagons` · `Spiral` · `Fisheye` · `Tunnel` · `Radial`
- **18 Direct3D 11 HLSL `ps_5_0` GPU Transitions (`T` / `Shift+T`)**:
  `Ripple` · `Circle` · `Wave` · `Diagonal` · `Wipe` · `Curtain` · `Zoom` · `Blinds` · `Pixel` · `Glitch` · `Swirl` · `Radial` · `Diamond` · `Split` · `Burn` · `Freeze` · `Warp` · `Breathe` · `Random`
- **Polished Standalone `egui` Settings Studio (`--settings` / press `C`)**: Wallhaven API key + **⚡ Test API**, user-chosen Wallhaven download folder, 18 shaders, 15 picker styles, Anti-Flash Hold slider, and Smart Automation.
- **Taskbar-Safe & Zero-Flash**: Per-monitor `PerMonitorV2` `Height - 1` `HWND_BOTTOM` DX11 overlays + `TranscodedWallpaper` write sync + adaptive `BaseHold + 35ms/MB` hold.

## Build from Source

```powershell
cargo build --release
```

Output binary: `target\release\wallflow.exe`

## License

MIT License — see [LICENSE](LICENSE).
