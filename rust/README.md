# YUAUY Wallpaper · Rust developer build

The Rust workspace targets Windows 11 24H2 or later on x64 MSVC. The developer executable exposes bounded WARP and tray diagnostics. Production desktop startup, Windows sign-in and release installation are gated. [Release decision](../specs/001-rust-wallpaper-app/evidence/release-gate.md).

## Build and test

Use a Windows x64 Developer PowerShell with the Visual Studio C++ build tools, Windows SDK and Rustup available. From `rust/`, the pinned `rust-toolchain.toml` selects Rust 1.99.1 and its tools.

```powershell
rustup show active-toolchain
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings
cargo build --locked --release --all-features --target x86_64-pc-windows-msvc
cargo test --locked --all-features --target x86_64-pc-windows-msvc
```

The default suite leaves opt-in Windows tests ignored. The quickstart lists explicit native tests and the evidence needed for integrated acceptance. On Linux with both targets installed and the locked dependencies cached, run the deterministic and Windows compilation checks from `rust/`.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
cargo test --offline --locked --all-features --target x86_64-unknown-linux-gnu
cargo fmt --all -- --check
cargo clippy --offline --locked --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings
python3 tests/fixtures/generate_legacy_reference.py
```

## Run the developer build

Use an authorized Windows test desktop. From `rust/`, select one diagnostic per invocation. The all-features build enables the tray command.

```powershell
.\target\x86_64-pc-windows-msvc\release\yuauy-wallpaper.exe --owned-smoke
.\target\x86_64-pc-windows-msvc\release\yuauy-wallpaper.exe --owned-tray-smoke
.\target\x86_64-pc-windows-msvc\release\yuauy-wallpaper.exe --shell-smoke
```

`--owned-smoke` runs hidden WARP with synthetic photo fixtures and total-CPU sampling. `--owned-tray-smoke` exposes open settings, reload, pause/resume and Quit for up to 45 seconds. The sign-in item is disabled. Use **開啟設定檔** to locate the smoke's temporary `settings.yaml` while it is running. Set `image_folders: []`, save and choose **重新載入設定** to exercise the **沒有圖片** tooltip while reload and Quit remain available. The shell smoke uses a private window and message loop. An argument-free launch reports the desktop gate and exits unsuccessfully.

To use the developer ZIP, verify its hash, extract to a dedicated directory and run the executable with the same explicit argument from that directory. [Staging and removal](package/README.md).

## YAML and test data

The YAML schema uses `image_folders` for local drive-qualified directories and supports JPG, JPEG, JFIF and PNG. Defaults are a 30-second slideshow, `load_guard.threshold_percent: 60` and `max_fps: 120`. The single threshold skips at or above 60% under default settings, and the cap applies while animating together with DXGI VSync. `load_guard.metric: cpu_total` selects the WindowsEnv GPU-less test mode. The developer smokes generate their own temporary settings with short diagnostic intervals and a 30 FPS cap. There is no production configuration location selected by the executable.

Use the tracked schema example and synthetic or approved public fixtures. Keep personal photos, user YAML, absolute private paths, screenshots and logs out of Git. [YAML example](../specs/001-rust-wallpaper-app/contracts/config.example.yaml) · [Native acceptance](../specs/001-rust-wallpaper-app/quickstart.md).
