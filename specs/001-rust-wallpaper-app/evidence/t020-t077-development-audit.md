# T020–T077 development audit — 2026-11-29

This audit applies the owner-approved split development/release gate at `b5fa37e`. A development checkmark records implemented and verified behavior within its measured scope; it never certifies independent Explorer hosting or hardware acceptance. The original C# source, specification and acceptance thresholds remain unchanged.

| Development task IDs | Evidence | Scope |
| --- | --- | --- |
| T020–T030 | [US5](us5-images.md), [runtime](us-runtime.md) | Shared queue, bounded skip, empty recovery, native WIC fixture results. |
| T031–T032, T034–T036 | [US1 core](us1-render-core.md) | Frozen binary32 golden vectors, physical-coordinate weighting, deterministic FPS and elapsed time. Direct .NET MathF.Cosh and live GDI+ pixel comparisons remain open. |
| T038–T041, T043 | [owned renderer](us1-render-owned.md), [native runtime](us-runtime-native.md) | Hardware/WARP implementation, native WARP pixel readback, injected device-loss recovery, paced native owned slideshow. Real hardware, visible VSync and driver-triggered loss remain unverified. |
| T045–T051 | [startup core](us2-startup-core.md), [runtime](us-runtime.md), [native runtime](us-runtime-native.md) | Seeded main-first startup, shared 11/22 claims, actual owned WARP and no startup load reads. T046 coverage lives in app_orchestration.rs. |
| T055–T062 | [US3 tray](us3-tray.md), [autostart](us3-autostart.md), [developer tray runtime](us3-runtime.md) | Typed YAML, reload, mock registry, explicit native developer tray and menu implementation. Live integrated Windows tray acceptance remains open. |
| T067–T076 | [US4](us4-load.md), [runtime](us-runtime.md), [native runtime](us-runtime-native.md) | Single due-time scheduler, native CPU sample, best-effort GPU adapter, mock threshold/empty/pause and actual owned WARP integration. No physical GPU certification. |

## Unchecked tasks (12)

| IDs | Remaining requirement |
| --- | --- |
| T033, T037, T042, T044 | Windows desktop-layer integration tests, independent WorkerW initialization, real shell and display recovery, visible VSync and GDI+/D3D11 parity. |
| T052–T054 | Actual shell reinitialization with startup retention, WindowsEnv single/multi-output screenshots, complete opening-scene acceptance. |
| T063–T066 | Live autostart menu wiring and sign-in launch (gated), WindowsEnv interactive tray acceptance, authorized disposable-user registry write/delete/readback. |
| T077 | WindowsEnv CPU-mode integrated scheduling acceptance; hosted Windows and virtual-clock results are not final desktop acceptance. |

T006 and T010 remain open. The 0x052C initializer remains a candidate subject to the previously recorded execution limitation; no new private shell operation was attempted. Formal desktop startup remains disabled. The current native developer executable renders only on owned hidden surfaces. Long-running CPU scene and GPU texture aggregate memory remain unbounded and must be addressed before release (T081). T078–T087 remain open.

## Final hosted native verification and WindowsEnv blocker

[Windows CI 46226630306](https://github.com/LZHYUAN/YUAUY_Wallpaper/actions/runs/46226630306), `270c2e1`: successful all-features lint/build, 184 deterministic/native fixture tests passed (5 ignored), and all three explicitly selected native WARP tests passed. The native named-mutex duplicate acquisition/release test passed. The owned smoke reported 11 opening claims, 0 startup CPU calls, 26 opening presents, a real CPU sample of 0.0% in 200 ms, then 1 normal claim and 67 total presents. Latest Linux suite: 178 passed. These suites overlap and counts are not additive.

Artifact 15296441269, ZIP SHA-256 `48bcad4361768c42fdb2866d11e29a6d5012561a125196395e7a2dcfaf5913ad`; executable SHA-256 `043595837cfc1a9d959f454991ef5011991a788fb68a9762c0b05f8b0c91615b`, verified on the development host. WindowsEnv CUA health reported build 26200.9974. Both background PowerShell attempts (04:54:15Z and 04:55:45Z) failed before `HASHES_OK` with Win32 console output-buffer access denied (0x5), even with progress output suppressed on the second attempt. Reports: `C:\Users\Public\Documents\YUAUY-owned-270c2e1.txt` and `C:\Users\Public\Documents\YUAUY-owned-270c2e1-retry.txt`. No verified WindowsEnv executable invocation occurred. No further retries, policy changes or security bypass were attempted. T065/T066/T077 remain open. The latest developer-only code and CI evidence are not a production desktop release.
