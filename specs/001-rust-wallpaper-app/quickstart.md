# Windows 11 developer quickstart and acceptance

The x64 MSVC developer build has explicit bounded diagnostics. Production desktop launch and sign-in are gated on Windows 11 24H2 and later. [Test summary](evidence/test-summary.md) · [WindowsEnv result](evidence/windowsenv-final.md) · [Release gate](evidence/release-gate.md).

## Build on an authorized Windows builder

Use Developer PowerShell with the MSVC x64 toolchain, Windows SDK and Rustup. From `rust/` run the pinned Rust 1.99.1 tooling.

```powershell
rustup show active-toolchain
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings
cargo build --locked --release --all-features --target x86_64-pc-windows-msvc
cargo test --locked --all-features --target x86_64-pc-windows-msvc
```

An authorized Windows builder can supply the developer executable when the target has no verified build toolchain. Check the executable hash on the target before launch. For the local ZIP recipe and its recorded provenance, see [developer packaging](../../rust/package/README.md).

## Run native diagnostics

Use a dedicated authorized Windows 11 test desktop with Explorer and WARP. From a source build in `rust/`, invoke each smoke separately.

```powershell
.\target\x86_64-pc-windows-msvc\release\yuauy-wallpaper.exe --owned-smoke
.\target\x86_64-pc-windows-msvc\release\yuauy-wallpaper.exe --owned-tray-smoke
.\target\x86_64-pc-windows-msvc\release\yuauy-wallpaper.exe --shell-smoke
```

From an extracted developer ZIP, use `.\yuauy-wallpaper.exe` with the corresponding argument. `--owned-smoke` creates scratch settings and synthetic encoded test images, decodes with WIC and logs the hidden WARP opening and a due-time system CPU sample. `--owned-tray-smoke` runs for up to 45 seconds on a private hidden WARP surface. It uses an in-memory synthetic photo and an unknown-load stub. **開啟設定檔** opens its temporary `settings.yaml`. Save `image_folders: []` and choose **重新載入設定**. Check the **沒有圖片** tooltip and that reload, pause/resume and Quit remain operable. The sign-in item is disabled in the smoke. Exercise invalid YAML and confirm the last settings remain active. `--shell-smoke` verifies a bounded hidden message loop. The bare executable exits at the desktop gate.

The explicit owned native test commands run from `rust/`.

```powershell
cargo test --locked --all-features --target x86_64-pc-windows-msvc --lib owned_renderer_warp -- --ignored --nocapture
cargo test --locked --all-features --target x86_64-pc-windows-msvc --lib cache_is_per_output_and_recovers_after_injected_loss_report -- --ignored --nocapture
cargo test --locked --all-features --target x86_64-pc-windows-msvc --test owned_runtime_windows -- --ignored --nocapture
cargo test --locked --all-features --target x86_64-pc-windows-msvc --test owned_tray_windows owned_tray_smoke_cli -- --ignored --nocapture
```

## Configuration and test inputs

The [YAML example](contracts/config.example.yaml) describes the schema. Set `image_folders` to dedicated local directories containing only synthetic or approved sample photos. The application accepts JPG, JPEG, JFIF and PNG. `slideshow_interval_seconds` defaults to 30, `load_guard.threshold_percent` to 60 and `max_fps` to 120. Set `load_guard.metric: cpu_total` for GPU-less WindowsEnv acceptance. The documented defaults are separate from the shorter cadence and 30 FPS cap in the smokes. The developer executable uses scratch configuration and defines no persistent production YAML location. Keep private photos, paths, YAML, logs and screenshots out of Git.

## Integrated acceptance after desktop startup is available

Record each check in the appropriate final evidence report. The steps involving the real desktop, Explorer and the registry require their own authorized test session. The developer smoke commands above exercise owned windows only.

