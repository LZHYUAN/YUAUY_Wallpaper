# US3 current-user autostart development evidence

**2026-11-29 · Mock-registry transaction PASS · Native registry verification PENDING**

The transaction queries only the app-owned value through its registry interface. An enable writes the quoted executable command. A disable deletes the value. Both read back after attempting a mutation, including after access denied. An exact match verifies enable, and absence verifies disable. An unverifiable read keeps the previous checkmark and exposes an error. A stale command is visible and can be repaired through explicit enable. The tests ran against an in-memory registry stand-in, including the unrelated-value fixture.

## Red and green

`cargo test --offline --target x86_64-unknown-linux-gnu --test autostart_registry`, run from `rust/`.

- The initial compilation failed with E0432 for the missing `yuauy_wallpaper::autostart` module.
- Without post-mutation read-back, 1 test passed and 4 failed. The access-denied test reported `left: ["read", "delete"]` and `right: ["read", "delete", "read"]`. The failed-read test reported `left: None` and `right: Some(Read(AccessDenied))`. The toggle test reported `assertion failed: enabled.checked`. The moved-path test reported `assertion failed: autostart.set_enabled(&mut registry, true).checked`.
- After adding read-back, all 5 tests passed. The additional moved-path assertion then failed with `stale registration must be visible`. Exposing the stale registration restored the green result of 5 passed, 0 failed. The final Linux all-features suite also passed.

## Native adapter

The Windows implementation requires `developer-settings` and construction with an explicit, existing executable path. It binds to `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` and value `YUAUY_Wallpaper`. Its write is restricted to the validated command, with a 260 UTF-16 code-unit limit. MSVC cross-Clippy passed with all features and targets. [Microsoft Run key documentation](https://learn.microsoft.com/en-us/windows/win32/setupapi/run-and-runonce-registry-keys)

**Pending native verification (T066).** No live registry operation was performed. An authorized disposable Windows user session is needed for native read, write, delete, read-back, external startup restrictions, sign-in behavior, and cleanup of the test-owned entry. Duplicate-launch behavior was checked only through the single-instance handle decision test. The Win32 mutex wrapper and sign-in relaunch remain unverified.
