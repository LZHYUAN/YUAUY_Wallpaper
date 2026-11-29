//! Typed, validated settings. Windows paths are checked lexically on every host.
use std::{
    collections::HashSet,
    fs,
    num::NonZeroU32,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::Deserialize;
use yaml_serde::Value;

use crate::{
    error::AppError,
    pacing::FramePacer,
    platform::{UsageMetric, is_local_windows_path},
};

#[derive(Debug, Clone, PartialEq)]
pub struct WallpaperSettings {
    image_folders: Vec<PathBuf>,
    slideshow_interval: Duration,
    max_fps: NonZeroU32,
    load_guard: LoadGuard,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoadGuard {
    pub enabled: bool,
    pub metric: UsageMetric,
    pub threshold_percent: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    image_folders: Vec<String>,
    #[serde(default = "default_interval")]
    slideshow_interval_seconds: u64,
    #[serde(default = "default_max_fps")]
    max_fps: NonZeroU32,
    #[serde(default)]
    load_guard: GuardConfig,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct GuardConfig {
    enabled: bool,
    metric: Metric,
    threshold_percent: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Metric {
    GpuTotal,
    CpuTotal,
}

const fn default_interval() -> u64 {
    30
}

const fn default_max_fps() -> NonZeroU32 {
    NonZeroU32::new(120).unwrap()
}

impl Default for GuardConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            metric: Metric::GpuTotal,
            threshold_percent: 60.0,
        }
    }
}

impl WallpaperSettings {
    pub fn parse(yaml: &str) -> Result<Self, AppError> {
        // A Value preserves YAML scalar types before typed deserialization.
        let value: Value = yaml_serde::from_str(yaml).map_err(|_| AppError::InvalidYaml)?;
        let root = value.as_mapping().ok_or(AppError::InvalidYaml)?;
        if has_tag(&value)
            || root
                .get("load_guard")
                .is_some_and(|guard| !guard.is_mapping())
        {
            return Err(AppError::InvalidYaml);
        }
        let config: Config = yaml_serde::from_value(value).map_err(|_| AppError::InvalidYaml)?;
        if config.slideshow_interval_seconds == 0
            || !(0.0..=100.0).contains(&config.load_guard.threshold_percent)
            || !valid_folders(&config.image_folders)
        {
            return Err(AppError::InvalidYaml);
        }
        Ok(Self {
            image_folders: config
                .image_folders
                .into_iter()
                .map(PathBuf::from)
                .collect(),
            slideshow_interval: Duration::from_secs(config.slideshow_interval_seconds),
            max_fps: config.max_fps,
            load_guard: LoadGuard {
                enabled: config.load_guard.enabled,
                metric: match config.load_guard.metric {
                    Metric::GpuTotal => UsageMetric::GpuTotal,
                    Metric::CpuTotal => UsageMetric::CpuTotal,
                },
                threshold_percent: config.load_guard.threshold_percent,
            },
        })
    }

    pub fn image_folders(&self) -> &[PathBuf] {
        &self.image_folders
    }

    pub fn slideshow_interval(&self) -> Duration {
        self.slideshow_interval
    }

    pub fn max_fps(&self) -> NonZeroU32 {
        self.max_fps
    }

    pub fn load_guard(&self) -> LoadGuard {
        self.load_guard
    }
}

fn has_tag(value: &Value) -> bool {
    match value {
        Value::Tagged(_) => true,
        Value::Sequence(items) => items.iter().any(has_tag),
        Value::Mapping(items) => items
            .iter()
            .any(|(key, value)| has_tag(key) || has_tag(value)),
        _ => false,
    }
}

fn valid_folders(folders: &[String]) -> bool {
    let mut seen = HashSet::new();
    folders.iter().all(|path| {
        is_local_windows_path(path)
            && seen.insert(
                path.split(['\\', '/'])
                    .filter(|component| !component.is_empty())
                    .map(str::to_uppercase)
                    .collect::<Vec<_>>(),
            )
    })
}

/// The last validated settings and their prepared image source. The caller
/// supplies source construction (including the empty-source result) and owns
/// the displayed scene and slideshow clock.
#[derive(Debug)]
pub struct SettingsRuntime<S> {
    settings: WallpaperSettings,
    source: S,
}

impl<S> SettingsRuntime<S> {
    pub fn new(settings: WallpaperSettings, source: S) -> Self {
        Self { settings, source }
    }

    pub fn settings(&self) -> &WallpaperSettings {
        &self.settings
    }

    pub fn source(&self) -> &S {
        &self.source
    }

    /// Prepare one independent replacement source, even when folders are
    /// unchanged. The callback must stage its result without altering the
    /// live source. A successful empty scan can return an empty source.
    pub fn reload_file(
        &mut self,
        path: &Path,
        active_pacers: &mut [FramePacer],
        prepare_source: impl FnOnce(&WallpaperSettings) -> Result<S, AppError>,
    ) -> Result<(), AppError> {
        let yaml = fs::read_to_string(path).map_err(|error| AppError::Filesystem(error.kind()))?;
        let settings = WallpaperSettings::parse(&yaml)?;
        let source = prepare_source(&settings)?;
        for pacer in active_pacers {
            pacer.set_max_fps(settings.max_fps());
        }
        *self = Self { settings, source };
        Ok(())
    }
}
