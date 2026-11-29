# WindowsEnv RDP ROI guard evidence

The WindowsEnv run at 2026-11-28 15:07:51Z used Windows build 26200.9974 in an active RDP session. Explorer PID 6924 owned the existing 1920 × 1080 WorkerW `0x504A6`, a direct child of Progman `0x10114`. DefView was `0x1012A`. The run verified the DefView / probe / WorkerW sibling order and recorded 182 `S_OK` Presents and zero busy Presents. It confirmed the probe child was absent after cleanup.

The 220 × 190 physical ROI started at `(1024,0)`, immediately to the right of the 1024 × 768 overlay. Both before PNGs and the after PNG shared SHA-256 `524B5077CEE61FC56AE4E9BD0F2149AF5FAA9A1FDE70415057E5675BBF02DD8A`. Both live PNGs shared SHA-256 `1B6568766341F81551FA75CC8B66EF98924E7C9EF80698F1ACC21B3E19B92E28`. Each live sample changed all 41,800 pixels from baseline. Of those, 38,910 changed to the exact marker and 2,890 changed to other colors, so the run was **BLOCKED** by the other-changed-pixel check.

Readback of the local live PNGs found all 2,890 deviations within the first 22 columns, with inclusive ROI-local bounds `x=0..21, y=21..189`. The expected ARGB was `FFF208BF`.

| Observed ARGB | Pixels |
| --- | ---: |
| `FFF108BE` | 2,161 |
| `FFF008BE` | 431 |
| `FFEF08BD` | 282 |
| `FFEE08BC` | 16 |

The darker colors next to the overlay edge are consistent with a possible compositor shadow. The captures establish the location and colors of the deviations. Their cause is unverified. The controller now applies a conservative 32-physical-pixel guard band when selecting and revalidating the pinned ROI. The exact RGB and zero-other-changed-pixel checks still apply. A guarded live run is pending. [Diagnostic procedure](../../../rust/scripts/desktop-dcomp-evidence.md).

