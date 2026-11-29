//! YUAUY Wallpaper's testable library boundary.
//!
//! Product baseline: Windows 11 24H2 or newer, x64 MSVC, Direct3D 11.
//! The app can use the image queue and recovery model independently of native
//! shell and rendering integration.

pub mod animation;
pub mod app_state;
pub mod desktop_host_gate;
pub mod diagnostics;
pub mod error;
pub mod image_queue;
pub mod monitor;
pub mod pacing;
pub mod platform;
pub mod render;
pub mod scheduler;
pub mod shell;
pub mod usage;
pub mod usage_probe;
pub mod workerw_probe_options;
