# T087 · Release decision · 2026-11-29

**NO-GO for production release.** The audited source is `f695f1e`. Its native entry point exposes developer diagnostics only. WindowsEnv integration, a physical GPU with two real monitors, visible timing, bounded retained resources and the production sign-in lifecycle lack mandatory evidence. [Requirements matrix](requirements-matrix.md).

| Task | Final audit status |
| --- | --- |
| T078 | PASS for current Linux tests, formatting and MSVC cross-Clippy, plus verified prior native Windows build/test at identical Rust source. A fresh hosted run was SKIPPED. [Test summary](test-summary.md) |
| T079 | BLOCKED / NOT TESTED end to end. Prior WindowsEnv transfer failed with Win32 console access denied `0x5` before executable hash verification. [WindowsEnv](windowsenv-final.md) |
| T080 | BLOCKED / NOT TESTED. No physical GPU or two real displays available. [Physical GPU](physical-gpu-final.md) |
| T081 | FAIL for aggregate retention, with native memory/overhead and idle CPU/power validation blocked. [Performance](performance.md) |
| T082 | PASS for frozen source vectors and direct animation/monitor test reruns. .NET runtime and live Windows visual parity remain open. [Legacy parity](legacy-parity-final.md) |
| T083 | PASS for documentation of the actual developer path, YAML defaults, scratch location, native checks, privacy and production gate. [Build guide](../../../rust/README.md) · [Quickstart](../quickstart.md) |
| T084 | BLOCKED for production shipping, sign-in, path migration and safe registry cleanup. Developer ZIP staging, manifest/hash, local extraction and file-scoped cleanup passed. [Packaging](../../../rust/package/README.md) |
| T085 | Static review complete. Advisory matching SKIPPED and production boundary validation BLOCKED. [Security review](security-review.md) |
| T086 | Matrix complete with all 47 rows. Requirements with partial evidence remain open. [Requirements matrix](requirements-matrix.md) |
| T087 | NO-GO. [Required actions](#required-actions) |

## Earlier open gates

These are the 12 unresolved T020–T077 tasks plus T006 and T010. Diagnostic checks retain their original scope. [Development audit](t020-t077-development-audit.md).

| IDs | Required before release |
| --- | --- |
| T006 | Verify usable WindowsEnv Rust/MSVC/SDK and retain actual inventory and adapter evidence. Document the build/deployment route separately. Build 26200.9974, guest virtual display, hidden WARP and the prior CPU probe are known. Toolchain usability remains open. [Baseline](windowsenv-baseline.md) |
| T010 | Measure real visible VSync and actual caps 60/120/240 at available 60/120/144/240 Hz, including mixed refresh. Preserve animation elapsed-time scale; record every unavailable mode. [Pacing](vsync-probe.md) |
| T033 | Obtain native desktop-layer and render integration coverage on the target. |
| T037 | Prove independent supported initialization without another wallpaper app, strict behind-icon pixels, left-select/right-click, real Explorer loss, reattachment and owned cleanup. Existing-host experimental evidence and a reported restart remain diagnostic. [Foundation](foundation-gate.md) · [ROI guard](windows25h2-rdp-roi-guard-2026-11-28.md) |
| T042 | Verify real topology changes and shell recovery through the integrated desktop render lifecycle. |
| T044 | Compare visible D3D11 with the C# legacy output, including placement and clipping on uneven/negative-origin outputs. Resolve native timing evidence and the direct .NET numeric comparison. [Legacy parity](legacy-parity-final.md) |
| T052 | Verify startup composition retention across actual shell reinitialization. |
| T053 | Capture single- and multi-output WindowsEnv opening evidence. |
| T054 | Complete the opening visual, overlap, layer and idle acceptance checks. |
| T063 | Wire the authorized live autostart toggle with truthful immediate read-back. |
| T064 | Verify actual sign-in start and duplicate handling in the supported product path. |
| T065 | Complete interactive WindowsEnv tray, no-photo, YAML/reload, pause/resume and Quit acceptance. |
| T066 | Verify live registry write/delete/read-back and preserve unrelated entries in an authorized disposable user. |
| T077 | Run integrated WindowsEnv CPU-mode scheduling, threshold, unknown/idle and recovery cases. [WindowsEnv](windowsenv-final.md) |

## Required actions

1. Implement and verify independent desktop hosting on supported Windows builds. Use an authorized interactive session with a hash-verified candidate and the existing strict visual/input/cleanup checks. Execute the WindowsEnv quickstart when the integrated path exists and complete T006.
2. Run physical Windows GPU and dual-monitor acceptance. Validate whole-system load, mixed DPI/geometry, visible VSync/caps, device/shell recovery and legacy pixel placement. Record unavailable modes and complete T010 with measured timing.
3. Bound CPU/GPU resident replay without truncating legacy visuals. Complete the matched WARP/hardware performance and idle CPU/power measurements and work through the security findings. Run the locked dependency review against an available dated RustSec snapshot. [Performance](performance.md) · [Security](security-review.md).
4. Verify the real sign-in option and production packaging, relocation and fail-closed exact-match uninstall in an authorized disposable user. Preserve user preferences on normal Quit. Repeat CI against the eventual release candidate and revisit the matrix with the new native evidence.

This audit used the isolated Linux worktree and cached evidence. Task checkboxes and specifications remain for owner review. No historical C# files or branch refs were modified, and no Windows, registry, private shell, release, commit, push or merge operations were performed.

## Task-status review

The supervising review records T078, T082, T083, T085, T086 and T087 as completed audit/documentation tasks, within the scopes stated above. T078 reuses hosted results from identical Rust and CI inputs, not a fresh hosted build; T085 records the static audit, not vulnerability clearance; T087 is a completed No-Go decision, not release approval. T079, T080, T081 and T084 remain unchecked. All 14 earlier unchecked tasks remain open. The overall tracker is 69/87, with 6/10 final-phase tasks completed. No release or merge is authorized by these checkmarks.
