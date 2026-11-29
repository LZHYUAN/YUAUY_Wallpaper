# T010 — VSync and max_fps probe

**Current status (2026-11-29).** WindowsEnv ran hidden WARP `Present(1)` at caps 60, 120, and 240. These are diagnostic API timings. Visible VSync remains unverified, all requested physical refresh/cap cases were unavailable, and **T010 stays unchecked**.

## Implemented

- `rust/src/pacing.rs` isolates an opt-in frame submission limiter from the preserved C# normal-animation formulas. Target FPS is `min(display_refresh_hz, max_fps)`. Minimum period is rounded **up** to integer nanoseconds; it never schedules faster than the selected cap. No background drawing loop exists, and missed slots are not queued or rapidly replayed.
- Animation progress is based only on monotonic elapsed time and the chosen playback duration; it never depends on the number of frames, Hz, or display count. The original C# easing is intentionally not reimplemented in this scheduler module.
- `rust/src/bin/probe_pacing.rs` enumerates currently desktop-attached Windows display modes and reports which requested 60/120/144/240 Hz scenarios are **AVAILABLE** or **UNSUPPORTED**. It builds a separate, owned, hidden 64×64 Direct3D11/DXGI swap chain, selects WARP or hardware explicitly, waits on the additional `max_fps` deadline, and issues `Present(syncinterval=1)` at most 120 times, logging each real submission and return timestamp. It does **not** change the active display mode or alter Explorer.
- **Caveat:** A successful `Present(1)` from a **hidden** window does NOT demonstrate actual VSync pacing against a visible physical display. Report such results as diagnostics only. Even if the API returns success with a nonzero refresh rate, on-screen frame presentation remains unverified.

## Deterministic test evidence (2026-11-04)

- TDD RED: `cargo test --locked --test frame_pacing --target x86_64-unknown-linux-gnu` failed with E0432 (module `pacing` missing).
- GREEN: 5/5 tests PASS for cap matrix, 59.94 Hz, bad inputs, no catch-up bursts, elapsed-time independence from frames and zero playback duration.
- `cargo clippy --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings`: PASS.
- Windows GitHub Actions hosted-runner Present(1) diagnostic: **PASS (diagnostic API execution only)** — [workflow 41679449309](https://github.com/LZHYUAN/YUAUY_Wallpaper/actions/runs/41679449309), job 126068877101, commit 47be141.
- WindowsEnv WARP/output refresh timing: **SKIPPED**, no trusted non-disruptive terminal path currently available.
- Hardware 60/120/144/240 Hz and cap 60/120/240 full matrix: **SKIPPED** where no actual display is accessible. Do not invent measurements.

## Required follow-up for T010 acceptance

The native WindowsEnv diagnostic readback is recorded below. Confirm effective VSync using an **actual visible test surface** and measured display mode. Repeat the available refresh/cap combinations on physical 60, 120, 144, 240 Hz displays. Explicitly record unsupported modes. Compare normal-transition playback duration across refresh rates using the fixed C# formula reference.

## Hosted Windows runner measurements (2026-11-04)

GitHub workflow [41679449309](https://github.com/LZHYUAN/YUAUY_Wallpaper/actions/runs/41679449309) completed successfully. The owned hidden 64×64 window requested **WARP, syncinterval=1**, and a software ceiling of **120 FPS**. Host display enumeration returned **display0=64 Hz**, so `min(64,120)=64` was the diagnostic submission target. All 60/120/144/240 Hz × 60/120/240 FPS acceptance combinations were printed **UNSUPPORTED** because those refresh modes were not present.

Exact captured log excerpts:

```text
AVAILABLE output=display0 refresh_hz=64 max_fps=120
BEGIN requested_driver=warp feature_level=0xb000 requested_vsync_interval=1 fps_target=64 window_visible=false
FRAME index=0 submit_ms=0.034 present_return_ms=30.833 hresult=0x00000000 request_syncinterval=1
FRAME index=1 submit_ms=46.847 present_return_ms=78.620 hresult=0x00000000 request_syncinterval=1
FRAME index=11 submit_ms=505.186 present_return_ms=537.049 hresult=0x00000000 request_syncinterval=1
VERDICT diagnostic_only=true true_vsync=UNVERIFIED desktop_surface=UNVERIFIED elapsed_ms=537.080
```

There were **12 real successful Present(1) API submissions**. The return timestamps span ~506 ms across 11 gaps, slower than the nominal 64 FPS software target. These hidden-WARP timings establish API submissions only. WindowsEnv and physical monitor acceptance were **SKIPPED** in this hosted-runner observation.

## WindowsEnv native measurements — 2026-11-29

The native readback on Windows `26200.9974` x64 is retained at `C:\Users\Public\Documents\YUAUY-foundation-native-1129.txt` from hash-verified CI artifact `46157925464` (`0345bc8`). Win32 pacing enumeration reported a `64 Hz` virtual output for all three hidden WARP `Present(1)` runs. [WindowsEnv adapter and refresh readbacks](windowsenv-baseline.md#native-availability-inventory-2026-11-29).

| Cap (FPS) | Target (FPS) | Successful Presents | First `submit_ms` | Last `submit_ms` | Elapsed (ms) |
| --- | --- | --- | --- | --- | --- |
| 60 | 60 | 12/12 | 0.046 | 393.252 | 406.536 |
| 120 | 64 | 12/12 | 0.039 | 358.414 | 373.468 |
| 240 | 64 | 12/12 | 0.043 | 377.861 | 378.665 |

All 12 requested physical combinations (`60/120/144/240 Hz × 60/120/240 FPS`) were **unavailable**. The targets are software settings and the measured times are API submission times. Visible-display VSync remains **UNVERIFIED**.
