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
