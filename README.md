<div align="center">

<img src="assets/logo.svg" alt="Tayf Logo" width="88" height="88" />

# Tayf · طيف

**A calm, ultra-lightweight native Rust wallpaper picker, Direct3D 11 GPU shader transition engine, and zero-idle Wallpaper Engine controller for Windows 10/11.**

*طيف — محرك خلفيات وانتقالات GPU فائق الخفة لويندوز 10 و 11 (`~3 MB` رام بالخمول، 0% معالج، سلاسة 180Hz+، ودعم كامل للعربية والإنجليزية).*

<p>
  <a href="https://github.com/ivSalah/Tayf/releases/latest">
    <img src="https://img.shields.io/github/v/release/ivSalah/Tayf?style=for-the-badge&color=7AA2F7&labelColor=17191E&logo=github" alt="Latest Release" />
  </a>
  <a href="https://github.com/ivSalah/Tayf/actions/workflows/ci-release.yml">
    <img src="https://img.shields.io/github/actions/workflow/status/ivSalah/Tayf/ci-release.yml?branch=main&style=for-the-badge&color=8ED0A2&labelColor=17191E&label=CI" alt="CI Status" />
  </a>
  <a href="https://github.com/ivSalah/Tayf/releases/latest">
    <img src="https://img.shields.io/github/downloads/ivSalah/Tayf/total?style=for-the-badge&color=7DCFFF&labelColor=17191E" alt="Downloads" />
  </a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-17191E?style=for-the-badge&logo=windows11&logoColor=7AA2F7" alt="Windows 10/11" />
  <img src="https://img.shields.io/badge/Rust-D3D11%20%2B%20HLSL-17191E?style=for-the-badge&logo=rust&logoColor=BB9AF7" alt="Rust + Direct3D 11" />
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/License-MIT-BB9AF7?style=for-the-badge&labelColor=17191E" alt="MIT License" />
  </a>
</p>

<p>
  <a href="https://github.com/ivSalah/Tayf/releases/latest"><strong>⬇ Download Tayf v0.5.0 (Portable)</strong></a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="#-features">Features</a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="#-shortcuts">Shortcuts</a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="#-cli--tiling-wm-automation">CLI &amp; Automation</a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="#-النسخة-العربية">العربية</a>
</p>

<br />

<img src="assets/hero-banner.jpg" alt="Tayf Floating Coverflow Wallpaper Picker" width="100%" />

</div>

---

## ⚡ Built for Zero Overhead

| Metric | Tayf v0.5.0 | How It Works |
| :--- | :---: | :--- |
| **Idle RAM (Tray Daemon)** | **`~3 MB`** | Pure Win32 host with zero resident GPU context |
| **Idle CPU / GPU Usage** | **`0.0%`** | Event-driven `WaitForMultipleObjects` — zero background polling |
| **Warm Open Latency** | **`< 16 ms`** | Isolated GPU helper stays warm for 5 min, then exits cleanly |
| **Frame Pacing** | **`60–240 Hz+`** | DXGI waitable swapchain (`SetMaximumFrameLatency(1)`) + critically damped springs |
| **Taskbar & Icons** | **Always Visible** | Picker stays inside `mon.work`; transitions run in the `Progman` desktop layer |
| **Wallpaper Engine Idle** | **`0 MB` / `0%` GPU** | Never launched while browsing; auto-quits completely on static wallpapers |

---

## ✨ Features

<div align="center">
  <img src="assets/features-bento.jpg" alt="Tayf Layouts, Direct3D 11 Transitions, and Settings Studio" width="100%" />
</div>

<br />

