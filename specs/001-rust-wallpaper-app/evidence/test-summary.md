# T078 · Final test summary · 2026-11-29

The audit started with a clean isolated Linux worktree at `f695f1e450d1c12f517c28b6c7ff314a01fcddaf`. Commands below ran from `rust/` with the existing `target/`, `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0` and `CARGO_INCREMENTAL=0`. Rust 1.99.1 (`58cf8f9c35b355199727627d07ae34a4e2846d67`, LLVM 23.1.1), Cargo 1.99.1 (`5f94df478`), rustfmt 1.10.0-stable and Clippy 0.1.99 were active. Both target standard libraries were installed.

| Local command | Result |
| --- | --- |
| `cargo test --offline --locked --all-features --target x86_64-unknown-linux-gnu` | PASS, exit 0, 178 passed, 0 failed, 0 ignored. Windows-only harnesses built for Linux ran zero tests. |
| `cargo fmt --all -- --check` | PASS, exit 0. |
| `cargo clippy --offline --locked --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings` | PASS, exit 0. Compiles/checks the Windows code and tests on Linux. |
| `cargo test --offline --locked --all-features --target x86_64-unknown-linux-gnu --test animation_golden --test monitor_selection` | PASS, exit 0, 5 animation and 3 monitor tests. These are included in the Linux total. |
| `python3 tests/fixtures/generate_legacy_reference.py` | PASS, exit 0 and identical frozen vectors. [Fixture provenance](legacy-parity-final.md). |

Local Cargo checks emitted no compiler warnings. The separate bounded retention run is documented with its method and results. [Performance](performance.md).

## Hosted Windows results

The cached raw log for [Windows CI 46226630306](https://github.com/LZHYUAN/YUAUY_Wallpaper/actions/runs/46226630306) records a successful `270c2e1` job on `windows-2025` with Rust 1.99.1 MSVC x64. `git diff --name-only 270c2e1..f695f1e` lists four documentation files under `specs/`. Rust code, lockfile, fixtures and workflow inputs were identical. A fresh hosted run on `f695f1e` was SKIPPED.

| Hosted CI command | Cached result |
| --- | --- |
| `cargo fmt --all -- --check` | PASS. |
| `cargo clippy --locked --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings` | PASS, 36.43 s. |
| `cargo build --locked --release --all-features --target x86_64-pc-windows-msvc` | PASS, 41.38 s. |
| `cargo test --locked --all-features --target x86_64-pc-windows-msvc` | PASS, 184 passed, 0 failed, 5 ignored. Includes native WIC fixtures and the instance guard. |
| Same test command with `--lib owned_renderer_warp -- --ignored --nocapture` | PASS, 1 hidden WARP renderer/pixel readback. |
| Same test command with `--lib cache_is_per_output_and_recovers_after_injected_loss_report -- --ignored --nocapture` | PASS, 1 hidden WARP per-output cache and injected device-loss test. |
| Same test command with `--test owned_runtime_windows -- --ignored --nocapture` | PASS, 1 hidden WARP smoke with native WIC and one total-CPU sample at the normal due time. |

The log contains Rustup's toolchain auto-install warning and Node deprecation warnings from the artifact action. The Clippy and release build steps emitted no Rust compiler warnings. The standalone hosted WARP clear/present succeeded on a hidden window. The hosted total-GPU probe reported `budget_exceeded_before_collect`. Read-only topology checks and hidden pacing give diagnostic evidence only. The interactive tray smoke and physical acceptance were not exercised in that job. [WindowsEnv gate](windowsenv-final.md) · [Physical GPU gate](physical-gpu-final.md).

**T078 result.** PASS for the fresh local checks and corroborated hosted build/test at the identical Rust source. The native release build was observed in the prior hosted job. The Linux audit did not link or run a Windows executable. C# files and historical refs are verified in the parity report. [Legacy parity](legacy-parity-final.md).
