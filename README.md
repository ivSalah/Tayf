<div align="center">

<br />

<img src="assets/logo.svg" alt="Tayf — Spectral Cascade Brand Mark" width="92" height="92" />

<h1>Tayf &nbsp;·&nbsp; طيف</h1>

<p>
  <strong>The calm, instant, ~3 MB native Rust wallpaper studio for Windows 10 &amp; 11.</strong><br />
  <sub>Direct3D 11 HLSL Transitions · Persistent Zero-Flicker DesktopStage · Unified Opaque Studio · Adaptive Desktop Clock · Zero-Idle Wallpaper Engine</sub>
</p>

<p>
  <a href="https://github.com/ivSalah/Tayf/releases/latest">
    <img src="https://img.shields.io/github/v/release/ivSalah/Tayf?style=for-the-badge&color=7AA2F7&labelColor=11131A&logo=github" alt="Latest Release" />
  </a>
  <a href="https://github.com/ivSalah/Tayf/actions/workflows/ci-release.yml">
    <img src="https://img.shields.io/github/actions/workflow/status/ivSalah/Tayf/ci-release.yml?branch=main&style=for-the-badge&color=34D399&labelColor=11131A&label=CI" alt="CI Status" />
  </a>
  <a href="https://github.com/ivSalah/Tayf/releases/latest">
    <img src="https://img.shields.io/github/downloads/ivSalah/Tayf/total?style=for-the-badge&color=38BDF8&labelColor=11131A" alt="Downloads" />
  </a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-11131A?style=for-the-badge&logo=windows11&logoColor=7AA2F7" alt="Windows 10/11" />
  <img src="https://img.shields.io/badge/Rust-D3D11%20%2B%20D2D-11131A?style=for-the-badge&logo=rust&logoColor=A78BFA" alt="Rust + Direct3D 11 + Direct2D" />
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/License-MIT-A78BFA?style=for-the-badge&labelColor=11131A" alt="MIT License" />
  </a>
</p>

<p>
  <a href="https://github.com/ivSalah/Tayf/releases/latest">
    <img src="https://img.shields.io/badge/%E2%AC%87%20Download%20Tayf%20v0.7.2%20(Portable)-7AA2F7?style=for-the-badge&logoColor=0B0C0F" alt="Download Tayf v0.7.2" />
  </a>
</p>

<p>
  <a href="#highlights">Highlights</a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="#power-tools">Opt-In Power Tools</a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="#quick-start">Quick Start</a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="#shortcuts">Shortcuts</a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="#cli--automation">CLI &amp; IPC</a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="#arabic">العربية</a>
</p>

<br />

<img src="assets/hero-banner.jpg" alt="Tayf v0.7.2 — Calm Dimmed Coverflow Picker, Color Mood Dots, and Keycap Hints on Windows 11" width="100%" />

</div>

<br />

<div align="center">

<table>
  <tr>
    <td align="center" width="25%">
      <h3><code>~3.1 MB</code></h3>
      <sub><strong>Idle Tray Footprint</strong><br />Pure Win32 host · zero resident GPU</sub>
    </td>
    <td align="center" width="25%">
      <h3><code>0.0%</code></h3>
      <sub><strong>Idle CPU &amp; GPU</strong><br />100% event-driven · 0 polling wakeups</sub>
    </td>
    <td align="center" width="25%">
      <h3><code>~5.3 ms</code></h3>
      <sub><strong>Warm Open Latency</strong><br />Locked 180 Hz+ · critically damped springs</sub>
    </td>
    <td align="center" width="25%">
      <h3><code>0 MB</code></h3>
      <sub><strong>Clock &amp; WE When Off</strong><br />Isolated opt-in processes</sub>
    </td>
  </tr>
</table>

</div>

<br />

---

<a id="highlights"></a>

## Highlights

<div align="center">
  <img src="assets/features-bento.jpg" alt="Tayf v0.7.2 — Unified Opaque Studio, Persistent DesktopStage Engine, Adaptive Desktop Clock, and Opt-In Power Tools" width="100%" />
</div>

<br />