**Foundation Gate and T037 remain blocked.** Icon visibility and click-through during the live marker remain unverified. Explorer restart recovery, including cleanup of the old probe and successful reattachment to a freshly verified host, also remains unverified. [Desktop-host lifecycle acceptance](windows25h2-existing-workerw-dcomp-2026-11-28.md#desktop-host-lifecycle-acceptance), [T037 task](../tasks.md).

## Guarded live attempt

The controller at `cb5a031` passed 61 fixture cases both on WindowsEnv and in [Windows CI](https://github.com/LZHYUAN/YUAUY_Wallpaper/actions/runs/46159123634). The same trusted native probe from `0345bc8` was SHA-256 verified, and a read-only inspection before the run still found the eligible WorkerW. The actual guarded run at `2026-11-28T15:19:05Z` exited 2 with `No unobstructed 220x190 ROI across 1 monitor intersections of sufficient size (6 top-level, 0 Progman child blockers).` No probe or pixel capture was started. A subsequent window inventory showed the CUA cursor-overlay window at `(0,0,1920,1080)` rather than the earlier `(0,0,1024,768)`. The supported session status reported `cursor_visible=false`; that status does not establish that the entire overlay has no visual effect. A read-only layer-attribute inspection failed to compile and yielded no additional evidence. No other window, Explorer, session, or security setting was changed to clear this blocker. No overlay exception was added. The guard correction is not yet visually verified, and full acceptance remains blocked.

## Hyper-V VMConnect follow-up

The user disconnected the ordinary RDP client and connected through Hyper-V VMConnect. Read-only preflight at `2026-11-28T15:29:54Z` found the same Explorer PID 6924 and WorkerW HWND `0x504A6` in active session 1; the console session 2 was only connected. The verified Progman and WorkerW bounds changed to 1366x768. This is consistent with VMConnect Enhanced Session Mode, which uses RDP (Microsoft documentation: https://learn.microsoft.com/en-us/windows-server/virtualization/hyper-v/enhanced-session-mode). The guarded RDP-mode run at `2026-11-28T15:30:43Z` again exited 2 before starting the probe or capture: `No unobstructed 220x190 ROI across 1 monitor intersections of sufficient size (5 top-level, 0 Progman child blockers).` The CUA overlay still reported 1920x1080 bounds covering the entire 1366x768 desktop. A read-only query of that HWND, after checking its PID, returned `EXSTYLE=080800A0 LAYER_ATTRIBUTES_OK=False ALPHA=0 FLAGS=0 ERROR=0`; the failed attribute query does not establish invisibility or safe exclusion. No settings, session, Explorer or overlay were altered. Full acceptance and T037 remain blocked. Local-console acceptance requires a supported test environment with positively verified session and unobstructed ROI.

## Hyper-V basic console follow-up

At 2026-11-28T15:35:10Z the owner had closed RDP and entered the Hyper-V console. `query session` reported console session 1 active, matching caller and Explorer PID 6924. The existing WorkerW `0x504A6` remained eligible; its and Progman's bounds changed to 1024x768. The cursor overlay still had a 1920x1080 rectangle. A read-only layer-attribute report returned EXSTYLE=080800A0 and GetLayeredWindowAttributes=false, so global transparency was not established. Hash-verified `-RunLocal` inspection exited 0, but preflight again returned `No unobstructed 220x190 ROI across 1 monitor intersections of sufficient size (6 top-level, 0 Progman child blockers).` No attachment or capture started. The console session transition was successful, but it did not clear the overlay. No permitted overlay-management capability was found in the scoped tool catalog. The Foundation Gate and T037 remain blocked, without restarting Explorer, altering the overlay, or changing acceptance criteria.

## User-authorized CUA geometry-only experiment (2026-11-29)

Diagnostic controller `c0c9786` adds the opt-in `-ExperimentalIgnoreCuaOverlay` mode. Both WindowsEnv and [Windows CI](https://github.com/LZHYUAN/YUAUY_Wallpaper/actions/runs/46204562158) passed 87 fixture cases. The experiment excludes the exact top-level `cua-driver`/`Cua.AgentCursorOverlay` identity from candidate geometry; it never changes the overlay, assumes transparency, or claims formal visual/host acceptance. Inventory confirmed HWND `0x20042`, PID 10972, global alpha query failed. The ordinary Notepad and Windows Terminal windows were verified minimized through their normal UI; no Explorer restart or private message was issued.

On Windows build 26200.9974, active console session 1, the existing WorkerW remained eligible. The guarded probe at ROI `(32,0)` (220x190) ran for 3000 ms from 2026-11-29T00:05:40Z. It recorded 181 successful Presents, zero busy, verified sibling order, owned-window destruction and exit 0. Two before PNGs and the after PNG shared SHA-256 `37A055000F6F64A998FA86DA8B0D2B97605BA3048C79EE43F78F1A0752065784`. Both live PNGs shared SHA-256 `DA9F2236011113E647AFC3E1D5D2E65D52F41A902F0D7FFD483D72034E61D747`. Each live capture had 38,500 newly exact marker pixels (92.1053% of 41,800), 1,012 other changed pixels, and 2,288 unchanged pixels. The experimental controller exited 2 with `EXPERIMENTAL_CUA_OVERLAY_UNVERIFIED`, diagnostic outcome `BLOCKED`, because 1,012 changed pixels had colors other than the marker. The raw samples are retained locally in `YUAUY-acceptance-c0c9786/console-experimental/dcomp-20261129T000540Z-9f5094a826d944b49c21b0aa044352ca` under the Windows user temporary directory. The result demonstrates visible pixels on the local console, not verified icon preservation, an unobstructed formal sample or restart recovery. Foundation Gate and T037 remain blocked.

### Console pixel and icon readback

A fresh local readback of the two identical live PNGs found all 3,300 non-marker pixels in the first four columns of the grid of 10 × 10 pixel cells. Deviations clustered in ROI-local rows 0–79 and 100–189. All remaining pixels matched ARGB `FFF208BF`. The histogram was dominated by darker magenta values consistent with scaled marker colors, including `FFB60690`, `FFC5079C`, `FF790460`, and `FFD507A8`.

A separate desktop UI Automation readback of Explorer's Progman list items reported the following physical screen bounds.

| Desktop list item | X bounds | Y bounds |
| --- | --- | --- |
| Recycle Bin | 0–78 | 5–75 |
| Edge | 0–78 | 103–188 |

The other reported items were below the two clusters or at x=936. For the original ROI beginning at screen (32,0), the two clusters overlap the observed icon column at the corresponding heights. The locations and colors are consistent with foreground desktop icons affecting the sample. This run leaves icon click-through and Explorer restart recovery unverified. Foundation Gate and T037 remain blocked.

The independently observed layout nominated a 220 × 190 background rectangle at Progman client (128,64). Use it only if a fresh same-session icon check and the Progman client-to-screen mapping confirm clearance. From `rust/`, the exact command for the nominated console ROI with the same CUA experiment is:

```powershell
powershell.exe -NoProfile -File .\scripts\desktop-dcomp-evidence.ps1 -RunLocal `
    -ExperimentalIgnoreCuaOverlay -NominatedClientPosition '128,64' `
    -ProbePath .\target\x86_64-pc-windows-msvc\release\probe_desktop_dcomp.exe
```

[Nomination and preflight rules](../../../rust/scripts/desktop-dcomp-evidence.md#nominated-background-roi).

### Nominated background live run and icon input follow-up

Controller `d132a71` passed 93 fixtures on WindowsEnv and in [Windows CI](https://github.com/LZHYUAN/YUAUY_Wallpaper/actions/runs/46205400331), with 79 offline Rust tests. Fresh same-session UIA bounds confirmed clearance of the nominated (128,64) 220x190 ROI. The hash-verified console experimental run at 2026-11-29T00:15:37Z recorded 182 successful Presents, zero busy, both live samples with 41,800 newly exact marker pixels (100%), zero other changes, verified own-window destruction/absence, and identical before/after SHA-256 `B03834EBD516F3F2E963735149DADB7C40A8DAB0A1D3C6C069C9DFB1D49F3528`. Both live images had SHA-256 `34CEA5E697ACED0B7DE2B9BD4BA208C9FE5A86E1BBD47F8E27578C47EB90B92C`. The result is `EXPERIMENTAL_CUA_OVERLAY_UNVERIFIED`, diagnostic outcome `CHECKS_PASSED`, exit 3, not formal host acceptance. Local run directory: `YUAUY-acceptance-d132a71/console-experimental/dcomp-20261129T001537Z-622e108d8b14456bb0cbd50555eadf2a`.

Ordinary desktop single-clicks changed the UIA selected item between the two left-column icons. The first local UIA synchronization attempt found no list items and did not launch. A separate 10-second probe produced 606 successful Presents and exited cleanly, but the input occurred after exit. A 13-second delayed start also began after input and the observer then detected a blocker. A final 9-second delayed attempt observed the same owned HWND 132988 under the icons from 00:24:07.620Z through 00:24:11.827Z. The CUA desktop single-click at (39,140) was bracketed by 00:24:08.824Z and 00:24:11.482Z on the bridge clock, and UIA readback at 00:24:13.858Z showed the target selected and prior item deselected. The local observer subsequently reported an overlapping top-level window, and independent clock synchronization and uninterrupted post-input topology were not established. Treat this as encouraging interaction evidence, not a formal pass. Final readback confirmed no running probe and eligible original WorkerW; the final attempt did not yield an explicit cleanup summary. No Explorer restart, private message, checkpoint restore, or system/security change was performed. Full icon and restart recovery acceptance and T037 remain blocked.

### Experimental render on the replacement Explorer topology

After the user reported an Explorer restart, read-only checks on Windows 26200.9974 found active console session 1 at 1024 × 768 with an eligible replacement topology. The cause and exact restart sequence were not observed. The old Explorer PID 6924 had Progman and shell HWND `0x10114`, DefView `0x1012A`, and WorkerW `0x504A6`. The new Explorer PID 5764 had Progman and shell HWND `0x10102`, DefView `0x10106`, and WorkerW `0x20314`. No old probe process remained at the check. The diagnostic operator sent no private shell message and performed no Lively operation.

The hash-verified `d132a71` rerun at `2026-11-29T00:30:25Z` used the same nominated (128,64) background ROI. Probe PID 1576 reported 180 `S_OK` Presents, zero busy, and verified DefView / probe / WorkerW sibling order. The probe exited 0 after destroying owned HWND 262614, and the controller verified its absence. Both live samples had 41,800 of 41,800 newly exact marker pixels with zero other changes. The before/after SHA-256 was `B03834EBD516F3F2E963735149DADB7C40A8DAB0A1D3C6C069C9DFB1D49F3528` and both live SHA-256 values were `34CEA5E697ACED0B7DE2B9BD4BA208C9FE5A86E1BBD47F8E27578C47EB90B92C`. The hashes match the earlier experimental run.

The controller returned exit 3, `EXPERIMENTAL_CUA_OVERLAY_UNVERIFIED`, `diagnostic_outcome=CHECKS_PASSED`, `host_acceptance=BLOCKED`, and `icons=UNVERIFIED`. Raw evidence stays under the Windows user temporary directory at `YUAUY-acceptance-d132a71/console-restart-experimental/dcomp-20261129T003025Z-2f9d781c65034eaeae79867a889b52e9`. The run demonstrates repeatable experimental rendering on a verified replacement host. Initialization, supervised live host-loss recovery, and icon visibility and interaction remain open acceptance checks. The opt-in local witness is ready for a supervised Windows trial. [Icon selection witness procedure](../../../rust/scripts/desktop-dcomp-evidence.md#opt-in-icon-selection-witness).

### Selection witness attempt on the replacement topology

On diagnostic revision `811d20a`, Windows CI run `46207198958` and the 97 WindowsEnv fixtures passed, as reported by the operator. The live witness attempt at 2026-11-29T00:43:40Z stopped in UI Automation preflight with “UIA did not identify exactly one Explorer icon at physical point (39,140).” An ordinary CUA single-click selected the expected Explorer list item. The live probe never started, so the click established no transition during attachment. The replacement Explorer PID 5764 and WorkerW HWND `0x20314` remained verified. The prior repeat at the nominated experimental ROI still accounts for the exact 41,800/41,800 marker pixels and cleanup. The read-only MSAA replacement requires a supervised Windows trial. [Selection witness procedure](../../../rust/scripts/desktop-dcomp-evidence.md#opt-in-icon-selection-witness).

### MSAA witness and reusable lifecycle follow-up (2026-11-29)

Commit `8ab0e24` implements the event-driven existing-host lifecycle manager at the shell boundary and a read-only MSAA selection observer. The full offline Rust suite passed 87 tests (including eight new lifecycle tests); formatting and Windows-target Clippy passed. [Native Windows CI](https://github.com/LZHYUAN/YUAUY_Wallpaper/actions/runs/46208302297) completed successfully; both CI and WindowsEnv ran 120 synthetic evidence fixtures successfully. Two hash-verified experimental icon-witness runs (00:51:18Z and 00:52:54Z) returned exit 2 at nominated-ROI occlusion preflight before the MSAA read or native probe launch. The ordinary CUA single-clicks changed the selected Explorer item, but cannot be counted as live-render interaction. Closing only the Voicemeeter About dialog and showing the desktop did not clear the blocker for the latter attempt. No further foreign-window modification or acceptance relaxation was made. Neither automatic creation of missing WorkerW nor supervised live host loss and reattachment has been verified. The reusable lifecycle manager is not an activated native production adapter; T037 and the Foundation Gate remain blocked. Do not merge as accepted production hosting.
