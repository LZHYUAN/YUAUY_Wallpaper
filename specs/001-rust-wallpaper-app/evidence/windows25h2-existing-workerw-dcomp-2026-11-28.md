# Windows 11 25H2 existing WorkerW diagnostic

The November 4 WindowsEnv sample on build 26200.9711 found no direct WorkerW child under Progman. The DirectComposition probe also hardcoded `has_workerw_child=false`, so its inspection could not distinguish that sample from a desktop with an existing WorkerW. Offblink/Dyn's November 20 report (build 26300) and FeatherWall's architecture (build 26200) describe a raised desktop with a WorkerW sibling beneath the app-owned DComp window and DefView above both. This suggests a testable hypothesis that the existing WorkerW and the three-window order may affect whether the probe's pixels reach the desktop. [November 4 decision](windows25h2-host-redesign-decision.md), [Offblink/Dyn README](https://github.com/Offblink/Dyn#readme), [FeatherWall architecture](https://github.com/RitvikDayal/featherwall/blob/main/docs/architecture.md).

From `rust/`, the Windows diagnostic opt-in is

```powershell
cargo run --locked --offline --target x86_64-pc-windows-msvc --bin probe_desktop_dcomp -- --attach-modern --duration-ms 3000 --require-existing-workerw
```

The default invocation and `--inspect` report read-only observations. The opt-in requires an explicit duration of 1–10000 ms and one direct Progman WorkerW matching the Explorer PID, visible and below DefView, with a nonempty rectangle that overlaps Progman. Missing, ambiguous or unverified topology prevents attachment. The probe checks its own hidden child's position between DefView and WorkerW before showing it and samples the relevant HWND identities, geometry and order during rendering. The probe positions only its own HWND. Win32 readbacks sample a changing desktop and cannot establish pixel visibility or icon interaction. The result remains `visual_wallpaper=UNVERIFIED`. T037 and the snapshot gate remain blocked. [Snapshot gate decision](windows25h2-052c-snapshot-gate-2026-11-04.md).

## Verification on Linux

Commands ran from `rust/` with `/home/hermes/.cargo/bin` on `PATH`.

- The parser RED command, `cargo test --locked --offline --target x86_64-unknown-linux-gnu --bin probe_desktop_dcomp existing_workerw_requires_explicit_bounded_below_defview_attach`, exited 101 with 0 passed and 1 failed. The old parser rejected the new flag.
- The topology RED command, `cargo test --locked --offline --target x86_64-unknown-linux-gnu --bin probe_desktop_dcomp workerw_must_match_parent_owner_visibility_geometry_and_order`, exited 101 at compilation because the observation type was missing.
- The GREEN command, `cargo test --locked --offline --target x86_64-unknown-linux-gnu --bin probe_desktop_dcomp`, passed all 6 tests.
- `cargo fmt --all` and `cargo fmt --all -- --check` passed.
- `cargo test --locked --offline --target x86_64-unknown-linux-gnu` passed 72 tests with 0 failures and 0 ignored.
- `cargo clippy --locked --offline --all-targets --target x86_64-pc-windows-msvc -- -D warnings` passed on Linux. Native Windows execution and visual verification were pending at this point.

## Live icon selection witness — 2026-11-29

The active WindowsEnv console was on build `26200.9974` with Explorer PID `5764`. The existing blocker inventory with the experimental CUA flag exited `3` with `ROI_FIT` at `(137,0)`, `220×190`, and an empty excluded-CUA list. It reported three blockers above Progman:

| Window | HWND | Bounds | Global alpha |
| --- | --- | --- | --- |
| Explorer `tooltips_class32` | `0x1010A` | `(39,158)–(100,178)` | `255` |
| `SysShadow` | `0x8047C` | `(39,158)–(105,183)` | Unknown |
| Tray | `0x100D4` | `y=720..768` | — |

Ordinary Show Desktop and a single click on blank desktop at `(500,300)` deselected all items and cleared the tooltip. At `2026-11-29T00:58:10Z`, the hash-verified `8ab0e24` controller ran with `-RunLocal -WitnessIconSelection -NominatedClientPosition '32,0' -LaunchDelaySeconds 6 -ExperimentalIgnoreCuaOverlay`. An ordinary CUA desktop single-click at `(39,140)` was followed by independent UIA readback confirming selection.

MSAA sampled list HWND `65800`, child `2`, bounds `(0,103)–(78,188)`, with the same live owned HWND `656508` across both reads. The local stopwatch frequency was `10000000` ticks per second.

