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
- `cargo clippy --locked --offline --all-targets --target x86_64-pc-windows-msvc -- -D warnings` passed on Linux. Native Windows execution and visual verification are pending.
