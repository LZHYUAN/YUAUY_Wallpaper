# US1 deterministic render core

Scope is T031, T032, T034, T035, T036 and the pure part of T040 under development gate `b5fa37e`.

## Legacy reference

The immutable baseline is `ec1af8f8d26061958a19e19e1f66c8c3a41c9f0d`. Reading both files with `git show` and stripping comments and blank lines found 86 identical executable lines in the shared animation block.

| Input | SHA-256 |
| --- | --- |
| `Form1.cs` | `f4522420190da27838450462dea0b894fcf00848f9b1ab278d1be345d7b3bc7e` |
| `Program.cs` | `606aa3d93f3c892ebe0f06915fe297d6e0d5ce97e92f10fd099e994425a94e4d` |
| `rust/tests/fixtures/legacy_reference.json` | `a16bcf7f4d5792bafd1414626e8639f73cdbb2213514d66fdeae20e7bf39532b` |

`python3 rust/tests/fixtures/generate_legacy_reference.py` passed, reporting `PASS: immutable fixture matches pinned master and deterministic binary32 approximation generator`. The checked-in fixture uses Python binary32 approximations. Direct .NET `MathF.Cosh` comparison remains open because this Linux environment has no local .NET runtime. Live GDI+/D3D parity remains part of desktop acceptance.

## Red and green

The test-first commands used `cargo test --manifest-path rust/Cargo.toml --offline --target x86_64-unknown-linux-gnu --test <name>`.

| Test binary | Red observed | Green observed |
| --- | --- | --- |
| `animation_golden` | Initial `` error[E0433]: cannot find `animation` in `yuauy_wallpaper` ``. The later final-wait regression failed with `assertion left == right failed`, actual `1.0` and expected `0.98999953` just before commit. | 5 passed. All 14 direct samples, 5 placement vectors, 34 historical ticks, masks with fractional edges, random offset bounds and committed transform. |
| `monitor_selection` | Initial `error[E0432]: unresolved imports` for `MonitorScenes` and `SurfaceChange`. The disconnected-topology test initially produced `` error[E0599]: no associated function or constant named `empty` found for struct `MonitorTopology` in the current scope ``. | 3 passed. All fixture selections, unequal physical resolution, negative origins, stable-ID retention, add/remove/resize and empty topology. The 5 existing `monitor_geometry` tests also passed. |
| `vsync_pacing` | `error[E0432]: unresolved imports` for `AnimationFrame`, `AnimationTimeline` and `DEFAULT_MAX_FPS`. | 3 passed. The 60/120/144/240 Hz matrix, cap reloads (60/120/240 FPS), fractional refresh, dropped wakeups, final-frame retry and idle suppression. The 5 existing `frame_pacing` tests also passed. |

The numeric assertions use absolute tolerances of `2e-7` for curves and scale, `2e-5` pixels for translation and `4e-6` degrees for rotation. Branch decisions, alpha truncation, fitted integer sizes and original tick inputs use exact comparisons. Intermediate frames interpolate between the historical binary32 tick values. The source's last animated frame is drawn at 1,320 ms and held for its final 40 ms wait. Logical completion is at 1,360 ms, and the static frame is submitted at the first eligible deadline thereafter. Missed frames leave the elapsed clock intact.

The Linux suite passed 112 tests with Rust 1.99.1 via `cargo test --manifest-path rust/Cargo.toml --offline --target x86_64-unknown-linux-gnu --all-targets --all-features`. Per-output deadlines were tested with an injected timestamp and a recording callback. Live VSync, mixed-refresh hardware, native surface recreation and scheduler integration remain separate acceptance work.

`cargo fmt --manifest-path rust/Cargo.toml --all -- --check`, `cargo clippy --manifest-path rust/Cargo.toml --offline --target x86_64-pc-windows-msvc --all-targets --all-features -- -D warnings`, and `git diff --check` also passed.
