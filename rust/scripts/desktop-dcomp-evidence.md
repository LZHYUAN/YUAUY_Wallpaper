# Local DirectComposition ROI evidence

Use this diagnostic in Windows PowerShell 5.1 on the unlocked Windows console desktop, including a VM console, with a trusted `probe_desktop_dcomp.exe` built from the same checkout as the controller. From `rust/`:

```powershell
powershell.exe -NoProfile -File .\scripts\desktop-dcomp-evidence.ps1 -RunLocal `
    -ProbePath .\target\x86_64-pc-windows-msvc\release\probe_desktop_dcomp.exe
```

Leave the desktop idle during the run. By default, before capture or attachment, the controller searches for a 220 × 190 physical-pixel rectangle inside the Progman client, the WorkerW window and client, and one monitor. It selects the topmost available rectangle, then the leftmost at that height. Visible top-level windows above Progman block the search unless DWM confirms they are cloaked. Other visible Progman children above WorkerW block the search under the existing sibling policy. Each blocker has a 32-physical-pixel guard band on all sides, including when only the guard band reaches the search area. Transparent overlays can still block a rectangle. A missing or ambiguous WorkerW, an exhausted search, or a fully obstructed desktop blocks preflight before any screenshot or attachment. No-fit reports include counts of eligible monitor intersections and blockers.

The controller launches the probe with `--attach-modern --duration-ms 3000 --require-existing-workerw --client-position X Y`, where `X Y` are nonnegative decimal Progman client coordinates. The probe accepts the position only as a trailing option for explicitly timed, guarded below-DefView attachment. A direct invocation without the position still uses (12, 12). The probe checks the mapped bounds and reads back its owned HWND geometry before showing it and during presentation. A DPI or geometry mismatch blocks the run.

The controller pins the physical ROI and client coordinates through cleanup and uses `BitBlt` with `SRCCOPY | CAPTUREBLT` for the ROI. It rechecks the active desktop, window identities, Z-order and occlusion around each copy. A blocker or its guard band overlapping the pinned rectangle blocks the run. An overlay can move between checks, so keep the display and windows stable throughout the run.

Each render invocation writes a separate run directory under `rust/target/private-evidence` by default. Use `-EvidenceRoot` to set a different local fixed-drive destination. The directory contains the probe's text logs and, as available, two before PNGs, two live PNGs, one after PNG, and `evidence.json`. The JSON records the Windows build, Explorer topology, process and exit checks, capture UTC times and elapsed times, ROI, exact pixel counts, and PNG hashes. The images may contain personal desktop content inside the ROI. Keep them local.

`ROI_MARKER_OBSERVED` (exit 0) requires matching baselines, two captures at least 200 ms apart with the same probe PID and owned HWND verified around each, and at least 10% of all ROI pixels newly changing to exact RGB (242, 8, 191) in each capture. A pixel already matching the marker at that position in the baseline contributes zero. Other changed colors make the live attribution ambiguous. Two independent live captures of the solid marker can have identical pixels. Each live image must independently differ from the baseline by the required coverage. Post-exit evidence requires a normal zero exit with positive Present count and explicit child-destruction readback, observed absence of the probe child, and a pixel-for-pixel return to the baseline.

`BLOCKED` (exit 2) records missing or ambiguous observations from an initialized run. Color conversion, an unstable desktop, display capture limitations, or detected occlusion can prevent a valid sample. Inspection has a 5-second process deadline and attachment has an 8-second process deadline. On timeout the controller attempts to stop only the process it launched, and timeout blocks the result. The full host acceptance and T037 remain blocked with `icons=UNVERIFIED`. Icon visibility and actual click-through require independent observations.

## Nominated background ROI

For a console run, add `-NominatedClientPosition 'X,Y'` to use one 220 × 190 rectangle at the given nonnegative Progman client coordinates. Choose it using independently observed desktop icon rectangles in the same session and display layout. Check that the physical rectangle clears every icon, including its label, with at least 32 physical pixels of clearance. Use the nomination only while the observed layout stays stable.

```powershell
powershell.exe -NoProfile -File .\scripts\desktop-dcomp-evidence.ps1 -RunLocal `
    -NominatedClientPosition '128,64' -ProbePath .\target\x86_64-pc-windows-msvc\release\probe_desktop_dcomp.exe
```