<table>
  <tr>
    <td width="50%" valign="top">
      <h3>🎠 6 Fluid Picker Layouts</h3>
      Switch layouts live with <code>S</code> / <code>Shift+S</code>: <strong>Coverflow</strong>, <strong>Cards</strong>, <strong>Orbit</strong>, <strong>Accordion</strong>, <strong>Film Roll</strong>, and <strong>Radial Fan</strong>. Every style uses critically damped, interruptible spring physics with zero overshoot, continuous depth/scale/accent interpolation, subtle 3D mouse-follow sheen, and per-style scroll memory.
    </td>
    <td width="50%" valign="top">
      <h3>🌊 7 Direct3D 11 GPU Transitions</h3>
      Compiled HLSL <code>ps_5_0</code> shaders (<code>T</code> / <code>Shift+T</code>): <strong>Expand</strong>, <strong>Circle</strong>, <strong>Ripple</strong>, <strong>Wave</strong>, <strong>Diagonal</strong>, <strong>Zoom</strong>, and <strong>Burn</strong> (+ <strong>Random</strong>). 100% interruptible during rapid switching, taskbar-safe over translucent taskbars, with zero old-wallpaper flash.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h3>🌐 Local · Wallhaven HD · Wallpaper Engine</h3>
      Browse unlimited local folders (quick-switch up to 9 with <code>Tab</code>), stream <strong>Wallhaven</strong> with progressive <strong>1280 px HD</strong> wheel previews &amp; DPAPI-encrypted API keys, and control <strong>Steam Workshop Wallpaper Engine</strong> with a <em>True Live Reveal</em> premultiplied-alpha cutout shader.
    </td>
    <td width="50%" valign="top">
      <h3>🌍 Bilingual Studio (English &amp; العربية)</h3>
      Switch the entire Settings Studio, Picker HUD, clock header, toasts, and tray menu live between <strong>English</strong> and <strong>Arabic (العربية)</strong> — with full RTL rendering, Windows Arabic keyboard shortcut support, live <code>Ctrl+F</code> search, secret-free preset export/import, and opt-in GitHub Releases update checking.
    </td>
  </tr>
</table>

---

## 🚀 Quick Start