| Read | Start and end ticks | UTC readback |
| --- | --- | --- |
| Last unselected | `133581267` / `133585248` | `00:58:24.3364134Z`–`00:58:24.3374139Z` |
| First selected | `134206779` / `134210653` | `00:58:24.3993477Z` |

Probe PID `7116` launched at `00:58:17.1718656Z`. Exit `0` was observed at `00:58:27.2267699Z`, with cleanup confirmed and owned HWND absent. The controller exited `3` with `EXPERIMENTAL_CUA_OVERLAY_UNVERIFIED`, `diagnostic_outcome=CHECKS_PASSED`, `icon_witness=ICON_SELECTION_WITNESSED`, `host_acceptance=BLOCKED`, and `icons=UNVERIFIED`. The run is retained under Windows `%TEMP%\YUAUY-acceptance-8ab0e24\icon-experimental\dcomp-20261129T005810Z-28f34fd7de88403bb92533e091aa5256`.

The samples establish a live selection transition during the guarded attachment. The separate strict retry at `00:59:30Z` omitted the CUA flag and exited `2` because the nominated ROI was blocked before probe launch. Strict acceptance, icon pixel comparison, and right-click acceptance remain open.

## Desktop-host lifecycle acceptance

**Blocked.** An early WindowsEnv sample on build 26200.9974 reported `direct_WorkerW_absent` and `workerw_eligible=false`. Later console samples verified an existing WorkerW and successfully repeated the experimental background render on a replacement Explorer topology. Formal acceptance still requires an unlocked local console, a trusted bounded probe build, and an already-existing, uniquely verified Explorer-owned WorkerW under raised Progman. The WorkerW must be visible below the matching DefView and contain the capture region on one monitor. [Replacement-topology evidence](windows25h2-rdp-roi-guard-2026-11-28.md#experimental-render-on-the-replacement-explorer-topology), [Local ROI evidence procedure](../../../rust/scripts/desktop-dcomp-evidence.md).

1. Record the Explorer PID and shell, Progman, DefView, and WorkerW HWNDs. In a bounded attachment, record the probe PID and owned HWND, verify the DefView / probe / WorkerW order, and verify a successful Present, two valid live marker samples, and normal-exit cleanup. Independently compare icon visibility with the baseline and click an icon within the probe footprint while the marker is live. Confirm that Explorer receives the click and selects the intended icon. Use a separate supervised observation if the selection changes the ROI pixels used by the automated checks.
2. Record the PID and owned HWND of a second bounded attachment. While it is live, only the owner may initiate an Explorer restart. Record the old host becoming unavailable, invalid, or replaced. Check that the old run stops presenting and that the exact old probe-owned HWND is absent, with no surviving probe process. A host-loss abort can be the expected result. Verify absence independently if Explorer has already removed the HWND or the probe cleanup log is inconclusive.
3. After confirming old-window cleanup, obtain a fresh read-only topology observation. Remain blocked if WorkerW is absent or the topology is ambiguous. If eligible, begin a new bounded run and repeat the live marker and icon checks. Verify destruction of the new owned HWND, return to the new pre-run pixel baseline, and a matching topology readback after cleanup. Discard the candidate evidence on any observed loss or identity change, including when the same numeric handles later reappear.

The probe stops on a sampled topology change and exits through owned-window cleanup. The PowerShell/C# controller checks topology around captures and verifies normal-exit ROI cleanup. Its separate opt-in MSAA witness bracketed a live selection transition in the experimental WindowsEnv run above. The Rust recovery policy checks the order and identity of supplied observations and applies the existing compositor gate to the fresh run. WindowsEnv lifecycle and T037 remain open. [Icon selection witness procedure](../../../rust/scripts/desktop-dcomp-evidence.md#opt-in-icon-selection-witness), [FR-012](../spec.md#functional-requirements), [Tasks including T037](../tasks.md).

## Native diagnostic adapter

On the isolated diagnostic branch, `shell::desktop_host::dcomp_diagnostic::native::ExistingWorkerW` implements `DesktopHostAdapter`. The original adapter integration was the explicit timed `--require-existing-workerw` path. It reuses the existing WARP D3D11 and DirectComposition code, creates its own Progman child with DefView above it and WorkerW below it, and checks the observed topology and child on every Present. The surface owns the graphics resources and a thread-local COM apartment reference. An instance marker allows cleanup to recognize a child already destroyed by its parent and leave a recycled HWND alone. The one-shot diagnostic exits and releases its surface on invalidation. The product entry point and hidden shell smoke have no attachment wiring.

The historical hash-verified runs recorded 41,800 of 41,800 exact marker pixels in each live replacement-topology capture, normal cleanup, and a separate live MSAA selection transition at 00:58:24 UTC. The strict retry was blocked before probe launch. The refactored binary still needs a Windows console run. Icon pixel appearance, right-click behavior, and owner-supervised host loss during an active attachment remain unverified. Missing-host creation remains unverified and outside the existing-only path. T037 and the Foundation Gate remain blocked. [Replacement-topology evidence](windows25h2-rdp-roi-guard-2026-11-28.md#experimental-render-on-the-replacement-explorer-topology).

### Native adapter refactor and regression verification (2026-11-29)

The first native adapter revision `c91a763` failed the hosted read-only launch step in [CI 46210150354](https://github.com/LZHYUAN/YUAUY_Wallpaper/actions/runs/46210150354), before emitting any probe output. The suspected Common Controls import dependency was not conclusively established because the original exit code was unavailable. Revision `8b11db1` replaced the subclass helpers with a per-instance GWLP_USERDATA cookie on the probe-owned HWND, added explicit exit-code diagnostics and CLI tests, and removed the unused Common Controls API feature. Linux 89 tests, formatting, Windows cross-Clippy, and [native CI 46210607290](https://github.com/LZHYUAN/YUAUY_Wallpaper/actions/runs/46210607290) passed; the three native ownership tests and all 120 evidence fixtures passed. The product entry point remains unwired.

The CI artifact 15289248511 (zip SHA-256 `c368f6a44c4bdca4beec59d07b7ccf534424f9eb7ec3fdeeb33e80b382929152`) and refactored probe SHA-256 `896a2b4ce35776f242c63e870607ca759fa387b32037c3ccbde17ae45caf5239` were verified both before deployment and on WindowsEnv. Read-only inspection exited 0 and independently verified Explorer PID 5764, Progman 0x10102, WorkerW 0x20314. On the active console the `8ab0e24` controller ran the guarded `8b11db1` binary at (128,64), 220x190, starting 2026-11-29T01:22:26Z. The local evidence directory is `YUAUY-acceptance-8b11db1/console-experimental/dcomp-20261129T012226Z-8ac5ad55ee1c4f9a90b401cb98f69034` under the Windows temporary directory. Probe PID 176 exited normally with 182 S_OK Presents, zero busy, verified sibling order, and owned HWND 66778 destroyed and independently absent. Both live samples had 41,800 of 41,800 newly exact markers and zero other changes; their SHA-256 `34CEA5E697ACED0B7DE2B9BD4BA208C9FE5A86E1BBD47F8E27578C47EB90B92C` and identical before/after SHA-256 `B03834EBD516F3F2E963735149DADB7C40A8DAB0A1D3C6C069C9DFB1D49F3528` match the earlier binary's results. The controller returned exit 3, `EXPERIMENTAL_CUA_OVERLAY_UNVERIFIED`, `diagnostic_outcome=CHECKS_PASSED`, `host_acceptance=BLOCKED`, `icons=UNVERIFIED`. This is a successful live regression of the native diagnostic adapter, not full product acceptance or live loss recovery. The adapter supports existing WorkerW only; the actual product event-loop integration, strict visual/icon appearance/right-click verification, missing-host initialization, and owner-supervised active host loss remain open. No Explorer restart or private message was issued.

### Same-process DesktopHost diagnostic

On an unlocked Windows console, establish an eligible existing WorkerW using `probe_desktop_dcomp --inspect` and confirm that the chosen 220 × 190 region is suitable for observing the marker. From the `rust` directory, run the following with coordinates for that region.

```powershell
cargo run --locked --offline --target x86_64-pc-windows-msvc --bin probe_desktop_dcomp -- --host-lifecycle --duration-ms 10000 --simulate-event display --client-position 128 64
```

`--host-lifecycle` requires `--duration-ms 1..10000`. The optional trailing `--client-position X Y` uses nonnegative Progman client coordinates and defaults to `12 12`. The complete region must fit Progman, WorkerW, and one monitor. Run again with `--simulate-event shell` to exercise the shell command, or omit `--simulate-event` to process Windows notifications alone. Each simulation sends one command to DesktopHost after the midpoint and after an initial successful Present. Its log says `source=simulated_event`. It exercises reattachment on the same shell if the topology stays unchanged. Actual Windows `WM_DISPLAYCHANGE` and `TaskbarCreated` notifications use `source=windows_notification`. A notification by itself is insufficient evidence of Explorer loss.

1. Record the probe PID from `HOST_LIFECYCLE_START`. Check for `Start`, `HOST_DISCOVERY` with an eligible topology, `HOST_ATTACHED generation=1`, and `HOST_PRESENT generation=1` with a successful HRESULT. During the attachment, independently check the owned HWND's PID, Progman parent, DefView / probe / WorkerW order and marker pixels.
2. Check for the chosen event, then `CLEANUP ... child_destroyed=true` before the next `HOST_DISCOVERY`. Confirm that generation 2 attaches and presents within the same PID. Independently check the second owned instance and marker pixels. Compare Explorer PID and shell HWNDs across both generations to establish whether the simulation ran against an unchanged shell. If Windows reuses an HWND, use the ordered cleanup and attachment records to distinguish the instances.
3. Check that `Quit` triggers final surface cleanup and `HOST_QUIT cleanup_verified=true listener_destroyed=true`. Independently verify both probe-owned instances are absent, the probe process has exited, and the marker region returns to its baseline. Exit 0 reports `HOST_LIFECYCLE_API_SUBMISSIONS_ONLY` with at least one S_OK per attachment and `visual_wallpaper=UNVERIFIED`. A requested simulation also requires a second attachment and successful Present. The monotonic deadline covers setup, events and frame submissions. Synchronous native calls can finish after the deadline, and cleanup still runs.

If frame verification samples a missing or changed topology or an absent owned instance, DesktopHost releases the surface and stops frame submissions. A subsequent Windows notification within the deadline can attach only after fresh discovery validates a different eligible topology. Capture the old topology becoming unavailable and the old instance disappearing independently before recording actual host loss. A run that ends detached reports a skip. A hard API error or an owned-window release failure causes the diagnostic to fail.

The one-shot `--attach-modern --duration-ms N --require-existing-workerw` command remains the entry point for the existing evidence controller and its gates. The same-process diagnostic requires its own Windows console run. Strict icon appearance and right-click behavior, missing-host initialization, and owner-supervised loss during active attachment remain unverified. T037 and the Foundation Gate remain blocked. [Existing console evidence procedure](../../../rust/scripts/desktop-dcomp-evidence.md).

### Native event-driven lifecycle on WindowsEnv (2026-11-29)

Commit `0466239` integrates the real existing-WorkerW adapter through `DesktopHost` in the separate bounded `--host-lifecycle` mode. Offline Linux Rust tests passed 92/92; formatting, MSVC cross-Clippy, and [Windows CI 46213231918](https://github.com/LZHYUAN/YUAUY_Wallpaper/actions/runs/46213231918) passed, including the native listener test and all 120 evidence fixtures. Artifact 15290308747 zip SHA-256 `f749a731371635f5857d78be6ce2cf0874a7a1fe279e52ebee2e840b177b4e2c` and executable SHA-256 `adb527e39a8e7eb1df370f8b689cc0657ba4f7129e8b75d109ca263d0f1ba267` were verified locally and on WindowsEnv. Inspection exit 0 confirmed eligible topology Explorer PID 5764, Progman 0x10102, DefView 0x10106, WorkerW 0x20314. The native report is `C:\Users\Public\Documents\YUAUY-lifecycle-native-0466239.txt`.

Two runs used `--host-lifecycle --duration-ms 10000 --simulate-event display|shell --client-position 128 64`, independently on the active console. Display command at 2026-11-29T01:56:34.4810991Z, PID 8540: first HWND 0x104f2, 166 successful Presents, cleanup confirmed before rediscovery, second HWND 0x204f2, 164 successful Presents and cleanup on Quit. Shell command at 01:56:44.5269308Z, PID 10524: first HWND 0x304f2, 158 successful Presents, cleanup before rediscovery, second HWND 0x404f2, 160 successful Presents and cleanup on Quit. All four last HRESULTs were S_OK; both runs report two attachments, last presented generation 2, simulated generation 2, `HOST_QUIT cleanup_verified=true listener_destroyed=true`, and exit 0. Final process readback `PROBE_RUNNING=False`. The same eligible Explorer topology remained throughout. Both events were expressly simulated inside the diagnostic, not actual Explorer restart, display change or host loss; no foreign HWND was modified. These are API/lifecycle results, not new visual pixel evidence, and the product entry point is still unwired. Actual missing-host initialization, supervised active host loss/reacquisition, strict icon visual/right-click acceptance, and T037 remain open; Foundation Gate remains blocked.
