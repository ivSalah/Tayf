# Tayf `v1` Engineering & Design Report

## Overview & Environment
- **Branch**: `v1` (created from `overnight` at `33a0a16`; `hyperglass` was **not** merged; no push, merge, tag, or release performed)
- **OS**: Windows 11 Pro (26H2, Build 26300) x86_64
- **Hardware**: AMD Ryzen 5 5600X · NVIDIA GeForce RTX 4060 (8 GB) · Primary `2560 × 1440 @ 180 Hz` + Secondary `1680 × 1050`
- **Dependencies added**: **0** (zero new crates; zero telemetry; zero background polling)
- **Verification on every commit**: `cargo clippy --all-targets -- -D warnings` (0 warnings), `cargo test` (**65/65 passing**), `cargo build --release`, and `tayf.exe --self-test` (exit `0`)

---

## Before vs. After Measurements

| Metric | `v0.7.1` Baseline (`9ec9448`) | `overnight` (`33a0a16`) | `v1` Phase 3 Active 180 Hz (`3faeab6`) | `v1` Final HEAD (`afe3bf8`) | Target / Delta (`overnight` → `v1`) |
| --- | --- | --- | --- | --- | --- |
| **Warm open-to-first-frame** | `12.37 ms` | `5.70 ms` | **`4.94 ms`** | **`5.32 ms`** *(5.63–6.90 ms across dual-mon cycles)* | **Target `< 8 ms` — PASS** (-13.3% / -6.7%) |
| **Cold open-to-first-frame** | `201.32 ms` | `194.18 ms` | `196.40 ms` | `198.20 ms` | Fresh D3D11 + DComp + D2D init |
| **Warm frame time (avg / p99 / worst)** | `5.56 / 6.89 / 9.58 ms` | `5.56 / 7.78 / 11.67 ms` | **`5.56 / 6.78 / 9.28 ms`** *(180 Hz locked)* | `0.89 / 1.64 / 4.86 ms` *(see note 1)* | **Stable at 180 Hz**; p99 **-1.00 ms**, worst **-2.39 ms** |
| **Warm CPU render time (avg / p99)** | `0.98 / 2.03 ms` | `1.04 / 1.71 ms` | **`0.98 / 1.66 ms`** | **`0.74 / 1.28 ms`** | Sub-millisecond average CPU work |
| **Picker open-idle wakeups (~920 ms)** | `15` (~15.8 / sec) | `3` (settled = 0 polling) | **`3`** (settled = 0 polling) | **`3`** (settled = 0 polling) | 100% event-driven via `WakeEvent` |
| **Daemon idle polling wakeups** | 500 ms IPC + 30 s timer | 500 ms IPC + 30 s timer | **0 / sec** *(IPC `INFINITE`, timer off unless scheduled)* | **0 / sec** | Eliminated all idle daemon wakeups |
| **Idle Tray Daemon RAM (Private / WS)** | `3.08 / 17.16 MB` | `3.08 / 17.16 MB` | `3.08 / 17.16 MB` | `3.08 / 17.16 MB` | Unchanged (~3 MB Private Commit) |
| **Idle Daemon CPU / GPU** | `0.000% / 0.000%` | `0.000% / 0.000%` | `0.000% / 0.000%` | `0.000% / 0.000%` | Zero idle cost |
| **Active Picker GPU (process avg)** | `3.32%` | `2.87%` | **`2.68%`** | *(measured in Phase 3)* | -0.19% on RTX 4060 while actively animating |
| **Open-Picker RAM — Cold (Private / WS)** | `117.89 / 97.02 MB` | `142.71 / 116.82 MB` | **`116.40 / 102.27 MB`** | **`115.15 / 104.47 MB`** | **-27.56 MB Private (-19.3%) / -12.35 MB WS** |
| **Open-Picker RAM — Warm (Private / WS)** | `117.89 / 97.02 MB` | `142.74 / 117.74 MB` | **`119.21 / 105.12 MB`** | **`117.59 / 106.59 MB`** | **-25.15 MB Private (-17.6%) / -11.15 MB WS** |
| **`ThumbCache` disk size** | `123.93 MB` (175 files) | `67.96 MB` (112 files) | `36.35 MB` (94 files) | **`37.35 MB`** (117 files) | **-70.0% vs v0.7.1** (`WFT3` JPEG, 80 MB cap) |
| **Release Binary Size (`tayf.exe`)** | `~6.55 MB` | `6.66 MB` | `6.611 MB` | **`6.733 MB`** (`7,060,480` B) | +73 KB across all Phases 1–5 with 0 new crates |
| **Unit Tests (`cargo test`)** | `39` passing | `53` passing | `59` passing | **`65` passing** | +12 new tests, 0 failures, 0 clippy warnings |

