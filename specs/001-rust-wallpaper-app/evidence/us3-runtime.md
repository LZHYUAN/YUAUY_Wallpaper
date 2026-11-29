# US3 developer tray runtime evidence

**2026-11-29 · Worktree `dev/tray-runtime-20261129` at base `e10b004` · Linux and MSVC cross-checks passed · Native Windows execution pending**

T060–T064 are wired through the explicitly selected `--owned-tray-smoke` command on Windows with `developer-settings`. The smoke creates one private hidden WARP surface, a notification icon, a temporary `settings.yaml`, and synthetic image data in memory. Its catalog ignores every folder except the synthetic source. It uses a three-second slideshow interval and a deterministic unknown-load sampler so the tray can expose load status during the 45-second run. Passing a different folder or an empty list in the scratch YAML lets the runtime show `沒有圖片` without reading any image directory.

The owning thread waits on the Windows message queue with `MsgWaitForMultipleObjectsEx`, using the earlier of `AppRuntime::next_deadline()` and the smoke cutoff. A window timer closes the modal popup at the cutoff. The message loop handles `WM_QUIT`, and the Quit menu item and cutoff use the same runtime cleanup path. The notification window consumes `TaskbarCreated` broadcasts and re-registers its own icon. Tooltip changes are applied only when the displayed text changes, with the latest text retained for restoration. The smoke never emits the taskbar broadcast. [Microsoft Win32 message wait](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-msgwaitformultipleobjectsex) · [Taskbar creation notification](https://learn.microsoft.com/en-us/windows/win32/shell/taskbar) · [Win32 timers](https://learn.microsoft.com/en-us/windows/win32/winmsg/about-timers)

Reload, Pause and Resume dispatch to `AppRuntime`. Open Settings launches system Notepad only on explicit menu selection, after verifying the path matches the owned local scratch YAML and the file is regular, has a single link, and resolves to its expected location. Reload applies the same file validation. The default menu controller has no registry capability, so autostart is disabled in the live smoke. Injected-registry tests exercise a real `Autostart` transaction, including menu-open refresh, immediate write/delete, read-back, and denied-operation status. No HKCU values were accessed by this work. Production startup remains gated and `--owned-smoke` retains its existing entry point.

The Windows smoke acquires the session-local `DeveloperInstance` before creating the temporary files, tray or WARP surface, then makes a second actual named-mutex acquisition and asserts rejection. The guard stays live through teardown. The Windows test also checks that a new acquisition succeeds after release. Both Windows checks passed MSVC cross-clippy and await native execution.

## Verification

Commands ran from `rust/` with the on-disk `rust/target`, `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0`, and `CARGO_INCREMENTAL=0` for Cargo builds.

| Command | Result |
| --- | --- |
| `cargo test --offline --locked --all-features --target x86_64-unknown-linux-gnu` | PASS, 178 tests. Includes menu and mock-registry transactions, loop deadline decisions, and existing runtime tests. |
| `cargo clippy --offline --locked --all-features --all-targets --target x86_64-pc-windows-msvc -- -D warnings` | PASS, including the Windows-only tests. |
| `cargo check --offline --locked --features developer-settings --bin yuauy-wallpaper --target x86_64-pc-windows-msvc` | PASS. |
| `cargo check --offline --locked --no-default-features --bin yuauy-wallpaper --target x86_64-pc-windows-msvc` | PASS. |
| `cargo fmt --all -- --check` and `git diff --check` | PASS. |

## Pending Windows evidence

The named-mutex test can run on native Windows without an interactive tray. The opt-in tray test needs an interactive Windows session with Explorer and WARP. Native icon registration and removal, menu interaction, `WM_QUIT`, and restoration after a naturally received `TaskbarCreated` broadcast remain pending. T065 WindowsEnv acceptance and T066 live autostart verification remain pending.

```powershell
cargo test --locked --features developer-settings --test owned_tray_windows duplicate_native_instance_is_rejected_until_guard_drops
cargo test --locked --features developer-settings --test owned_tray_windows owned_tray_smoke_cli -- --ignored --nocapture
cargo run --locked --features developer-settings --bin yuauy-wallpaper -- --owned-tray-smoke
```
