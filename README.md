<div align="center">

<br />

<img src="assets/logo.svg" alt="Tayf — Spectral Cascade Brand Mark" width="96" height="96" />

<h1>Tayf &nbsp;·&nbsp; طيف</h1>

<p>
  <strong>Calm, instant, ultra-lightweight wallpaper studio for Windows 10 &amp; 11.</strong><br />
  <sub>Native Rust · Direct3D 11 HLSL Transitions · True Transparent HyperGlass · Adaptive Desktop Clock · Zero-Idle Wallpaper Engine</sub>
</p>

<p>
  <a href="https://github.com/ivSalah/Tayf/releases/latest">
    <img src="https://img.shields.io/github/v/release/ivSalah/Tayf?style=for-the-badge&color=7AA2F7&labelColor=131620&logo=github" alt="Latest Release" />
  </a>
  <a href="https://github.com/ivSalah/Tayf/actions/workflows/ci-release.yml">
    <img src="https://img.shields.io/github/actions/workflow/status/ivSalah/Tayf/ci-release.yml?branch=main&style=for-the-badge&color=6EE7B7&labelColor=131620&label=CI" alt="CI Status" />
  </a>
  <a href="https://github.com/ivSalah/Tayf/releases/latest">
    <img src="https://img.shields.io/github/downloads/ivSalah/Tayf/total?style=for-the-badge&color=38BDF8&labelColor=131620" alt="Downloads" />
  </a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-131620?style=for-the-badge&logo=windows11&logoColor=7AA2F7" alt="Windows 10/11" />
  <img src="https://img.shields.io/badge/Rust-D3D11%20%2B%20D2D-131620?style=for-the-badge&logo=rust&logoColor=A78BFA" alt="Rust + Direct3D 11 + Direct2D" />
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/License-MIT-A78BFA?style=for-the-badge&labelColor=131620" alt="MIT License" />
  </a>
</p>

<p>
  <a href="https://github.com/ivSalah/Tayf/releases/latest"><strong>⬇ Download Tayf v0.7.0 (Portable)</strong></a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="#whats-inside">Overview</a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="#quick-start">Quick Start</a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="#shortcuts">Shortcuts</a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="#cli--automation">CLI</a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="#arabic">العربية</a>
</p>

<br />

<img src="assets/hero-banner.jpg" alt="Tayf v0.7.0 — Floating Coverflow Picker, Mond Classic Adaptive Desktop Clock, and Translucent Taskbar" width="100%" />

</div>

<br />

<div align="center">

<table>
  <tr>
    <td align="center" width="25%">
      <h3><code>~3 MB</code></h3>
      <sub><strong>Idle Tray Footprint</strong><br />Pure Win32 host · zero resident GPU</sub>
    </td>
    <td align="center" width="25%">
      <h3><code>0.0%</code></h3>
      <sub><strong>Idle CPU &amp; GPU</strong><br />Event-driven · zero polling</sub>
    </td>
    <td align="center" width="25%">
      <h3><code>&lt; 16 ms</code></h3>
      <sub><strong>Warm Open Latency</strong><br />60–240 Hz+ critically damped springs</sub>
    </td>
    <td align="center" width="25%">
      <h3><code>0 MB</code></h3>
      <sub><strong>Clock &amp; WE When Off</strong><br />Opt-in isolated processes</sub>
    </td>
  </tr>
</table>

</div>

<br />

---

## What's Inside

<div align="center">
  <img src="assets/features-bento.jpg" alt="Tayf v0.7.0 — True Transparent HyperGlass Studio, Persistent DesktopStage GPU Transitions, Adaptive Desktop Clock, and 6 Fluid Layouts" width="100%" />
</div>

<br />