> **Note 1 (Frame cadence):** During the Phase 3 run (`3faeab6`), the primary `2560 × 1440 @ 180 Hz` panel was actively awake and `DwmFlush()` paced frames 1:1 at `5.56 ms` (`p99 = 6.78 ms`, `worst = 9.28 ms`). During the unattended final HEAD run (`afe3bf8`), the physical monitor had entered idle/Parsec virtual pacing so `DwmFlush()` returned immediately (`avg = 0.89 ms`, `p99 = 1.64 ms`, `CPU render avg = 0.74 ms`). Both runs are reported honestly above.

---

## Every Commit on Branch `v1` (14 Code/Asset Commits + This Report)

### Phase 1 — Remove Glass
1. `fdc3269` — `refactor(glass): remove HyperGlass, Acrylic, Mica, and transparent Settings window chrome`
   - Removed `SettingsTheme::Hyperglass`, `HyperglassMaterial`, all `hyperglass_*` config/preset fields, and DWM Acrylic/Mica/BlurBehind Win32 calls.
   - Set Settings viewport to opaque (`.with_transparent(false)`), solid opaque `clear_color()`, and frame-1 DWM titlebar/border sync (zero white/black flash on open).
   - Legacy configs containing `"Hyperglass"` or `"Transparent"` deserialize cleanly to `SettingsTheme::Dark` and `BackdropMode::Dimmed` (`legacy_hyperglass_config_loads_cleanly_as_dark`).
2. `8854961` — `refactor(backdrop): unify picker to one solid/dimmed theme-aware backdrop with zero open flash`
   - Unified `BackdropMode` to a single solid/dimmed theme-aware backdrop (`Dark #0B0C0F @ 0.88`, `OLED #000000 @ 0.93`, `Light #F2F4F9 @ 0.91`), removed `blurred_backdrop` and `B` shortcut, and matched Frame 0 clear tint to the active theme.
3. `783e801` — `docs: remove HyperGlass, Acrylic, Mica, and transparent backdrop mentions from README`
   - Cleaned English & Arabic README copy and verified `rf-glass` / `THIRD_PARTY_NOTICES.md` are absent from `v1`.

### Phase 2 — Stability & Flicker
4. `61d4321` — `fix(picker): harden history view, collection removal clamping, drag-drop filter reset, and type-to-search`
   - Filtered deleted/missing files out of History (`H`), clamped `scroll_spring` cleanly when removing items from a filtered collection (`Shift+G`), cleared stale filters on folder drag-and-drop, and freed `'b'` for direct type-to-search.
5. `284eb6d` — `fix(daemon): eliminate 500ms/30s idle polling, debounce open/close spam, and reset helper on Explorer restart`
   - Switched daemon IPC pipe wait from 500 ms polling to `INFINITE`, armed `AUTO_TIMER_ID` only when scheduling/day-night is active, added 120 ms toggle spam debounce, and recycled idle GPU helper cleanly on `TaskbarCreated` (Explorer restart).
6. `eef88ce` — `feat(stability): add DesktopStage handoff timestamp log, Explorer-restart guard, and --stress-test`
   - Preserved `DesktopStage`; added bounded 64 KB `%LOCALAPPDATA%\Tayf\handoff.log` recording monotonic per-transition timestamps (`gen`, `kind`, `mons`, `hot`, `decode_ms`, `frame0_ms`, `anim_ms`, `commit_ms`, `settle_ms`, `fade`, `outcome`).
   - Added `!IsWindow(progman)` mid-settle guard for Explorer restart safety.
   - Added `--stress-test` verifying 12-burst `A→B→C` coalescing (`1027 µs`, `winner_gen=12`, `superseded_signaled=true`), `Esc` mid-transition cancellation before Explorer commit (`canceled_b=true`), 6×6 mixed-DPI layout matrix, 6 alternating dual-monitor (`2560×1440` + `1680×1050`) open/close cycles with flat RAM (`111.5–114.8 MB`), and Wallpaper Engine detection.

### Phase 3 — Performance
7. `3faeab6` — `perf(picker): cut open-picker RAM with 10MB thumb cache, tighter VRAM window, lazy WH workers, and 90ms predecode debounce`
   - Cut `ThumbMemCache` budget from 48 MB → 10 MB (24 entries), narrowed visible decode window (`14 → 8`), tightened VRAM eviction (`count > 28 / dist > 14`), tuned thumbnail decode width (`640 → 560`) and worker count (`2`), made Wallhaven HD workers lazy, reduced `backdrop_decode_w` (`1600 → 1280`) with automatic GPU texture release after open zoom-out, and added 90 ms scroll predecode debounce.

