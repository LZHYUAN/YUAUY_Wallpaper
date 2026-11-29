# US3 settings and tray development evidence

**2026-11-29 · Isolated development PASS · WindowsEnv verification PENDING**

Scope follows b5fa37e. The settings transaction and tray model run independently of the desktop host. The settings transaction accepts a staged image source from its caller, including an empty source. The supplied frame pacers apply the new cap using their last submission time. The Windows tray adapter requires the `developer-settings` feature and an explicit caller on its owning message thread. Production startup and the application state reducer retain their existing behavior.

## Red and green

Run the tests from `rust/` with `cargo test --offline --target x86_64-unknown-linux-gnu` and the selector in each row. The first runs for the new modules failed to compile with E0432 for the missing APIs. The table records the subsequent assertion failures before each behavior was completed.

| Selector | Red result and exact failure excerpt | Green result |
| --- | --- | --- |
| `--test config_contract` | 2 passed, 3 failed. The schema test printed `max_fps: !custom 120`. The path test printed `['relative']`. The diagnostic test reached ``called `Result::unwrap_err()` on an `Ok` value``. | 5 passed, 0 failed. |
| `--test config_reload --test frame_pacing` | The initial reload-only run had 2 passed, 1 failed. `assertion failed: !pacers[0].ready(last_submit + Duration::from_millis(9))`. | 3 reload and 5 existing pacing tests passed, 0 failed. |
| `--test tray_model` | 2 passed, 2 failed. `負載資訊無法取得` and `assertion failed: tray.tooltip().contains("無法讀取自動啟動設定（存取遭拒）")`. | 4 passed, 0 failed. |
| `--lib single_instance` | 0 passed, 1 failed. `assertion failed: duplicate.is_none()`. | 1 passed, 0 failed. The test used an in-memory stand-in for the handle. |

The config tests cover the tracked example, defaults of 30 seconds, 60% and 120 FPS, explicit CPU mode, boundary thresholds, obsolete and unexpected keys, duplicate keys, custom tags, and scalar types. Folder validation is lexical on ordinary drive-qualified Windows paths. It accepts Unicode and detects duplicate spellings across case, separators and trailing separators. The reload tests use disposable YAML files and a caller-supplied source to exercise invalid and missing files, preparation failure, recovery from an empty source, and the effect of the cap on mixed-refresh pacers.

## Verification

Run from `rust/`. The Linux all-features suite reported 114 passed, 0 failed, 0 ignored. The MSVC Clippy command finished successfully and type-checked the native adapters. Formatting and Git whitespace checks passed.

```sh
cargo test --offline --target x86_64-unknown-linux-gnu --all-features
cargo clippy --offline --target x86_64-pc-windows-msvc --all-targets --all-features -- -D warnings
cargo fmt --all --check
git diff --check
```

**Pending native verification (T065).** The owned Win32 notification icon, Traditional Chinese tooltip and popup, keyboard and mouse callbacks, real Explorer restart re-registration, and icon cleanup require a Windows run. The adapter returns menu actions to its caller. Opening the YAML editor, applying reloads to the production queue and renderer, and releasing production desktop resources on Quit remain integration work. The display-rate checks exercised software frame deadlines. Windows presentation, live single-instance behavior and the desktop release gate remain pending. [Microsoft notification area documentation](https://learn.microsoft.com/en-us/windows/win32/shell/taskbar)
