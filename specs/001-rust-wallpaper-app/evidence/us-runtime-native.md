# Owned-surface runtime evidence

Implemented in the working tree based on `b584fcc`. The explicit Windows command `yuauy-wallpaper --owned-smoke` runs the application runtime, file catalog, WIC decoder, whole-system CPU sampler and D3D11 WARP renderer on one hidden 320×180 window it creates and owns. It uses twelve tiny synthetic PNG/JPEG fixtures and a YAML file in a unique temporary directory. It requires a drive-qualified local temporary path accepted by the settings parser. The command never calls the shell host or registry and the default desktop path remains gated.

## Submission and recovery

- The pure geometry bridge uses the existing renderer's crop, frame and transform functions. It keeps the application's back-to-front layer order, desktop offsets, legacy integer centering, white masks and transformed premultiplied black cover. It rejects malformed geometry before GPU work.
- AppRuntime supplies the wakeups. The owned sink constructs its renderer without a frame schedule and directly calls DXGI `Present(1, 0)`. Runtime deadlines for active animation advance from successful submission completion, while animation samples use monotonic elapsed time at frame start. A blocking call can lower achieved FPS. Successful hidden swap-chain calls establish API completion only. [DXGI Present reference](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/nf-dxgi-idxgiswapchain-present)
- Each output reuses textures by immutable queue generation and canonical path. A reload advances the generation and the old and new versions can coexist. The sink checks decoded layout even for cache hits, rejects conflicting identities within the same frame and stages new textures before submission. Successful frames drop textures absent from the submitted geometry. Failed validations and uploads preserve the previous cache and committed logical scene. Output replacements are staged before the topology bind commits. Removal and shutdown release the corresponding owned resources.
- If upload, drawing setup or Present reports device loss, the sink drops that output's swap chain, device, textures and HWND and returns the error. AppRuntime retains its existing claims and retries through its 100 ms presentation retry deadline. The sink then creates a fresh owned surface and uploads the claims in the retried frame. The Windows opt-in test injects a loss report at the adapter's error-handling boundary and checks HWND destruction, recreation and isolation of the other output. It also checks texture identity across reload generations, stale resource release and rejected submissions. Driver-triggered loss remains unverified.
- Existing WIC limits cap encoded and decoded allocations per image at 64 MiB and 128 MiB respectively. Each missing texture is premultiplied and uploaded separately. The smoke keeps at most twelve tiny decoded claims and stops after one normal transition. An indefinite run can accumulate historical layers in AppRuntime's retained logical composition. Their CPU pixels and referenced GPU textures have no fixed aggregate ceiling. The vertex buffer also retains its high-water allocation for the life of an output.

## Executed locally

Ran in `rust/` on Linux with Rust 1.99.1 and the existing `rust/target`, using `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0`.

| Command | Observed result |
| --- | --- |
| `cargo test --offline --all-features --target x86_64-unknown-linux-gnu --test runtime_render_scene` | Red against a compile-only bridge returning an empty scene. All three assertions failed on missing layers or acceptance of invalid geometry. |
| `cargo test --offline --all-features --target x86_64-unknown-linux-gnu --test runtime_render_scene --test owned_render_scene` | Green with 7 passed. |
| `cargo test --offline --locked --all-features --target x86_64-unknown-linux-gnu` | 174 passed, 0 failed, 0 ignored across 36 nonempty suites. Includes the blocking-submission pacing regression. Windows-only tests were excluded by target. |
| `cargo fmt --all -- --check` | PASS. |
| `cargo clippy --offline --locked --all-features --all-targets --target x86_64-pc-windows-msvc -- -D warnings` | PASS. Type-checked the native CLI and both new opt-in native tests. |
| `cargo run --offline --locked --target x86_64-unknown-linux-gnu --bin yuauy-wallpaper -- --owned-smoke` | Reported that Windows is required and exited 1 as expected. |

## Windows opt-in

Run the following on Windows from `rust/`. The test entry points are ignored in the normal suite and can be selected explicitly on a Windows CI runner. The workflow configuration was left for review.

```powershell
cargo run --locked --target x86_64-pc-windows-msvc --bin yuauy-wallpaper -- --owned-smoke
cargo test --locked --all-features --target x86_64-pc-windows-msvc --test owned_runtime_windows -- --ignored --nocapture
cargo test --locked --all-features --target x86_64-pc-windows-msvc --lib cache_is_per_output_and_recovers_after_injected_loss_report -- --ignored --nocapture
```

The smoke checks main-first startup with eleven decoded claims and zero CPU calls before settling. It uses a one-second slideshow interval, a synthetic 60 Hz output, a 30 FPS cap and a 100% smoke-only threshold. At each due opportunity it logs the real CPU reading and measurement time. Unknown or 100% CPU readings skip the opportunity under the runtime policy. Success requires a twelfth WIC claim and a successfully submitted final normal frame before shutdown. The 12-second host-loop budget limits scheduling and retries. Synchronous Windows calls in progress can overrun that budget.

Windows execution was unavailable here. Native outcomes, sampled CPU values and latency, and driver-triggered recovery are pending. The hidden smoke provides no evidence for visible VSync, mixed-refresh or physical GPU performance, WorkerW or icon behavior, Explorer reattachment, or tray and autostart acceptance. The formal desktop gate remains blocked and T020–T077 checkboxes were left for review.

## Native hosted-runner result (2026-11-29)

Windows CI [46226035298](https://github.com/LZHYUAN/YUAUY_Wallpaper/actions/runs/46226035298), commit `e10b004`: success, 179 deterministic tests passed (4 ignored), plus the three explicit WARP tests passed: actual texture pixel readback, cache/recreation after an injected loss report, and the owned runtime smoke. Both native WIC tests passed. The smoke reported `opening_claims=11 startup_cpu_calls=0 opening_presents=26`, `cpu_sample=Percent(23.076923) elapsed_ms=200`, `PASS owned_smoke backend=WARP normal_claims=1 cpu_calls=1 presents=67`. This is native hidden WARP on the hosted runner, with a synthetic 60 Hz output, 30 FPS cap, 1 s interval and smoke-only 100% threshold, not physical-display timing, a desktop screenshot, or WindowsEnv acceptance.