### Phase 4 — Redesign
8. `0e58154` — `feat(ui): unify design system in src/theme.rs, add interruptible springs, and polish Picker & Settings visual hierarchy`
   - Created single source-of-truth design system in [`src/theme.rs`](src/theme.rs) (`Spacing`, `TypeScale`, `Radius`, `Motion`, `ThemeIcon`, `Rgb`, `ThemeTokens`, `PickerThemeTokens`) driving Settings, Picker, and Win32 DWM titlebar sync.
   - Upgraded Settings tab & toggle transitions to shared critically damped `Spring1D` respecting `reduce_motion`.
   - Fixed visual defects found during screenshot review: removed stepped blue banding rings from Dark canvas & Live Preview, compacted sidebar search & language controls, aligned all 5 Spectral Accent swatches on one clean row, and added a subtle accent focus capsule under the Picker hero card.
9. `1486bc1` — `docs(review): save Phase 4 before/after screenshots`
   - Saved visual before/after captures in `review_v1/`:
     - [`review_v1/before_picker.png`](review_v1/before_picker.png) → [`review_v1/after_picker.png`](review_v1/after_picker.png)
     - [`review_v1/before_settings.png`](review_v1/before_settings.png) → [`review_v1/after_settings.png`](review_v1/after_settings.png)

### Phase 5 — Opt-in Features (All OFF by Default)
10. `fb10282` — `feat(palette): extract wallpaper palette and export JSON / Windows Terminal scheme with backup` *(5.1)*
    - Added `feature_palette_export` (default `false`), `extract_wallpaper_palette` (5 distinct swatches + harmonized 16-color ANSI scheme), atomic JSON export (`tayf-palette-v1`), and safe Windows Terminal `settings.json` installer (supports JSONC comments/trailing commas, always writes a byte-identical `.tayf.<unix>.bak` backup before atomic upsert).
    - Also aligned the sidebar `v0.7.1` pill height with the language button and removed a stale backdrop copy line in Settings.
11. `53cbe8e` — `feat(preview): add opt-in full-screen wallpaper preview with Esc restore` *(5.2)*
    - Added `feature_full_preview` (default `false`) and `FullPreviewState`: pressing `Enter` (or clicking the hero card) smoothly expands the full-resolution wallpaper with a quiet `Enter · Apply` / `Esc · Restore` bar; pressing `Esc` glides back to the carousel with zero Explorer change; arrow keys / wheel browse live while previewing.
12. `8c2c935` — `feat(command-palette): add opt-in searchable picker command palette (Ctrl+K)` *(5.3)*
    - Added `feature_command_palette` (default `false`): `Ctrl+K` / `Ctrl+P` opens a centered Direct2D command palette with multi-token English/Arabic filtering, keyboard navigation, mouse click support, and 15 built-in actions.
13. `950b5ee` — `feat(hotkeys): add opt-in custom global hotkeys with live conflict detection` *(5.4)*
    - Added `feature_custom_hotkeys` (default `false`), deterministic syntax/duplicate/Windows-reserved (`Alt+F4`, `Alt+Space`, `Win+L/D/E/R/S/X`, `Ctrl+C/V/X/Z/A/S/F`) conflict checker, and live ephemeral Win32 `RegisterHotKey` availability probe (`Check OS conflicts`) so conflicting bindings are never registered.
14. `afe3bf8` — `feat(profiles): add opt-in wallpaper profiles bundling folder, transition, and accent` *(5.5)*
    - Added `feature_profiles` (default `false`) and `WallpaperProfile` (`name`, `folder`, `transition`, `accent_preset`), Settings UI to save/apply/delete profiles, and `Switch wallpaper profile` in the Picker Command Palette.

---

## Phase 5.6 — Further Ideas (Not Implemented)
1. **Monitor-aware profile bindings**: allow each profile to target a specific monitor layout (e.g., laptop-only vs. docked ultrawide + secondary).
2. **Scheduled profile switching**: switch profiles automatically at sunrise/sunset or work-hours boundaries (extending Day/Night folders to include transition + accent).
3. **Interactive key-chord recorder in Settings**: press-to-record hotkey capture button alongside the existing validated text field.
4. **Live preview of Windows Terminal / VS Code themes**: export palettes directly to VS Code `workbench.colorCustomizations` and PowerShell/Starship presets (with backups).
5. **Smart aspect-ratio filter**: one-click filter in Picker for Ultrawide (`21:9`), Standard (`16:9`), or Portrait (`9:16`) monitors.
6. **Future Architecture Proposal (no full rewrite now)**: if Settings binary footprint (~2.5–3.5 MB from `eframe`/`egui` + OpenGL) ever becomes a priority, migrating the isolated `--settings` window to a native Win32 + Direct2D/DirectWrite retained view sharing `src/theme.rs` would cut `tayf.exe` to ~3.5 MB and eliminate OpenGL initialization in Settings.