1. Download **`Tayf-v0.5.0-win64.zip`** from [**GitHub Releases**](https://github.com/ivSalah/Tayf/releases/latest) and extract `tayf.exe`.
2. Run **`tayf.exe`** — it starts silently in the system tray (~3 MB RAM).
3. Press **`Alt+W`** to summon Tayf, scroll or type to search, and press **`Enter`** to apply.
4. Press **`C`** *(or right-click the tray icon → Settings)* to customize folders, language (`English` / `العربية`), layouts, transitions, and hotkeys.

---

## 🏗️ Architecture

```mermaid
flowchart LR
    Tray["Tray Daemon (Pure Win32 · ~3 MB · 0% CPU)"] -->|Named Event IPC < 0.1 ms| Helper["Isolated GPU Helper (D3D11 + DComp)"]
    Helper --> Picker["Picker Stage (Bound to mon.work · Never covers taskbar)"]
    Helper --> Progman["Progman Desktop-Layer Swapchain (Behind icons & translucent taskbar)"]
    Helper -->|5 min idle| Exit["Clean OS Process Exit (100% GPU VRAM reclaimed)"]
    Helper -->|On Apply| ThemeIPC["theme_state.json + Local\\Tayf.WallpaperChanged"]
```

---

## ⌨️ Shortcuts

<details open>
<summary><strong>View all Picker &amp; Global keyboard shortcuts</strong></summary>

<br />

| Key / Input | Action |
| :--- | :--- |
| `Alt+W` *(customizable)* | Open / close Tayf |
| `Alt+Shift+W` *(customizable)* | Apply a random wallpaper |
| `←` / `→`, scroll wheel, drag | Browse with smooth spring momentum |
| `Enter` / click center card | Apply selected wallpaper |
| `Space` *(hold)* | Peek selected wallpaper full-screen |
| `1` / `2` | Throw selected wallpaper to Monitor 1 or 2 only |
| `S` / `Shift+S` | Cycle picker layout (`Coverflow`, `Cards`, `Orbit`, `Accordion`, `Film Roll`, `Radial Fan`) |
| `T` / `Shift+T` | Cycle GPU shader (`Expand`, `Circle`, `Ripple`, `Wave`, `Diagonal`, `Zoom`, `Burn`, `Random`) |
| `W` / `Shift+W` | Switch source (`Local` ⇄ `Wallhaven` ⇄ `WE`) |
| `Tab` | Local: quick-switch saved folders (`1`–`9` or click) |
| `]` / `[` *(or `N` / `P`)* | Wallhaven: next / previous page |
| `O` | Wallhaven: cycle sorting (`Toplist`, `Hot`, `Views`, `Random`) |
| `U` / `Shift+U` | Wallpaper Engine: set / reset custom HD preview thumbnail |
| `B` | Cycle backdrop (`Transparent`, `Blurred`, `Wallpaper`) |
| `V` / `Q` | Star favorite / filter favorites only |
| `R` | Surprise me (decelerating random spin) |
| `Z` | Undo to previous wallpaper |
| `Type anything` | Instant live search (English &amp; Arabic) |
| `?` (`Shift+/`) | Toggle bottom shortcut hints |
| `C` | Open Settings Studio |
| `Esc` | Close / cancel |

</details>

---

## 🤖 CLI & Tiling WM Automation

<details>
<summary><strong>Drive Tayf from GlazeWM, Komorebi, Stream Deck, or Live Theme IPC</strong></summary>

<br />

```powershell
tayf.exe --picker                  # Open the Picker UI
tayf.exe --settings                # Open Settings Studio
tayf.exe --apply "C:\path\bg.jpg"  # Apply a specific image with your configured GPU shader
tayf.exe --next                    # Next local wallpaper
tayf.exe --prev                    # Previous local wallpaper
tayf.exe --random                  # Random local wallpaper
tayf.exe --we-apply <id_or_json>   # Apply Wallpaper Engine item by Workshop ID or project.json
tayf.exe --we-pause                # Pause Wallpaper Engine
tayf.exe --we-play                 # Resume Wallpaper Engine
tayf.exe --we-stop                 # Stop & completely exit Wallpaper Engine (0 MB)
```

**Live Desktop Theme IPC** — On every wallpaper switch, Tayf atomically writes `%LOCALAPPDATA%\Tayf\theme_state.json`:

```json
{
  "wallpaper_path": "C:\\Wallpapers\\aurora.jpg",
  "accent_hex": "#7AA2F7",
  "palette_hex": ["#7AA2F7", "#7DCFFF", "#BB9AF7", "#17191E", "#ECEEF2"],
  "applied_unix_ms": 1766619600000
}
```

External tools (YASB, Komorebi, GlazeWM, Rainmeter) can wait on the Win32 named event `Local\Tayf.WallpaperChanged` with zero polling.

</details>

---

## 🛠️ Build from Source

<details>
<summary><strong>Compile with Rust (MSVC) on Windows 10/11</strong></summary>

<br />

Requires Rust (`stable-x86_64-pc-windows-msvc`) and Visual Studio C++ Build Tools:

```powershell
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

Output binary: `target\release\tayf.exe`

Build a portable release zip with SHA-256 checksum:

```powershell
pwsh .\scripts\package-release.ps1
```

</details>

---

## 🔒 Privacy & Security

- **Zero Telemetry**: No analytics, no background update polling, and no hidden network traffic.
- **DPAPI-Encrypted Secrets**: Optional Wallhaven API keys are encrypted locally with Windows DPAPI and stripped from exported presets.
- **Transparent Releases**: Every official release includes a reproducible `SHA256SUMS.txt` checksum built directly via [GitHub Actions](.github/workflows/ci-release.yml).

See [SECURITY.md](SECURITY.md) for full details.

---

<div dir="rtl" align="right">

## 🌙 النسخة العربية

**طيف (Tayf)** هو تطبيق خلفيات وانتقالات مفتوح المصدر مبني بلغة **Rust** و**Direct3D 11** خصيصاً لويندوز 10 و 11، مصمم ليجمع بين جماليات لينكس (`Hyprland` / `swww`) وأعلى استقرار وأداء على ويندوز:

- **خفة فائقة**: يستهلك ~3 MB رام و0% معالج بالخمول، مع فتح فوري بأقل من 16ms.
- **7 انتقالات GPU حقيقية**: تمدد، تموج، دائرة، موجة، قطري، تكبير، واحتراق — بدون أي وميض أو تغطية لشريط المهام الشفاف.
- **6 تخطيطات سلسة للعجلة**: كفر فلو، بطاقات، مدار، أكورديون، شريط فيلم، ومروحة بفيزياء ناعمة تدعم 144Hz/180Hz+.
- **3 مصادر متكاملة**: مجلداتك المحلية، Wallhaven بمعاينات HD 1280px، وWallpaper Engine بصفر استهلاك موارد عند التصفح وإغلاق تلقائي كامل عند العودة لخلفية ثابتة.
- **دعم عربي كامل**: واجهة إعدادات وعجلة وساعة وقائمة نظام باللغتين العربية والإنجليزية، مع دعم كامل لاختصارات الكيبورد العربي.

**للبدء السريع:** حمّل `Tayf-v0.5.0-win64.zip` من [صفحة الإصدارات](https://github.com/ivSalah/Tayf/releases/latest)، شغّل `tayf.exe`، واضغط `Alt+W`.

</div>

---

<div align="center">

<p>
  <a href="CHANGELOG.md">Changelog</a>
  &nbsp;·&nbsp;
  <a href="CONTRIBUTING.md">Contributing</a>
  &nbsp;·&nbsp;
  <a href="SECURITY.md">Security</a>
  &nbsp;·&nbsp;
  <a href="https://github.com/ivSalah/Tayf/issues">Report a Bug</a>
</p>

MIT License © 2026 [ivSalah](https://github.com/ivSalah) · Built with Rust &amp; Direct3D 11

</div>
