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
