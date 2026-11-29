# Runtime orchestration evidence

Continuation of `2c6eb17` on `diag/workerw-20261128`. The exercised entry points were `AppRuntime::dispatch`, `dispatch_tray`, `update_displays`, and `next_deadline`, with an injected monotonic clock, sampler, catalog, decoder, and recording scene sink. The runtime owns one shared image queue and exposes one wakeup to its host.

## Red and green

The eight existing orchestration tests passed at `2c6eb17`. MSVC cross-Clippy reproduced `clippy::unnecessary_to_owned` in the replay loop. Four added regressions failed against the interrupted implementation and passed after the fixes.

| Regression | Red observation | Green result |
| --- | --- | --- |
| Failed transition frame | The retry deadline was already due | Failed submissions defer the next wakeup by at least 100 ms. Two failures and a successful retry consumed one load sample and one image claim in total. |
| All displays temporarily disconnected | Reconnecting the same IDs replayed zero scenes | Two surfaces removed, two added on reconnect, and both scenes replayed unchanged. No deadline while disconnected. The next slideshow opportunity was 30 seconds after reconnect. |
| Failed display bind | A repeated display event dropped the pending surface-add change | Retry used the diff from the last successful bind and restored the retained 11-layer scene with no scan, decode, or sample. |
| Failed retained-scene replay while paused | No retry wakeup was exposed | The same scene replayed on the next eligible wakeup. Pause stayed active and the slideshow deadline stayed disarmed. |

A native bind failure is returned to the host, which can retry on a shell or display event. After a successful bind, a presentation failure is returned and retried through the same wakeup used for playback. Successful replays before a failure are tracked so the retry can resume at the failed output.

## Orchestration coverage

| Scenario | Measured with the recording fixture |
| --- | --- |
| Opening | 11 claims for one output and 22 for two. Both one-photo rollover and distinct-photo inputs passed. All mains were submitted first, and each final startup scene had ten background layers followed by its main. Zero load calls through composition with the sampler set to 100%. |
| Idle and normal deadline | Zero work before the deadline. A single bounded sample preceded image claim and rendering on the selected monitor. The fixture used a 400 ms budget and simulated a 200 ms read. |
| Full-interval skips | Unknown and 60.0% each produced one sample and no claim or draw. Each next deadline was 30 seconds after the decision. A subsequent 59.9% permitted the transition. |
| Pausing, settings, and Quit | An active animation finished during pause. No idle reads or redraws followed. Invalid or unreadable YAML preserved settings and deadlines. Valid reload scanned once, changed the active 120 FPS software cap to 25 FPS (40 ms), and applied the new 7 s interval and CPU metric at the subsequent resumed deadline. Quit released the sink once and cleared wakeups. |
| Empty images | Empty startup and subsequent empty deadlines scanned once per opportunity, with zero decodes, presents, or utilization reads while no files were available. An immediate reload or a due scan finding a file decoded one candidate to reserve it. Recovery opened when no scene existed and preserved the last scene when one existed. |
| Shell and display | Shell events replayed the last submitted frame. Display resize, add, removal, and temporary disconnect used stable IDs and retained surviving scenes. A failed final frame kept the prior committed scene and delayed the next slideshow interval until final submission succeeded. |

## Verification

Ran from `rust/` with Rust and Cargo 1.99.1, the existing `rust/target` cache, and `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0`.

| Command | Actual result |
| --- | --- |
| `cargo test --offline --all-features --target x86_64-unknown-linux-gnu` | PASS. 165 passed, 0 failed, 0 ignored across 34 nonempty suites. Includes 153 existing non-orchestration tests and 12 orchestration tests. |
| `cargo fmt --all -- --check` | PASS. |
| `cargo clippy --offline --all-features --all-targets --target x86_64-pc-windows-msvc -- -D warnings` | PASS. |

The scene submission contract lives in `app_state::scene_model` for the later adapter to the renderer worktree at `a8b9f06`. The current logical scene retains committed photo layers for replay. Long-running texture and scene memory bounds remain open for renderer integration and T081.

Windows runtime execution, WARP and physical GPU output, visible VSync and mixed-refresh rates, shell reattachment, and actual CPU sample latency remain unverified here. This run used mocks for shell and tray events and performed no shell or registry mutations. Desktop startup remains gated. Task and acceptance checkboxes were left unchanged for review against the existing evidence requirements.