The controller records the requested client position and maps it to the physical desktop. The same preflight checks apply, including fit in the Progman client and WorkerW bounds, containment in one monitor, and the existing window occlusion rules. If a check fails, the run blocks at that position. The controller pins the resulting topology and coordinates for the usual checks around every sample. Icon-item geometry is an independent observation, and any icon-induced pixel changes are scored by the usual exact-marker and other-changed-pixel rules. The nomination can also be used with the separately opted-in CUA overlay experiment, with its existing result and exit codes. [Console readback and candidate coordinates](../../specs/001-rust-wallpaper-app/evidence/windows25h2-rdp-roi-guard-2026-11-28.md#console-pixel-and-icon-readback).

## Opt-in icon selection witness

Run locally from `rust/` in the active, unlocked Windows console. Use the trusted release probe. Leave the target at physical screen point (39,140) unselected before starting. Keep the launcher and other windows clear of the ROI and its existing guard band. After `ICON_WITNESS_READY`, have the CUA operator single-click (39,140) once through the ordinary desktop UI. The optional launch delay provides time to coordinate before the probe starts. The render duration is 10000 ms.

```powershell
powershell.exe -NoProfile -NonInteractive -MTA -File .\scripts\desktop-dcomp-evidence.ps1 -RunLocal `
    -WitnessIconSelection -NominatedClientPosition '32,0' -LaunchDelaySeconds 10 `
    -ExperimentalIgnoreCuaOverlay `
    -ProbePath .\target\x86_64-pc-windows-msvc\release\probe_desktop_dcomp.exe
```

The witness starts at the unique visible Explorer-owned `SysListView32` direct child of the verified `SHELLDLL_DefView` in the same active console session. It opens the list client with `AccessibleObjectFromWindow(OBJID_CLIENT)` and requires `WindowFromAccessibleObject` to return the same HWND. MSAA hit testing must identify a single integer list-item child at the physical point. Its `accLocation` rectangle must contain that point, and its state must describe a visible, selectable item. The witness reads `STATE_SYSTEM_SELECTED` from `get_accState` and checks the child ID, item name, list count, and rectangle on both sides of that read and against preflight. The existing topology, owned probe HWND, sibling order, and occlusion checks surround each sample. Missing or unsupported provider data, a changed identity, or a failed desktop guard blocks the witness. The script uses read-only accessibility calls and takes no screenshots. [AccessibleObjectFromWindow](https://learn.microsoft.com/en-us/windows/win32/api/oleacc/nf-oleacc-accessibleobjectfromwindow), [MSAA List-View control](https://learn.microsoft.com/en-us/windows/win32/winauto/list-view-control), [MSAA hit testing and location](https://learn.microsoft.com/en-us/windows/win32/winauto/navigation-through-hit-testing-and-screen-location).

Stdout and `evidence.json` include the provider, list HWND, child ID, physical rectangle, last unselected and first selected read intervals, stopwatch frequency, owned HWND, probe PID and exit, and cleanup readback. Use the start tick of the last unselected read and the end tick of the first selected read as the outer transition bounds. UTC is provided for correlation. The sampled transition establishes a change in the item's selection state while the verified HWND was live. The click instant, input source, and icon appearance require independent evidence. The Present count covers the whole bounded run.

With the explicit CUA experiment flag, success returns exit 3 and `EXPERIMENTAL_CUA_OVERLAY_UNVERIFIED` with `icon_witness=ICON_SELECTION_WITNESSED`. Omitting the flag applies strict occlusion and returns exit 0 on a successful witness. A failed witness returns exit 2. Host acceptance stays blocked and the aggregate icon status stays unverified in both modes. Preflight blocks launch when the local provider cannot supply the required child identity, rectangle, and selection state.

## Read-only blocker inventory

From Windows PowerShell 5.1 in the active console session, pass the standalone `-InventoryBlockers` switch. It uses the same desktop and Explorer topology checks, Z-order enumeration, 32-pixel guard band, and ROI search as console preflight. It writes JSON to stdout without launching the probe, capturing pixels, creating an evidence directory, or changing any window or session state.

```powershell
powershell.exe -NoProfile -NonInteractive -File .\scripts\desktop-dcomp-evidence.ps1 -InventoryBlockers
```

`ROI_FIT` (exit 0) reports the selected rectangle. `NO_FIT` (exit 2) includes the count of monitor intersections large enough to hold the ROI before accounting for blockers. A failed desktop, topology, or search check returns `BLOCKED` (exit 2) with the reason. The two blocker lists include windows whose guarded rectangles reach the host search region, in enumeration order. The report shows up to 64 entries total, top-level windows first, with full counts and an `OmittedCount`. Selection uses every enumerated blocker. Each entry includes the HWND, PID, process basename and class, the original physical rectangle (`Left`, `Top`, `Right`, `Bottom`), and visibility at enumeration. Process names and classes are bounded to 256 characters. Queries can race with changes to the desktop.

`CloakHResult` is zero on success, with `CloakFlags` zero for an uncloaked window or a bitmask for a cloaked one. Unknown fields are JSON `null`. `ExtendedStyle` is the observed bitmask. `LayeredAlphaStatus` is `unknown_style`, `not_layered`, `query_failed`, `no_global_alpha` (query succeeded without `LWA_ALPHA`), or `known` (query returned a global alpha, including zero). Cloak flags on Progman children are diagnostic. The sibling policy still counts those children.

The inventory describes rectangles used by preflight. `GetWindowRect` can include invisible resize borders, and `IsWindowVisible` reports style-based visibility. Geometry, visibility, cloak, and style provide no per-pixel alpha or compositor coverage. A successful `LWA_ALPHA` query establishes the documented global setting, including fully transparent global alpha at zero. Color-key flags alone leave the covered pixels unknown, and the query can fail for a window set up with `UpdateLayeredWindow`. A failed query leaves global alpha unknown. Strict runs use these fields as diagnostic metadata and keep the blocker geometry. [GetWindowRect](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getwindowrect) · [IsWindowVisible](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-iswindowvisible) · [GetLayeredWindowAttributes](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getlayeredwindowattributes).

## Experimental CUA overlay geometry exclusion

Add `-ExperimentalIgnoreCuaOverlay` to `-RunLocal` with the same probe path, or use it with `-InventoryBlockers`. Omitting the flag keeps strict geometry in both modes. RDP diagnostics always use strict geometry.

```powershell
powershell.exe -NoProfile -File .\scripts\desktop-dcomp-evidence.ps1 -RunLocal `
    -ExperimentalIgnoreCuaOverlay -ProbePath .\target\x86_64-pc-windows-msvc\release\probe_desktop_dcomp.exe
powershell.exe -NoProfile -NonInteractive -File .\scripts\desktop-dcomp-evidence.ps1 -InventoryBlockers -ExperimentalIgnoreCuaOverlay
```

The experiment omits a top-level blocker from ROI selection and pinned rechecks only when its PID is available and its process basename `cua-driver` and window class `Cua.AgentCursorOverlay` both match exactly, including case. Missing identity fields and other identities remain blockers. The 32-pixel guard still applies to all remaining blockers, including Progman children. The capture sees the actual desktop pixels. The overlay can still affect those pixels, and a failed alpha query leaves its alpha unknown. Baselines, both exact-RGB live samples, zero other changed pixels, the post-exit comparison, session and window checks, and cleanup still apply.

Experimental evidence reports `EXPERIMENTAL_CUA_OVERLAY_UNVERIFIED`. In render `evidence.json`, `DiagnosticOutcome` is `CHECKS_PASSED` or `BLOCKED`, with host acceptance blocked and icons unverified. Inventory stdout labels the experiment and reports `ROI_FIT`, `NO_FIT`, or `BLOCKED` as `DiagnosticOutcome`. Completed inventory searches include the standard geometry report under `Inventory`. Both forms include `ExcludedCuaOverlays` with HWND, PID, class, process basename, bounds, visibility, cloak and layered-alpha query status. Render evidence may include repeated entries from preflight and pinned observations. Exit 3 distinguishes an experimental fit or passed render checks from strict success. Exit 2 indicates a failed check or no fit.

## Opt-in RDP diagnostic

From Windows PowerShell 5.1 running inside the already-connected, unlocked RDP desktop under test, use the same trusted probe and local paths. `-RunRdpDiagnostic` selects a separate invocation mode. `-RunLocal` continues to require the active console session.

```powershell
powershell.exe -NoProfile -File .\scripts\desktop-dcomp-evidence.ps1 -RunRdpDiagnostic `
    -ProbePath .\target\x86_64-pc-windows-msvc\release\probe_desktop_dcomp.exe
```

The controller queries the caller's session on the local host. It requires `WTSActive`, RDP protocol `2`, a logged-on user, and an explicit unlocked flag, plus the process window station `WinSta0` and `Default` as both the input and thread desktop. The caller, Explorer shell, and any live probe must share the same nonzero session ID. The controller compares the session name, user, domain, logon time, and last connect and disconnect times with preflight before and after each ROI copy. It also checks the same Explorer topology, ROI monitor, and probe ownership as the console procedure. Query failures, unexpected state or protocol, or detected changes block the run. [WTS query and values](https://learn.microsoft.com/en-us/windows/win32/api/wtsapi32/ne-wtsapi32-wts_info_class) · [WTS extended session state](https://learn.microsoft.com/en-us/windows/win32/api/wtsapi32/ns-wtsapi32-wtsinfoex_level1_w) · [Input desktop behavior](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-openinputdesktop).

Keep the RDP session connected and unlocked with a stable display configuration throughout the run. The checks observe desktop and session state at discrete points, so a transient change can escape detection if the sampled state and identity are restored. RDP display virtualization, DPI or resolution changes, occlusion, and capture or color conversion can block exact-marker evidence. `session_mode=RDP_DIAGNOSTIC` identifies evidence from the host-side RDP session desktop only. It establishes neither physical-console equivalence nor what the RDP client displayed. The icon and full host acceptance requirements still apply.

## Fixture-only Windows test

From `rust/`, this command compiles the helper locally and runs in-memory bitmap and output fixtures plus two short-lived `where.exe` processes. It can run on Windows CI without starting a probe, capturing a desktop, or calling any Win32 desktop API.

```powershell
powershell.exe -NoProfile -NonInteractive -File .\scripts\desktop-dcomp-evidence.ps1 -SelfTest
if ($LASTEXITCODE -ne 0) { throw 'DirectComposition evidence fixtures failed.' }
```

The fixtures cover ROI selection around overlays, no fit, monitor and WorkerW bounds, negative virtual origins, deterministic ordering, and occlusion changes at the pinned ROI. Nomination fixtures cover console-only binding, malformed coordinates, mapping at a negative screen origin, overflow, and the existing guard band. MSAA fixtures exercise child IDs, role, name, physical bounds, identity changes, and selection-state decoding without querying a desktop. Inventory fixtures check explicit opt-in, fit and no-fit JSON, bounded counts, and unknown metadata versus known zero values. Experimental fixtures check strict defaults, exact two-field matching, exclusion records with unknown alpha, console-only binding, and blocked host acceptance even when all render checks pass. The session fixtures cover explicit RDP opt-in, the default console session gate, wrong session IDs, disconnected and locked states, unknown protocol, changes in logon, connection, or desktop identity, and changes in pinned client coordinates. Existing evidence fixtures cover missing host evidence, baseline colors, identical baseline/live pixels, coverage below threshold, insufficient or duplicate samples, process liveness, cleanup and post-exit failures, and ambiguous color changes. The process fixtures verify redirected output and exit codes 0 and 1 after the child has exited. The evidence assertions also reject null exit codes.
