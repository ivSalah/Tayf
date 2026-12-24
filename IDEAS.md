# WallFlow — Future Ideas (`IDEAS.md`)

Thoughtful ideas worth considering in future iterations (intentionally **not** implemented in this round to keep WallFlow calm, fast, and focused):

## Visual & Motion
1. **Per-Wallpaper Focus Point (Smart Crop Anchor)**: Let users drag or auto-detect the focal point (faces/horizons) once per wallpaper so narrow cards, ultra-wide monitors, and the `Expand` aspect-ratio morph always frame the subject cleanly.
2. **HDR / Wide-Gamut Tone Mapping**: Detect Windows Advanced Color (HDR) displays via `DXGI_OUTPUT_DESC1` and render swapchains in `R16G16B16A16_FLOAT` with SDR white-level matching so wallpapers never look washed out on HDR monitors.
3. **Subject-Aware Parallax & Depth Masking**: Optional precomputed depth/foreground cutouts (like Hyprland/iOS lock screens) so the picker clock or desktop widgets tuck naturally behind the subject during Open/Expand.
4. **Adaptive Widget IPC Hook**: Emit a lightweight named Win32 event (`Local\WallFlow.WallpaperChanged`) + small JSON state file containing the new path and dominant accent color so Rainmeter, Windhawk clocks, or terminal themes (`Windows Terminal`, `Starship`) can re-theme in sync at the exact 500 ms handoff frame.

## Library & Multi-Monitor
5. **Per-Monitor Collections & Span Alignment**: Assign separate local folders or moods to Monitor 1 vs Monitor 2, or seamlessly align panoramic dual-monitor wallpapers across mixed-DPI/mixed-height displays.
6. **Smart Playlists & Tag Collections**: Group local + downloaded Wallhaven wallpapers into lightweight virtual sets (e.g., *Night Coding*, *Minimal*, *Anime*) without duplicating files on disk.
7. **Live / Video Wallpapers (Opt-In Isolated Process)**: Support `.mp4`/`.webm` loops via Windows Media Foundation + D3D11 in the isolated helper process, auto-pausing on fullscreen/battery/lock so idle cost stays strictly zero when disabled.

## Ergonomics & System Polish
8. **Custom Hotkey Remapping**: Editable global shortcuts in Settings (open picker, quick random, undo, throw to monitor 1/2) with live conflict detection against tools like Komorebi/GlazeWM/PowerToys.
9. **OLED-Friendly Dim Schedule & Night Shift Curve**: Automatically reduce wallpaper luminance/saturation slightly after sunset or on static displays without touching Windows' global brightness.
10. **Quick Export / Share Preset**: Export and import a single JSON preset (layout, card edges, backdrop mode, transition, speed, enabled features — stripping secrets like the Wallhaven API key) for sharing setups on GitHub or r/unixporn.
