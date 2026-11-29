//! YUAUY Wallpaper's testable library boundary.
//!
//! Product baseline: Windows 11 24H2 or newer, x64 MSVC, Direct3D 11.
//! Core stories can be developed independently of native desktop acceptance.
//! Windows settings adapters require an explicit developer feature and caller.

pub mod animation;
pub mod app_state;
pub mod autostart;
pub mod desktop_host_gate;
pub mod diagnostics;
pub mod error;
pub mod image_queue;
pub mod monitor;
pub mod pacing;
pub mod platform;
pub mod render;
pub mod scheduler;
pub mod settings;
pub mod shell;
#[cfg(any(test, all(windows, feature = "developer-settings")))]
pub mod single_instance;
pub mod tray;
pub mod usage;
pub mod usage_probe;
pub mod workerw_probe_options;