<table>
  <tr>
    <td width="50%" valign="top">
      <h3>🌊 Zero-Glitch Persistent DesktopStage</h3>
      Switch <code>A → B → C → D</code> rapidly with zero flicker or old-wallpaper snap-back. A persistent <code>Progman</code> GPU stage keeps swapchains warm across bursts, captures live mid-flight frames in <code>&lt;0.1 ms</code>, coalesces Explorer commits (<code>220 ms</code>), and syncs behind translucent taskbars from <strong>Frame 0</strong> across all 7 HLSL shaders: <code>Expand</code>, <code>Circle</code>, <code>Ripple</code>, <code>Wave</code>, <code>Diagonal</code>, <code>Zoom</code>, and <code>Burn</code>.
    </td>
    <td width="50%" valign="top">
      <h3>🎨 Unified Opaque Studio</h3>
      Built on a single design system (<code>src/theme.rs</code>) with 3 crisp, flash-free opaque themes — <strong>Dark</strong>, pitch-black <strong>OLED Dark</strong>, and <strong>Light</strong> — paired with 5 spectral accents, frame-1 Windows 11 DWM titlebar sync, a calm dimmed theme-aware picker backdrop, shader-matched animated transition previews, and full <code>Reduce motion</code> support.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h3>🎠 6 Fluid Picker Layouts</h3>
      Morph smoothly on the fly with <code>S</code> / <code>Shift+S</code> between <strong>Coverflow</strong>, <strong>Cards</strong>, <strong>Orbit</strong>, <strong>Accordion</strong>, <strong>Film Roll</strong>, and <strong>Radial Fan</strong>. Pressing <code>Alt+W</code> locks onto your real active wallpaper with truthful zoom-out motion, subtle mouse-follow sheen, per-style scroll memory, and a <code>WFT3</code> compressed thumbnail cache.
    </td>
    <td width="50%" valign="top">
      <h3>🕰️ Adaptive Desktop Clock (<code>--clock</code>)</h3>
      Optional Mond-inspired desktop timepiece rendered with <strong>Direct2D + DirectWrite</strong> per-pixel alpha and soft layered shadows. Includes <strong>5 presets</strong> (<code>Mond Classic</code>, <code>Editorial</code>, <code>Soft Pill</code>, <code>Stacked Bold</code>, <code>Minimal Line</code>), tabular digits, drag-and-lock placement, English &amp; Arabic formatting, live wallpaper accent sync, and <code>0 MB</code> overhead when turned off.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h3>🌐 Local · Wallhaven HD · Wallpaper Engine</h3>
      Browse unlimited local folders (quick-switch up to 9 with <code>Tab</code>), stream <strong>Wallhaven</strong> with progressive <strong>1280 px HD</strong> disk-cached previews &amp; DPAPI-encrypted API keys, and control <strong>multi-monitor Wallpaper Engine</strong> with a <em>True Live Reveal</em> cutout shader that exits WE completely (<code>0 MB</code>) when switching back to a static image.
    </td>
    <td width="50%" valign="top">
      <h3>🌍 Bilingual by Design (English &amp; العربية)</h3>
      Switch Settings Studio, Picker HUD, Command Palette, Desktop Clock, and Tray menu live between <strong>English</strong> and <strong>Arabic (العربية)</strong> — complete with RTL layout mirroring, Arabic keyboard shortcut support, <code>Ctrl+F</code> settings search, and secret-free settings export/import.
    </td>
  </tr>
</table>

<br />

---

<a id="power-tools"></a>

## Opt-In Power Tools

Every power feature in Tayf is **off by default** — zero clutter and zero background cost unless you turn it on in Settings.

| Feature | What It Does | Trigger |
| :--- | :--- | :--- |
| **Wallpaper Palette Export** | Extracts 5 wallpaper swatches + harmonized 16-color ANSI scheme to JSON or **Windows Terminal** *(automatically backs up `settings.json` first)* | Settings → Appearance |
| **Full-Screen Preview** | Preview any wallpaper edge-to-edge before applying; browse with `←` / `→`; `Esc` restores cleanly with zero desktop change | `Enter` / `Esc` |
| **Picker Command Palette** | Fuzzy-search and run any layout, source, preview, profile, or palette action in English or Arabic | `Ctrl+K` / `Ctrl+P` |
| **Custom Hotkeys + Conflict Check** | Validates syntax, duplicate bindings, reserved Windows shortcuts, and live OS `RegisterHotKey` collisions | Settings → General |
| **Wallpaper Profiles** | Bundle a wallpaper folder, transition shader, and spectral accent into one-click workspace profiles | Settings / `Ctrl+K` |
| **Collections & `#tag` Search** | Organize wallpapers into custom collections and filter instantly with `#tag` | `G` / `Shift+G` |
| **Search by Accent Color** | Rank wallpapers by perceptual proximity to `#RRGGBB`, `color:blue`, or `لون:أزرق` | Type in Picker |
| **Wallpaper History & Drag-Drop** | Revisit up to 40 recent wallpapers (`H`) or drop any image/folder straight onto the Picker | `H` / Drag &amp; Drop |
| **Duplicate Finder (Safe)** | 2-stage hash + byte-exact scanner with two-step confirmation; deletes strictly via **Windows Recycle Bin** | Settings → Library |
| **Game/Battery & Day/Night Mode** | Automatically pauses switching/effects in fullscreen games or on battery, and switches folders by local hour | Settings → General |