<table>
  <tr>
    <td width="50%" valign="top">
      <h3>🌊 Zero-Glitch Persistent DesktopStage</h3>
      Rapidly switch <code>A → B → C → D</code> with zero flicker or old-wallpaper snap-back. A persistent <code>Progman</code> GPU stage keeps swapchains live across rapid bursts, captures mid-flight frames in <code>&lt;0.1 ms</code>, coalesces Explorer commits (<code>220 ms</code>), and syncs behind translucent taskbars from <strong>Frame 0</strong> across all 7 HLSL shaders (<code>Expand</code>, <code>Circle</code>, <code>Ripple</code>, <code>Wave</code>, <code>Diagonal</code>, <code>Zoom</code>, <code>Burn</code>).
    </td>
    <td width="50%" valign="top">
      <h3>🪟 True Transparent HyperGlass Studio</h3>
      Live Windows 11 <strong>Acrylic</strong>, <strong>Mica Alt</strong>, and <strong>Clear Glass</strong> translucency via native DWM composition (<code>DwmExtendFrameIntoClientArea</code> + transparent framebuffer), paired with <strong>Dark</strong>, pitch-black <strong>OLED</strong>, and <strong>Light</strong> themes, 5 spectral accents, and real-time <em>Glass Tint</em> &amp; <em>Edge Refraction</em> controls.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h3>🕰️ Adaptive Desktop Clock (<code>--clock</code>)</h3>
      Optional Mond-inspired desktop timepiece rendered with <strong>Direct2D + DirectWrite</strong> per-pixel alpha (zero jagged edges) and layered soft shadows. Includes <strong>5 curated presets</strong> (<code>Mond Classic</code>, <code>Editorial</code>, <code>Glass Pill</code>, <code>Stacked Bold</code>, <code>Minimal Line</code>), tabular digits, drag-to-place &amp; click-through lock, Arabic &amp; English formatting, live wallpaper accent sync, and <code>0 MB</code> overhead when turned off.
    </td>
    <td width="50%" valign="top">
      <h3>🎠 6 Fluid Picker Layouts</h3>
      Switch live with <code>S</code> / <code>Shift+S</code> between <strong>Coverflow</strong>, <strong>Cards</strong>, <strong>Orbit</strong>, <strong>Accordion</strong>, <strong>Film Roll</strong>, and <strong>Radial Fan</strong>. Opening <code>Alt+W</code> synchronously locks onto your actual active desktop wallpaper with truthful zoom-out motion, smooth hover sheen, and per-style scroll memory.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h3>🌐 Local · Wallhaven HD · Wallpaper Engine</h3>
      Browse unlimited local folders (quick-switch up to 9 with <code>Tab</code>), stream <strong>Wallhaven</strong> with progressive <strong>1280 px HD</strong> previews &amp; DPAPI-encrypted API keys, and control <strong>multi-monitor Wallpaper Engine</strong> with a <em>True Live Reveal</em> cutout shader that completely exits WE (<code>0 MB</code>) when you return to a static wallpaper.
    </td>
    <td width="50%" valign="top">
      <h3>🌍 Bilingual by Design (English &amp; العربية)</h3>
      Toggle the Settings Studio, Picker HUD, Desktop Clock, and Tray menu live between <strong>English</strong> and <strong>Arabic (العربية)</strong> — with clean RTL shaping, native DirectWrite typography, full Arabic keyboard shortcut support, <code>Ctrl+F</code> settings search, and secret-free preset sharing.
    </td>
  </tr>
</table>

<br />

---

## Quick Start

