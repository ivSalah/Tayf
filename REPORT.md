# Tayf Overnight Engineering Report (`overnight` branch)

## Environment & Test Hardware
- **OS**: Windows 11 Pro (26H2, Build 26300) x86_64
- **CPU**: AMD Ryzen 5 5600X (12 threads @ 4.65 GHz)
- **GPU**: NVIDIA GeForce RTX 4060 (8 GB)
- **Display**: 2560 × 1440 @ 180 Hz (5.56 ms frame budget) + secondary 1680 × 1050
- **Baseline commit**: `9ec9448` (`v0.7.1`)

---

## Baseline Measurements (Before Phase 1)

Measured via `tayf.exe --measure-picker` (non-destructive 2-pass benchmark: Cold D3D11 start + Warm parked D3D11 start, 12 synthetic scroll ticks at 180 Hz, followed by ~950 ms settled open-idle window) and 5-second live process telemetry:

| Metric | Baseline (v0.7.1) | Notes |
| --- | --- | --- |
| Cold open-to-first-frame | **201.32 ms** | Fresh process D3D11/DComp/D2D init |
| Warm open-to-first-frame | **12.37 ms** | Parked warm D3D11 device + D2D/DWrite factories |
| Frame time — Cold (avg / p95 / p99 / worst) | **5.63 / 6.28 / 6.96 / 32.92 ms** | 180 Hz target = 5.56 ms |
| Frame time — Warm (avg / p95 / p99 / worst) | **5.56 / 6.33 / 6.89 / 9.58 ms** | 468 active frames |
| CPU render work — Warm (avg / p99) | **0.98 / 2.03 ms** | Per active frame |
| Picker open-idle wakeups (~950 ms window) | **15 wakeups (~15.8 / sec)** | Caused by `MsgWaitForMultipleObjects(..., 35, QS_ALLINPUT)` |
| Idle Tray Daemon RAM (Private Commit / WS) | **3.08 MB / 17.16 MB** | Pure Win32 host |
| Idle Tray Daemon CPU / GPU (5 s sample) | **0.000% / 0.000%** | Event-driven Win32 message loop |
| Active Picker RAM — Warm (Private Commit / WS) | **117.89 MB / 97.02 MB** | 2560×1440 swapchain + thumbnails |
| Optional Desktop Clock (`--clock`) idle RAM / CPU / GPU | **58.68 MB / 19.58 MB · 0.000% / 0.000%** | Isolated Direct2D process when enabled |
| `ThumbCache` disk size (`%LOCALAPPDATA%\Tayf\ThumbCache`) | **123.93 MB (175 files, ~725 KB/file)** | Uncompressed raw RGBA (`WFT2`), unbounded |
| `WallpaperCache` disk size | **34.18 MB (12 files)** | Transcoded JPEGs |

### Root Causes Identified in Audit
1. **35 ms polling wakeup in Picker idle loop** (`src/picker.rs`): `MsgWaitForMultipleObjects(None, false, 35, QS_ALLINPUT)` wakes the Picker ~16–29×/sec even when completely settled, instead of waiting on a Win32 auto-reset event signaled by background workers + exact clock-minute deadline.
2. **Uncompressed, unbounded `ThumbCache`** (`src/win_util.rs`): Stores raw RGBA8 (`WFT2`, ~725 KB–1.1 MB per image) with zero disk-size eviction cap, bloating `%LOCALAPPDATA%\Tayf\ThumbCache` to 124+ MB (and legacy `WallFlow\ThumbCache` to 488+ MB).
3. **Unbounded-by-bytes `ThumbMemCache` & uncached Wallhaven thumbs** (`src/picker.rs`): In-memory LRU only caps entry count (`96` entries), allowing 1280 px HD previews (~3.7 MB each) to exceed 300+ MB; Wallhaven thumbnails re-download every session and instantiate a fresh `IWICImagingFactory` (`CoCreateInstance`) per thumbnail instead of reusing `WicDecoderSession`.
4. **Synchronous UI-thread COM/disk calls on Picker open** (`src/picker.rs`): `get_wallpaper_for_monitor`, `is_wallpaper_engine_running`, `detect_active_we_wallpaper_id`, and `expected_prepared_wallpaper_path` (`fs::metadata` loop up to 600 items) execute directly on the Picker UI thread instead of on a background worker.
5. **Double frame wait in active render loop** (`src/picker.rs`): Calling `DwmFlush()` followed by `WaitForSingleObject(frame_waitable, 20)` with `Present(0, 0)` can add unnecessary pacing jitter vs pure waitable-swapchain synchronization (`WaitForSingleObject(frame_waitable)` + `Present(1, 0)`).

---

## Optimization & Feature Log
*(Updated progressively as each phase completes.)*
