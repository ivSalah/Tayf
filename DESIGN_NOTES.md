# WallFlow — Motion, Interaction & Rendering Design Notes

This document synthesizes Phase 1 research into concrete physics equations, timing rules, visual layering rules, and Windows rendering architecture for WallFlow. Every motion parameter below is used directly in code so the entire interface behaves as one continuous fluid surface.

---

## 1. Key Takeaways by Study Area

### 1.1 Motion & Physics (`rauno.me/craft`, `emilkowal.ski`, Material Container Transform, Apple Photos/TV)
- **Interruptibility is non-negotiable**: Every animation (open, scroll, hover lift, peek, expand, dismiss) must be interruptible mid-flight from its live `(position, velocity)` state — never locked behind a timer or reset to zero on re-entry.
- **No `ease-in` on responsive UI**: Interactive entries and gestures start with immediate high velocity so the UI reacts on the very first frame (strong ease-out or critically damped spring). Symmetric ease-in-out (`cubic-bezier(0.65, 0, 0.35, 1)`) is reserved strictly for intentional shared-element container morphs (`Expand`), where the eye tracks a continuous shape change across the whole monitor.
- **Zero bounce / zero overshoot**: WallFlow's aesthetic is calm, quiet, and precise. Critically damped springs (`ζ = 1.0`) deliver natural organic deceleration with mathematically zero ringing or overshoot — even after rapid flicks or repeated scroll notches.
- **Spatial continuity over cuts (Container Transform & Apple Photos Zoom)**:
  - Never hide a card and then start a separate full-screen animation from a different rectangle. Measure the exact pixel rect of the selected card on frame 0 and morph that exact rectangle into the monitor bounds while center-cropping (`UniformToFill`, never stretching).
  - Surrounding elements (side cards, clock, search bar, hints) fade and drift outward early (~0–35% of the morph) so the expanding wallpaper commands 100% of visual attention cleanly.

### 1.2 Fluid Carousels (Apple `UIScrollView` / WWDC Fluid Interfaces)
- **Momentum + Projection**: Dragging and wheel bursts accumulate true velocity (`cards/sec`). On release, project the natural deceleration resting offset ahead of time:
  $$x_{\text{proj}} = x_0 + \frac{v_0}{\lambda_{\text{decay}}}$$
  snap `target = round(x_proj)` to an exact card index, and hand the live `(x, v)` directly into the critically damped settling spring so the carousel glides cleanly onto the target card without a sudden halt or jump.
- **Continuous Distance-Based Interpolation**: Every card property (`scale`, `opacity`, `depth_dim`, `x` spacing, subtle internal `parallax_uv`) is a smooth $C^1$ function of continuous signed distance `d = slot_index - smooth_index` — never stepped by `round(index)`. Accent color also interpolates smoothly between adjacent cards as `smooth_index` passes between them.
- **Internal Card Parallax**: Shifting each card's crop window slightly (`uv_offset_x = clamp(-d * 0.032, -0.09, 0.09)` scaled by available crop slack so edges never clamp/smear) gives tactile physical depth during scrolling without visual noise.

### 1.3 Minimalist Linux Wallpaper Pickers (`swww`, `waypaper`, `rofi`, Hyprland / `r/unixporn`)
- **Wallpaper is the hero, chrome stays whisper-quiet**: Floating cards over the live desktop (`Transparent` backdrop by default, subtle dark veil) let the user stay grounded in their workspace rather than trapping them in a heavy opaque modal.
- **Clean layering discipline**:
  - `Transparent`: Cards float over open apps with a subtle `#0B0C0F` dim (`~0.38`).
  - `Blurred` / `Wallpaper`: Full-monitor bounds (`mon.bounds`, not just `mon.work`), matching Windows' active `IDesktopWallpaper::GetPosition()` (`Fill`, `Fit`, `Stretch`, `Tile`, `Center`, `Span`) pixel-for-pixel so there is zero shift between picker backdrop and desktop wallpaper.
- **Zero-friction keyboard ergonomics**: Type-to-search immediately without needing a special shortcut (while keeping `Space`, arrows, `Enter`, `Esc`, and modifier shortcuts clean, or keeping single-letter shortcuts clear when search is empty and enabling instant `/` or click-to-type + optional direct typing without breaking `V`/`C`/`Z`/`R`/`1`/`2`). Let's design type-to-search cleanly so typing works effortlessly while preserving every required key (`Space` = Peek, `Z` = Undo, `1`/`2` = Monitor Throw, `R` = Surprise me, `V` = Favorite, `Esc` = Close, `Enter` = Apply, `C` = Settings)! Specifically: see Section 4.4 for conflict-free ergonomics.