1. **Legacy parity.** Run the frozen fixture generator and golden/monitor tests. Check the original `cosh` curves, phase boundaries at 0.25/0.50/0.75, translation, angle, scale, coverage, placement, weighted selection and retained state. Compare with actual .NET calculations and the visible GDI+ baseline in the separately authorized parity run.
2. **Shared image queue.** Start with three photos and confirm each path appears once in the first round. Add a fourth during the round and confirm it is eligible after rollover. With one valid photo, confirm the opening fills 11 positions across successive rounds with bounded work.
3. **Empty startup and recovery.** Start with an empty directory and confirm the tray shows **沒有圖片** with zero photo decode, draw and sample calls. Count one scan at each of three full deadlines and zero scans between them. Add a file before a later deadline and check automatic recovery at that deadline. Verify one immediate scan on manual reload. After deleting the available photos during playback, check that the last successful image remains.
4. **Single and dual-monitor opening.** Capture the main photo first and ten staggered, overlapping slides behind it on each output. Check 11 or 22 claims from the shared queue, per-output placement, negative coordinates and DPI. For short queues exercise one photo on one output and three photos on two outputs. Confirm that the opening finishes in static idle with zero new draws.
5. **Scheduler and idle.** With a virtual clock, check zero reads before each deadline and through the opening even at injected 100% load. Log the single due-time operation, with 59.9% allowing a transition and 60% or 60.1% skipping it. After a skip, verify zero new claims/draws and the next full configured interval from the decision. Test failure and recovery below 60%, plus alternate interval/threshold settings. On WindowsEnv use total CPU. Record native idle counters, CPU and power separately.
6. **Windows render and timing.** Record the D3D11 hardware or explicit WARP driver type. Measure opening and normal animation at visible 60/120/144/240 Hz where available and at caps 60/120/240, including a mixed-refresh pair. Verify DXGI VSync, e.g. `Present(1, 0)`, and a submission rate at or below `min(refresh_hz, max_fps)`. The default 120 cap applies on 144 Hz and 240 Hz outputs. Record actual cadence and driver/DWM limits. Confirm consistent elapsed animation duration and zero idle draws. Mark unavailable modes SKIPPED and keep the corresponding gate open.
7. **Desktop host and recovery.** Verify independent hosting without another wallpaper app, strict behind-icon appearance, left-click selection, right-click and field-of-view/ROI preflight. In the supervised native run, verify Explorer loss and reattachment, monitor hot-plug, retained output scenes and owned-resource cleanup on Quit. [Desktop evidence procedure](../../rust/scripts/desktop-dcomp-evidence.md).
8. **YAML and tray.** Confirm the 30 s, 60% and 120 FPS defaults. Edit and reload each value and verify effective schedule and frame rates. Omitted `max_fps` restores 120. Zero or non-integer caps and old `pause_at_percent`/`resume_at_percent` keys must be rejected. Invalid YAML keeps the active settings and scene. Verify pause, resume, Quit and the lack of repetitive warning balloons.
9. **Sign-in.** In an authorized disposable WindowsEnv user, verify the app-owned current-user Run value is written and read back on enable and removed and read back on disable. Check access failure, read-back mismatch and the result when the tray menu reopens. Exercise a quoted executable path containing spaces, sign in, verify one instance and test exact-match uninstall cleanup when it is implemented. Preserve other startup entries and leave the user's preference alone on normal Quit. [Cleanup design](../../rust/package/README.md).
10. **Independent physical validation.** Use a Windows 11 machine with a real GPU and two physical monitors. Seek differing areas, DPI and refresh. Verify system-wide GPU load against an independent reference, real rendering and VSync, weighted selection, source placement and preserved state on both outputs. Record adapter/engine coverage and stability around foreground applications. [Physical gate](evidence/physical-gpu-final.md).

## Evidence and release criteria

Record Windows build, CPU/GPU model without serial numbers, driver type, physical or virtual monitor topology and rates, fixture counts, Rust/toolchain revision, commands and results. Use PASS, FAIL, SKIPPED or BLOCKED and include redacted telemetry or screen evidence where required. Record hosted Windows, WindowsEnv and physical measurements with their separate provenance.

Release requires passing deterministic checks and the integrated native gates, including desktop hosting, Explorer recovery, WindowsEnv WARP/CPU-mode and live tray, physical GPU and multi-monitor timing, resource bounds, and sign-in and production packaging/cleanup. Use the release decision to review outstanding work before treating any build as production-ready. [Release gate](evidence/release-gate.md).