1. Download **`Tayf-v0.7.0-win64.zip`** from [**GitHub Releases**](https://github.com/ivSalah/Tayf/releases/latest) and extract `tayf.exe` *(~6.4 MB standalone binary, no installer required)*.
2. Launch **`tayf.exe`** — the tray daemon starts quietly at **~3 MB RAM**.
3. Press **`Alt+W`** to summon Tayf, scroll or type to filter, and hit **`Enter`** to transition smoothly.
4. Press **`C`** *(or right-click the tray icon → Settings)* to explore **HyperGlass**, enable the **Desktop Clock**, pick your layout & shader, or switch language (`English` / `العربية`).

<br />

---

## Architecture

```mermaid
flowchart LR
    Tray["Tray Daemon<br/>Pure Win32 · ~3 MB · 0% CPU"]
    Helper["GPU Helper (--gpu-helper)<br/>Warm D3D11 + DirectComposition"]
    Stage["Persistent DesktopStage<br/>Progman Child · Frame-0 Taskbar Sync"]
    Clock["Adaptive Clock (--clock)<br/>Opt-in Direct2D Alpha · 0 MB Off"]
    IPC["Live Theme IPC<br/>theme_state.json + Named Event"]

    Tray -->|"< 0.1 ms Event"| Helper
    Helper --> Stage
    Stage -->|"Winning Commit"| IPC
    Tray -.->|"Opt-in"| Clock
    IPC -.->|"Live Accent Sync"| Clock
    Helper -->|"5 min idle"| Exit["Clean Exit · 100% VRAM Reclaimed"]
```

<br />

---

## Shortcuts

<details open>
<summary><strong>Picker &amp; Global Keyboard Shortcuts</strong></summary>

<br />

| Key / Input | Action |
| :--- | :--- |
| `Alt+W` *(customizable)* | Open / dismiss Tayf Picker |
| `Alt+Shift+W` *(customizable)* | Apply a random wallpaper immediately |
| `←` / `→`, scroll wheel, drag | Browse with critically damped momentum |
| `Enter` / click center card | Apply wallpaper with active GPU shader |
| `Space` *(hold)* | Peek selected wallpaper full-screen |
| `1` / `2` | Throw selected wallpaper to Display 1 or 2 only |
| `S` / `Shift+S` | Cycle picker layout (`Coverflow`, `Cards`, `Orbit`, `Accordion`, `Film Roll`, `Radial Fan`) |
| `T` / `Shift+T` | Cycle GPU shader (`Expand`, `Circle`, `Ripple`, `Wave`, `Diagonal`, `Zoom`, `Burn`, `Random`) |
| `W` / `Shift+W` | Switch source (`Local` ⇄ `Wallhaven` ⇄ `Wallpaper Engine`) |
| `Tab` | Local: quick-switch saved folders (`1`–`9` or click) |
| `]` / `[` *(or `N` / `P`)* | Wallhaven: next / previous page |
| `O` | Wallhaven: cycle sorting (`Toplist`, `Hot`, `Views`, `Random`) |
| `U` / `Shift+U` | Wallpaper Engine: set / reset custom HD thumbnail |
| `B` | Cycle backdrop (`Transparent`, `Blurred`, `Wallpaper`) |
| `V` / `Q` | Toggle favorite / filter favorites only |
| `R` / `Z` | Surprise spin / undo to previous wallpaper |
| `Type anything` | Instant live search (English &amp; Arabic) |
| `?` / `C` / `Esc` | Toggle hints / open Settings Studio / close or cancel |

</details>

---

## CLI & Automation

<details>
<summary><strong>Script Tayf from GlazeWM, Komorebi, Stream Deck, or Live Theme IPC</strong></summary>

<br />

```powershell
tayf.exe --picker                  # Open the floating Picker
tayf.exe --settings                # Open Settings Studio
tayf.exe --clock                   # Launch the Adaptive Desktop Clock process
tayf.exe --apply "C:\path\bg.jpg"  # Apply a specific image with your GPU transition
tayf.exe --next                    # Next local wallpaper
tayf.exe --prev                    # Previous local wallpaper
tayf.exe --random                  # Random local wallpaper
tayf.exe --we-apply <id_or_json>   # Apply Wallpaper Engine scene across configured displays
tayf.exe --we-pause                # Pause Wallpaper Engine
tayf.exe --we-play                 # Resume Wallpaper Engine
tayf.exe --we-stop                 # Stop & completely exit Wallpaper Engine (0 MB)
tayf.exe --self-test               # Run all 17 headless hardware & rendering diagnostics
```

**Live Desktop Theme IPC** — On every winning transition, Tayf atomically writes `%LOCALAPPDATA%\Tayf\theme_state.json` and signals the Win32 named event `Local\Tayf.WallpaperChanged` (zero polling required):

```json
{
  "wallpaper_path": "C:\\Wallpapers\\nordic-aurora.jpg",
  "accent_hex": "#7AA2F7",
  "palette_hex": ["#7AA2F7", "#38BDF8", "#A78BFA", "#17191E", "#ECEEF2"],
  "applied_unix_ms": 1766754900000
}
```

</details>

---

## Build from Source

<details>
<summary><strong>Compile natively with Rust (MSVC) on Windows 10/11</strong></summary>

<br />

Requires Rust (`stable-x86_64-pc-windows-msvc`) and Visual Studio C++ Build Tools:

```powershell
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
.\target\release\tayf.exe --self-test
```

Package a portable release zip + SHA-256 checksum:

```powershell
pwsh .\scripts\package-release.ps1
```

</details>

---

## Privacy & Security

<details>
<summary><strong>Zero telemetry, local DPAPI encryption, and verifiable builds</strong></summary>

<br />

- **Zero Telemetry**: No analytics, no background update checks, and zero network activity unless you browse Wallhaven or click *Check for updates*.
- **DPAPI-Encrypted Secrets**: Optional Wallhaven API keys are encrypted locally using Windows DPAPI and stripped from exported presets.
- **Reproducible CI Releases**: Official zips and `SHA256SUMS.txt` checksums are built directly on [GitHub Actions](.github/workflows/ci-release.yml).

See [SECURITY.md](SECURITY.md) for our disclosure policy.

</details>

<br />

---

<a id="arabic"></a>
<div dir="rtl" align="right">

## 🌙 النسخة العربية

**طيف (Tayf)** هو استوديو خلفيات وانتقالات مفتوح المصدر مبني بالكامل بلغة **Rust** و**Direct3D 11** و**Direct2D** خصيصاً لويندوز 10 و 11 — يجمع بين الهدوء البصري وأقصى سرعة واستقرار:

- **خفة استثنائية:** ~3 MB رام و 0% معالج بالخمول، فتح فوري بأقل من 16ms، وتوقف تام للموارد عند عدم الاستخدام.
- **تبديل سريع بلا أي قلتشات (`DesktopStage`):** مسرح GPU مستمر يلتقط الإطار الحي لحظياً، يدمج طلبات Explorer تلقائياً، ويتزامن من الإطار صفر خلف شريط المهام الشفاف بدون أي وميض.
- **ثيم HyperGlass زجاجي حقيقي:** شفافية Windows 11 Acrylic و Mica Alt الحية مع 4 سمات (داكن، أوليد أسود، فاتح، هايبر جلاس)، 5 ألوان طيفية، وسلايدرات فورية للشفافية وتوهج الحواف.
- **ساعة سطح المكتب التفاعلية (`--clock`):** مستلهمة من Mond برسوم Direct2D ناعمة بلا حواف مكسرة، 5 أنماط جاهزة، سحب حر وقفل موقع، دعم العربية والإنجليزية، وتفاعل تلقائي مع لون الخلفية — وتستهلك **0 MB** عند إيقافها.
- **6 تخطيطات و 3 مصادر متكاملة:** مجلداتك المحلية، Wallhaven بجودة 1280px HD، وتحكم كامل بـ Wallpaper Engine على كل الشاشات مع إغلاق فوري تام عند العودة للخلفيات الثابتة.

**للبدء السريع:** حمّل **`Tayf-v0.7.0-win64.zip`** من [صفحة الإصدارات](https://github.com/ivSalah/Tayf/releases/latest)، شغّل `tayf.exe`، واضغط `Alt+W`.

</div>

<br />

---

<div align="center">

<p>
  <a href="CHANGELOG.md">Changelog</a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="CONTRIBUTING.md">Contributing</a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="SECURITY.md">Security</a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="https://github.com/ivSalah/Tayf/issues">Issues</a>
</p>

<sub>MIT License © 2026 <a href="https://github.com/ivSalah">ivSalah</a> · Built natively with Rust, Direct3D 11 &amp; Direct2D</sub>

</div>