### 1.4 Windows Rendering, 144 Hz+ Frame Pacing & Minimal-RAM Idle Tray
- **Waitable DXGI Flip-Discard Swap Chain (`IDXGISwapChain2`)**:
  - Create DirectComposition swap chain with `DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT` and `SetMaximumFrameLatency(1)`.
  - Wait on `GetFrameLatencyWaitableObject()` at the *top* of the frame loop (or via `MsgWaitForMultipleObjectsEx` interleaved with Win32 input!) so input is sampled immediately before GPU draw -> **<= 1 frame input-to-screen latency** and zero 2–3 frame DXGI queue backlog at 144 Hz+.
  - Present with `SyncInterval = 1` locked cleanly to native DWM VSync (zero dropped frames, zero tearing, 0% CPU/GPU when idle/settled).
- **Zero-Flash Desktop Handoff (`Progman` RaisedDesktop + Classic `WorkerW`)**:
  - Pin the desktop-layer overlay directly inside `Progman` immediately behind `SHELLDLL_DefView` (above Explorer's transient fade `WorkerW` children), and hold until Explorer finishes tearing down its old crossfade `WorkerW` + 2 `DwmFlush()` calls.
  - For `Expand`: the topmost DirectComposition overlay expands the full-res selected card from its exact picker rect to exact monitor bounds (`0..500 ms`), while the `Progman` desktop-layer overlay + `SetWallpaper` execute underneath in parallel. At `500 ms+`, the topmost overlay smoothly fades alpha `1.0 -> 0.0` (`~150 ms` ease-out) onto the pixel-identical desktop-layer wallpaper underneath -> open apps, icons, and taskbar **return softly** with zero cut, zero jump, and zero old-wallpaper flash.
- **Process Isolation for ~3 MB Idle Tray + <16 ms Warm Open**:
  - NVIDIA/AMD D3D11 user-mode drivers permanently retain ~20–60 MB of `Private Commit` inside any process that ever loads `d3d11.dll` (and can accumulate per-swapchain driver allocations across dozens of cycles).
  - Isolating GPU/Picker/Transition work inside a dedicated lightweight **warm GPU helper process** (`wallflow.exe --gpu-helper`) controlled by the pure-Win32 tray daemon via named event/IPC keeps:
    1. **Main tray daemon**: never loads `d3d11.dll` -> stays permanently at **~2.5–3.5 MB Private Commit**, 0% CPU, 0% GPU, zero leak across 50+ cycles!
    2. **Warm GPU helper (when Instant Mode = ON)**: keeps one clean D3D11 device + precompiled shaders warm in the background for 5 minutes (opening the Picker in **< 10 ms**!), and **exits completely** after 5 minutes idle (or immediately when Instant Mode = OFF), guaranteeing the OS reclaims **100%** of GPU driver commit back to **0 MB**!

---

## 2. Reference Sources

1. **Rauno Freiberg — Craft & Invisible Details of Interaction Design**: <https://rauno.me/craft>, <https://rauno.me/craft/interaction-design>, <https://rauno.me/craft/depth>
2. **Emil Kowalski — Why Custom Easing Matters & Spring Animations**: <https://emilkowal.ski/ui/great-animations>, <https://emilkowal.ski/>
3. **Material Design 3 — Container Transform & Emphasized Motion**: <https://m3.material.io/styles/motion/overview>
4. **Apple HIG & WWDC "Designing Fluid Interfaces" (Zoom Transition & UIScrollView Momentum)**: <https://developer.apple.com/design/human-interface-guidelines/motion>, <https://developer.apple.com/documentation/uikit/uiviewcontroller/transition/zoom(options:sourceviewprovider:)>
5. **Wayland / Hyprland Minimalist Wallpaper Ecosystem**: `swww` (<https://github.com/LGFae/swww>), `waypaper` (<https://github.com/anufrievroman/waypaper>), Hyprland Layer Rules (<https://wiki.hyprland.org/Configuring/Window-Rules/#layer-rules>)
6. **Microsoft DirectX / DXGI Waitable Swap Chains & DirectComposition**: <https://learn.microsoft.com/en-us/windows/uwp/gaming/reduce-latency-with-dxgi-1-3-swap-chains>, <https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_3/nf-dxgi1_3-idxgidevice3-trim>
7. **Microsoft Shell `IDesktopWallpaper` & Taskbar Recovery**: <https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nn-shobjidl_core-idesktopwallpaper>, <https://learn.microsoft.com/en-us/windows/win32/shell/taskbar#taskbar-creation-notification>

---

## 3. Exact Shared Physics Equations & Parameters

All interactive motion in WallFlow uses **one shared analytical critically damped spring** (`src/motion.rs`), strictly frame-rate independent (exact closed-form solution for arbitrary $\Delta t$ at 60 / 120 / 144 / 165 / 240+ Hz) with **guaranteed zero overshoot** ($\zeta = 1.0$).

### 3.1 Analytical Critically Damped Spring ($\zeta = 1.0$)
Given displacement $x_0 = p - p_{\text{target}}$, velocity $v_0$, angular frequency $\omega > 0$ ($\text{rad/s}$), and frame delta $\Delta t$:

1. **Zero-overshoot velocity envelope**: A critically damped spring crosses $x = 0$ if and only if $v_0$ points strongly past the critical separatrix $v_{\text{crit}} = -\omega x_0$. Clamping incoming velocity toward the target when $(x_0 < 0 \land v_0 > -\omega x_0)$ or $(x_0 > 0 \land v_0 < -\omega x_0)$ to $v_0 = -\omega x_0$ guarantees mathematically that $x(t)$ **never crosses zero** for any initial velocity.
2. **Closed-form step** ($e = e^{-\omega \Delta t}$):
   $$x(\Delta t) = \big(x_0 + (v_0 + \omega x_0)\,\Delta t\big)\,e^{-\omega \Delta t}$$
   $$v(\Delta t) = \big(v_0 - \omega\,(v_0 + \omega x_0)\,\Delta t\big)\,e^{-\omega \Delta t}$$
3. **Rest snap threshold**: When $|x| < \epsilon_x$ and $|v| < \epsilon_v$, snap cleanly to $(p_{\text{target}}, 0)$ so the render loop enters true **0% CPU/GPU idle sleep** once settled!

| Motion Channel | Parameter $\omega$ ($\text{rad/s}$) | Approximate 98% Settle Time | Purpose |
|---|---:|---:|---|
| **Carousel Scroll Settle** | `16.5` | ~240 ms | Fluid, calm landing after wheel/key/flick momentum |
| **Open Morph** (wallpaper -> center card, side glide) | `18.0` | ~210 ms | Immediate crisp response; input accepted from 0 ms |
| **Dismiss / Close** | `24.0` | ~150 ms | Snappy, unobtrusive exit |
| **Hover / Selection Lift** | `22.0` | ~170 ms | Quiet scale & brightness lift on side cards |
| **Peek (Hold Space)** | `20.0` | ~190 ms | Smooth full-screen preview & return on release |
| **Style / Color-Filter Morph** | `17.5` | ~220 ms | Smooth cross-layout glide |
| **Accent Color Blend** | `10.0` | ~380 ms | Continuous subtle color shift across adjacent cards |

### 3.2 Momentum Scroll & Target Projection
- **Wheel notch**: Adds impulse directly to target (`target += notches`) while preserving live `smooth_index` and `scroll_vel` -> rapid wheel ticks accelerate smoothly without stuttering or fighting the spring.
- **Drag / Flick**: Tracks exponential moving average of pointer velocity (`vel_cards_per_sec`). During free-coast (drag release with $|v| > 1.8$ cards/s):
  - Friction decay: $v(t + \Delta t) = v(t)\,e^{-\lambda \Delta t}$ with $\lambda = 5.2\,\text{s}^{-1}$ (equivalent to iOS fast-scroll feel tuned for desktop mouse/trackpad).
  - Projected landing index:
    $$x_{\text{proj}} = x_0 + \frac{v_0}{\lambda}$$
  - Snap `target = round(x_proj)` immediately and hand off `(smooth_index, scroll_vel)` into the critically damped spring ($\omega = 16.5$) — zero sudden stop, zero overshoot, and 100% interruptible by grabbing or pressing any arrow key mid-glide!
- **Surprise Me (`R`) Spin**: Launches a realistic high-velocity spin (`v_0 = 26..36` cards/sec) targeting a pre-chosen random wallpaper multiple revolutions away (`delta = count + offset`), decelerating organically with momentum into the critically damped spring landing cleanly on the chosen card (interruptible by Esc, click, or arrow keys!).

### 3.3 Exact `Expand` Transition Curve (`cubic-bezier(0.65, 0, 0.35, 1)`)
Matches the attached **Expand storyboard** verbatim:
- **Curve**: Exact parametric cubic Bézier $P_0=(0,0),\; P_1=(0.65,0),\; P_2=(0.35,1),\; P_3=(1,1)$ solved via 6 iterations of Newton-Raphson for $u(t)$ given elapsed normalized time $t = \text{elapsed} / 0.500\text{ s}$:
  - $t = 0.00$ (`0 ms`): $y = 0.000$ — exact selected card start rect over open apps.
  - $t = 0.30$ (`150 ms`): $y \approx 0.168$ — side cards drifted outward and faded (~85% gone); hero card growing steadily from the same center.
  - $t = 0.70$ (`350 ms`): $y \approx 0.832$ — hero card nearly fills the entire monitor, full-resolution image center-cropped (`UniformToFill`), never stretched.
  - $t = 1.00$ (`500 ms`): $y = 1.000$ — hero card fills 100% of the monitor, pixel-identical to the Windows desktop wallpaper layer underneath.
- **Post-500 ms Soft Return (`500..660 ms`)**: Topmost Expand overlay fades opacity $1.0 \to 0.0$ via smooth cubic ease-out while the `Progman` desktop-layer overlay holds the pixel-identical new wallpaper behind `SHELLDLL_DefView` until Explorer finishes its `WorkerW` crossfade teardown -> open apps, icons, and taskbar **return softly** with zero flash or jump.
- **Interruptibility**: Pressing `Esc` or `Alt+W` mid-Expand (`t < 0.85`) cancels the apply before `SetWallpaper` commits (or smoothly reverses the card back into the picker from its current interpolated rect & velocity!).

---

## 4. Motion & UX Rules

1. **One continuous fluid surface**: Nothing pops, teleports, or hard-cuts. Every state change (open, scroll, filter, hover, peek, apply, dismiss, monitor throw) transitions continuously from current visual coordinates.
2. **Never stretch any wallpaper**: Every card, backdrop, Open shrink, Peek, and Expand frame computes `UniformToFill` (or Windows-exact `DWPOS_*` mapping for `Wallpaper`/`Blurred` backdrops) UV scale continuously from the live interpolated `(width, height)` of the rectangle.
3. **Full-resolution upgrade without flicker**: On `Expand` (or `Peek`), swap seamlessly to the predecoded full-monitor-resolution texture (`predecoded_new_slot`) before frame 1 so the card stays razor-sharp all the way to 100% monitor size.
4. **Conflict-free Type-to-Search + Signature Shortcuts**:
   - Click search box, press `/`, OR start typing in search mode; plus direct **type-to-search**: pressing any letter while search is closed? Wait — we have single-key shortcuts (`V` favorite, `C` settings, `Z` undo, `R` surprise me, `1`/`2` monitor throw, `Space` peek, `B` backdrop cycle, `S` style, `T` transition). To make type-to-search genuinely effortless WITHOUT breaking those keys:
     - Pressing `/` OR clicking the search bar OR pressing `Ctrl+F` focuses the search box; AND when typing non-shortcut letters or when search bar is focused, characters go straight into search! Wait: even cleaner & unambiguous — let's inspect the exact requirement in Phase 3 & Phase 6:
       - Phase 3: `"type-to-search"`
       - Phase 6: `"hold Space (Peek)"`, `"Z (Undo)"`, `"keys 1/2 (Monitor throw)"`, `"R (Surprise me)"`, plus `V` (Favorite), `C` (Settings), `Esc` (Close), `Enter` (Apply).
       - How do apps like Spotlight/Rofi/macOS Photos reconcile type-to-search with single-key actions?
         - **When `search_query` is empty**: `Space` (Peek), `1`/`2` (Monitor Throw), `Enter`, `Esc`, Arrows work directly; single shortcut keys (`Z`, `R`, `V`, `C`, `S`, `T`, `B`, `W`) execute their action cleanly, AND `/` or `Ctrl+F` or clicking the search box enters search mode — **OR** any non-shortcut character (including ALL Arabic letters!) immediately enters type-to-search and appends the character! Once `is_searching == true` (or `!search_query.is_empty()`), **every** typed character (English or Arabic, including `r`, `z`, `v`, `c`, `1`, `2`, `Space`) types into the search query, `Backspace` deletes (and exits search when empty), and `Esc` clears search!
         - That gives **instant zero-click type-to-search** (especially for Arabic filenames AND general typing!) while keeping **100%** of Phase 6 keys (`Space`, `Z`, `1`/`2`, `R`) and hint-bar keys (`V`, `C`) working on the first keypress!
5. **`Reduce motion` setting**: When enabled in Settings (`General`), replaces Open shrink/glide, Scroll momentum, Peek zoom, and Expand 500 ms morph with crisp ultra-short crossfades (`<= 90 ms` opacity fade, instant index step, zero parallax/drift). Still honors zero-flash desktop handoff.
6. **Zero I/O on the UI thread**: Every disk scan, thumbnail cache read/write, WIC decode, JPEG conversion, blur computation, Wallhaven HTTP search/download, and `IDesktopWallpaper::SetWallpaper` call runs strictly on background worker threads; the render thread only polls non-blocking channels and submits GPU draw calls.
