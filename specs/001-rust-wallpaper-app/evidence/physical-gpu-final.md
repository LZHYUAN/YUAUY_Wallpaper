# T080 · Physical GPU and dual-monitor acceptance · 2026-11-29

**BLOCKED / NOT TESTED.** No physical Windows 11 GPU or two real displays were available for this audit. The WindowsEnv 64 Hz virtual output and hosted hidden WARP results are separate diagnostics.

| Check | Status | Required evidence |
| --- | --- | --- |
| Hardware D3D11 and total-system GPU metric | NOT TESTED | Identify hardware driver/adapter, validate one due-time reading against an independent system-wide reference during external workload, test threshold and unknown cases, and account for multiple adapters where available. Hosted PDH did not return a GPU sample. [Test summary](test-summary.md) · [Load probe](load-probe.md) |
| Two physical monitors, unequal area, mixed DPI and refresh | NOT TESTED | Record physical pixel bounds, DPI, refresh and adapter mapping. Verify source placement, per-monitor opening, weighted normal selection, last-scene preservation, display changes and C# comparison. |
| Visible VSync and animation FPS ceiling | NOT TESTED | Measure the available 60/120/144/240 Hz modes at caps 60/120/240, including 120 on 144/240 Hz and one mixed-Hz pair. Capture per-output submission and visible cadence, reload effect and elapsed animation duration. Record unsupported cases. [Pacing](vsync-probe.md) |
| Native memory, render overhead and idle | NOT TESTED | Record hardware and WARP memory and render cost with the same synthetic workload, plus static idle CPU and power. [Performance](performance.md) |

This gate blocks release readiness. [Release decision](release-gate.md).