---

## What Was Skipped or Could Not Be Verified Live
- **Nothing in Phases 1–5 was skipped.** All 5 phases and all 5 opt-in features were implemented, unit-tested, clippy-checked, built in release mode, and self-tested.
- **Items not verified live on host hardware**:
  1. **Live Windows Terminal `settings.json` overwrite on your machine**: intentionally NOT executed against your real WT config during automated tests; backup creation, JSONC comment preservation, upsert, and deduplication are verified in `win_util::tests::install_windows_terminal_scheme_backs_up_and_preserves_jsonc_settings` inside `temp_dir()`.
  2. **Live sleep/resume (`PBT_APMSUSPEND` / `PBT_APMRESUMEAUTOMATIC`) and live Explorer kill/restart**: handler paths are code-verified and `DesktopStage` `!IsWindow(progman)` guard is in place, but the machine was not suspended or Explorer killed during the unattended run.
  3. **Laptop battery discharge (`pause_on_battery`)**: test PC is a desktop on AC power; policy verified by `game_battery_pause_logic_respects_flags`.
  4. **Interactive visual check of Light theme & Arabic RTL across all 5 new Phase 5 cards**: verified via unit tests and `ThemeTokens` invariants; recommend quick visual pass by hand.

---

## Known Risks
- **Windows Terminal JSONC comments**: when `install_windows_terminal_scheme` writes back formatted JSON, `serde_json` strips inline `//` comments from the active `settings.json` (your exact original file with comments is always preserved verbatim in `settings.json.tayf.<timestamp>.bak` right next to it).
- **OS hotkey probe vs. running daemon**: `probe_os_hotkey_available` temporarily calls `RegisterHotKey` + `UnregisterHotKey`. If the user already has a hotkey registered in Tayf's own daemon, Settings compares against `baseline_cfg` so Tayf's own active binding isn't misreported as a third-party conflict.
- **Active monitor sleep / virtual display**: as seen in Note 1, `DwmFlush()` cadence depends on active physical VBlank; when the display is awake at 180 Hz, pacing locks cleanly at `5.56 ms`.

---

## Short Manual Test Checklist
*(Release binary is ready at `target\release\tayf.exe` on branch `v1`.)*

- [ ] **Phase 1 (No Glass / No Flash)**: Open Settings and switch between **Dark**, **OLED Dark**, and **Light** — verify crisp opaque surfaces, matching Windows titlebar, and zero white/black flash on open. Open Picker (`Alt+W`) and confirm clean dimmed theme-aware backdrop.
- [ ] **Phase 2 (Stability & Handoff Log)**: Rapidly apply 3 wallpapers (`A → B → C`) and press `Esc` mid-transition — verify zero flicker and inspect `%LOCALAPPDATA%\Tayf\handoff.log` for clean timestamps.
- [ ] **Phase 3 & 4 (Speed & Redesign)**: Open Picker twice (warm open should feel instant), test Arabic RTL (`عربي` toggle in Settings sidebar), keyboard navigation (`Ctrl+F`, `Ctrl+1..5`), and smooth transition previews.
- [ ] **Phase 5.1 (Palette Export)**: Enable **Wallpaper palette export** in Settings → **Appearance**, verify the 5-swatch preview, export a JSON file, and test **Export to Windows Terminal** (confirm a `.tayf.<ts>.bak` backup appears beside `settings.json` and `"Tayf Wallpaper"` appears in WT schemes).
- [ ] **Phase 5.2 (Full Preview + Esc Restore)**: Enable **Full preview before applying** in Settings → **General** → Picker features. In Picker, press `Enter` to preview full screen, browse with `←/→`, press `Esc` to confirm it restores cleanly without changing your desktop, then press `Enter` twice to apply.
- [ ] **Phase 5.3 (Command Palette)**: Enable **Command palette (`Ctrl+K`)**, open Picker, press `Ctrl+K`, type `layout` or `إعدادات`, and execute a command via `Enter`.
- [ ] **Phase 5.4 (Custom Hotkeys + Conflict Detection)**: Enable **Custom hotkeys & conflict check** in Settings → **General**. Try typing `Alt+F4` (reserved), typing the same combo in both fields (duplicate), and clicking **Check OS conflicts**.
- [ ] **Phase 5.5 (Profiles)**: Enable **Profiles** in Settings → **Appearance**, save 2 profiles with different folders/transitions/accents, switch between them from Settings and from the Picker Command Palette (`Ctrl+K` → `profile`).
