# Local DirectComposition ROI evidence

Use this diagnostic in Windows PowerShell 5.1 on the unlocked Windows console desktop, including a VM console, with an already-built, trusted `probe_desktop_dcomp.exe` from revision `ed57b4e` or a build that preserves its diagnostic contract. From `rust/`:

```powershell
powershell.exe -NoProfile -File .\scripts\desktop-dcomp-evidence.ps1 -RunLocal `
    -ProbePath .\target\x86_64-pc-windows-msvc\release\probe_desktop_dcomp.exe
```

Keep the upper-left area of the Progman client clear of application windows and overlays, and leave the desktop idle during the run. The controller checks a 220 × 190 physical-pixel region at the probe's client offset of (12, 12), contained in one monitor and in the WorkerW bounds. At scaled DPI the probe bounds may differ and the run will block. A missing or ambiguous WorkerW stops the script before it launches the attachment. The attachment uses only `--attach-modern --duration-ms 3000 --require-existing-workerw` and places the probe-owned child below DefView and above WorkerW. The controller uses documented Win32 queries and `BitBlt` with `SRCCOPY | CAPTUREBLT` for the ROI. It checks the active desktop, window identities, Z-order and intersecting visible windows around each copy. These checks sample a changing desktop and can conservatively reject transparent or transient overlays.

Each invocation writes a separate run directory under `rust/target/private-evidence` by default. Use `-EvidenceRoot` to set a different local fixed-drive destination. The directory contains the probe's text logs and, as available, two before PNGs, two live PNGs, one after PNG, and `evidence.json`. The JSON records the Windows build, Explorer topology, process and exit checks, capture UTC times and elapsed times, ROI, exact pixel counts, and PNG hashes. The images may contain personal desktop content inside the ROI. Keep them local.

`ROI_MARKER_OBSERVED` (exit 0) requires matching baselines, two captures at least 200 ms apart with the same probe PID and owned HWND verified around each, and at least 10% of all ROI pixels newly changing to exact RGB (242, 8, 191) in each capture. A pixel already matching the marker at that position in the baseline contributes zero. Other changed colors make the live attribution ambiguous. Two independent live captures of the solid marker can have identical pixels. Each live image must independently differ from the baseline by the required coverage. Post-exit evidence requires a normal zero exit with positive Present count and explicit child-destruction readback, observed absence of the probe child, and a pixel-for-pixel return to the baseline.

`BLOCKED` (exit 2) records missing or ambiguous observations from an initialized run. Color conversion, an unstable desktop, display capture limitations, or detected occlusion can prevent a valid sample. Inspection has a 5-second process deadline and attachment has an 8-second process deadline. On timeout the controller attempts to stop only the process it launched, and timeout blocks the result. The full host acceptance and T037 remain blocked with `icons=UNVERIFIED`. Icon visibility and actual click-through require independent observations.

## Fixture-only Windows test

From `rust/`, this command compiles the helper locally and runs in-memory bitmap and output fixtures plus two short-lived `where.exe` processes. It can run on Windows CI without starting a probe, capturing a desktop, or calling any Win32 desktop API.

```powershell
powershell.exe -NoProfile -NonInteractive -File .\scripts\desktop-dcomp-evidence.ps1 -SelfTest
if ($LASTEXITCODE -ne 0) { throw 'DirectComposition evidence fixtures failed.' }
```

The fixtures cover missing host evidence, baseline colors, identical baseline/live pixels, coverage below threshold, insufficient or duplicate samples, process liveness, cleanup and post-exit failures, and ambiguous color changes. The process fixtures verify redirected output and exit codes 0 and 1 after the child has exited. The evidence assertions also reject null exit codes.