<details>
<summary><strong>Measured Benchmarks (Windows 11 26H2 · Ryzen 5 5600X · RTX 4060 · 2560×1440 @ 180 Hz)</strong></summary>

<br />

| Metric | Measured (`v0.7.2`) | Notes |
| :--- | :---: | :--- |
| **Idle Tray Daemon RAM** | **`3.08 MB`** Private | `0.000%` CPU &amp; GPU · `0` idle polling wakeups/sec |
| **Warm Open-to-First-Frame** | **`4.94 – 5.32 ms`** | Target `&lt; 8 ms` via warm isolated `--gpu-helper` |
| **180 Hz Frame Pacing (avg / p99)** | **`5.56 / 6.78 ms`** | Waitable swapchain (`MaxFrameLatency = 1`) + `DwmFlush` |
| **Warm CPU Render Time (avg)** | **`0.74 – 0.98 ms`** | Zero disk, decode, or network I/O on UI thread |
| **Open-Picker RAM (Warm Private)** | **`117.6 MB`** | 10 MB `ThumbMemCache` cap · reclaimed on 5 min idle |
| **Compressed Disk Cache (`WFT3`)** | **`37.3 MB`** *(117 files)* | WIC-JPEG thumbnails, capped at 80 MB LRU |
| **Portable Binary Size** | **`6.73 MB`** (`3.53 MB` zip) | Standalone native `.exe` · 65 passing unit tests |

</details>

<br />

---

<a id="quick-start"></a>

## Quick Start

1. Download **`Tayf-v0.7.2-win64.zip`** from [**GitHub Releases**](https://github.com/ivSalah/Tayf/releases/latest) and extract `tayf.exe` *(~6.7 MB standalone binary, no installer required)*.
2. Launch **`tayf.exe`** — the tray daemon starts quietly at **~3 MB RAM** and **0% CPU**.
3. Press **`Alt+W`** to summon Tayf, scroll or type to filter, and hit **`Enter`** to transition smoothly.
4. Press **`C`** *(or right-click the tray icon → Settings)* to pick themes, enable the **Desktop Clock** or opt-in power tools, or switch between **English** and **العربية**.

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
    Stage -->|"Coalesced Commit"| IPC
    Tray -.->|"Opt-in"| Clock
    IPC -.->|"Live Accent Sync"| Clock
    Helper -->|"5 min idle"| Exit["Clean Exit · 100% VRAM Reclaimed"]
```

<br />

---

<a id="shortcuts"></a>

## Shortcuts

<details open>
<summary><strong>Picker &amp; Global Keyboard Shortcuts</strong></summary>

<br />

| Key / Input | Action |
| :--- | :--- |
| `Alt+W` *(customizable)* | Open / dismiss Tayf Picker |
| `Alt+Shift+W` *(customizable)* | Apply a random wallpaper immediately |
| `←` / `→`, wheel, drag | Browse with critically damped momentum |
| `Enter` / click center card | Apply wallpaper *(or open Full-Screen Preview when enabled)* |
| `Space` *(hold)* | Peek selected wallpaper full-screen |
| `Ctrl+K` / `Ctrl+P` | Open searchable Command Palette *(opt-in)* |
| `1` / `2` | Throw selected wallpaper to Display 1 or 2 only |
| `S` / `Shift+S` | Cycle layout (`Coverflow`, `Cards`, `Orbit`, `Accordion`, `Film Roll`, `Radial Fan`) |
| `T` / `Shift+T` | Cycle GPU shader (`Expand`, `Circle`, `Ripple`, `Wave`, `Diagonal`, `Zoom`, `Burn`, `Random`) |
| `W` / `Shift+W` | Switch source (`Local` ⇄ `Wallhaven` ⇄ `Wallpaper Engine`) |
| `Tab` | Local: quick-switch saved folders (`1`–`9` or click) |
| `G` / `Shift+G` | Collections: cycle filter / toggle tag *(opt-in)* |
| `H` | Local: toggle recent Wallpaper History *(opt-in)* |
| `]` / `[` *(or `N` / `P`)* | Wallhaven: next / previous page |
| `O` | Wallhaven: cycle sorting (`Toplist`, `Hot`, `Views`, `Random`) |
| `U` / `Shift+U` | Wallpaper Engine: set / reset custom HD thumbnail |
| `V` / `Q` | Toggle favorite / filter favorites only |
| `R` / `Z` | Surprise spin / undo to previous wallpaper |
| `Type anything` | Live search by name, `#tag`, or color (`#7AA2F7`, `color:blue`, `لون:أزرق`) |
| `?` / `C` / `Esc` | Toggle hints / open Settings Studio / restore preview or close |

</details>

---

<a id="cli--automation"></a>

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
tayf.exe --self-test               # Run headless hardware & rendering diagnostics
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
<summary><strong>Zero telemetry, DPAPI secret encryption, and attested CI builds</strong></summary>

<br />

- **Zero Telemetry**: No analytics, no background update checks, and zero network activity unless you browse Wallhaven or click *Check for updates*.
- **DPAPI-Encrypted Secrets**: Optional Wallhaven API keys are encrypted locally with Windows DPAPI and strictly stripped from exported settings.
- **Safe Backups & Recycle Bin Only**: Windows Terminal scheme export always backs up `settings.json` first, and Duplicate Finder deletes exclusively to the Windows Recycle Bin after explicit confirmation.
- **Attested CI Releases**: Official zips and `SHA256SUMS.txt` checksums are built and cryptographically attested via [GitHub Actions](.github/workflows/ci-release.yml).

See [SECURITY.md](SECURITY.md) for our disclosure policy.

</details>

<br />

---

<a id="arabic"></a>
<div dir="rtl" align="right">

## 🌙 النسخة العربية

**طيف (Tayf)** هو استوديو خلفيات وانتقالات مفتوح المصدر مبني بالكامل بلغة **Rust** و**Direct3D 11** و**Direct2D** خصيصاً لويندوز 10 و 11 — صُمّم ليكون هادئاً، فورياً، وأخف ما يمكن على جهازك:

- **خفة فائقة وسرعة فورية:** ~3.1 MB رام و 0% معالج/كرت شاشة بالخمول مع 0 استيقاظات بالثانية، وفتح فوري بأقل من `6ms` مع ثبات تام على شاشات `180Hz+`.
- **تبديل سريع بلا أي قلتشات (`DesktopStage`):** مسرح GPU مستمر يلتقط الإطار الحي لحظياً بأقل من `0.1ms`، يدمج طلبات Explorer تلقائياً، ويتزامن من الإطار صفر خلف شريط المهام الشفاف عبر 7 انتقالات HLSL بدون أي وميض.
- **تصميم موحّد وصافٍ بلا وميض:** 3 سمات صافية (**داكن**، **أوليد أسود نقي**، **فاتح**) مع 5 ألوان طيفية، تزامن فوري لشريط العنوان، معاينات انتقال متحركة مطابقة للشيدر، وخلفية منتقي هادئة متكيفة مع السمة.
- **ساعة سطح المكتب التفاعلية (`--clock`):** مستلهمة من Mond برسوم Direct2D ناعمة، 5 أنماط (`Mond Classic`، `Editorial`، `Soft Pill`، `Stacked Bold`، `Minimal Line`)، سحب حر وقفل موقع، دعم العربية والإنجليزية، وتفاعل تلقائي مع لون الخلفية — وتستهلك **`0 MB`** عند إيقافها.
- **6 تخطيطات و 3 مصادر متكاملة:** مجلداتك المحلية (بكاش `WFT3` مضغوط)، و**Wallhaven** بجودة `1280px HD`، وتحكم كامل بـ **Wallpaper Engine** على كل الشاشات مع إغلاق فوري تام (`0 MB`) عند العودة للخلفيات الثابتة.
- **أدوات احترافية اختيارية بالكامل (مغلقة افتراضياً):** تصدير لوحة ألوان الخلفية كـ JSON أو لـ **Windows Terminal** (مع نسخة احتياطية تلقائية)، المعاينة بملء الشاشة قبل التطبيق مع الاستعادة بـ `Esc`، لوحة الأوامر (`Ctrl+K`)، اختصارات مخصصة مع كشف التعارض، ملفات التعريف (Profiles)، المجموعات والوسوم (`#tag`)، البحث حسب اللون (`لون:أزرق`)، سجل الخلفيات (`H`)، السحب والإفلات، ومكتشف الصور المكررة (عبر سلة المحذوفات فقط).

**للبدء السريع:** حمّل **`Tayf-v0.7.2-win64.zip`** من [صفحة الإصدارات](https://github.com/ivSalah/Tayf/releases/latest)، شغّل `tayf.exe`، واضغط `Alt+W`.

</div>

<br />

---

<div align="center">

<p>
  <a href="CHANGELOG.md">Changelog</a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="REPORT_V1.md">Benchmarks</a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="CONTRIBUTING.md">Contributing</a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="SECURITY.md">Security</a>
  &nbsp;&nbsp;·&nbsp;&nbsp;
  <a href="https://github.com/ivSalah/Tayf/issues">Issues</a>
</p>

<sub>MIT License © 2026 <a href="https://github.com/ivSalah">ivSalah</a> · Built natively with Rust, Direct3D 11 &amp; Direct2D</sub>

</div>
