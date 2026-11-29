//! Image availability on the normal slideshow timer. The app lifecycle
//! reducer still owns pause/resume, native shell commands and shutdown.
use std::{num::NonZeroU64, path::PathBuf, time::Duration};

use crate::{
    error::AppError,
    image_queue::ImageQueue,
    platform::{FileCatalog, RandomIndex},
    render::image_decode::ImageDecoder,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageSourceStatus {
    Ready,
    NoImages,
}
impl ImageSourceStatus {
    pub fn tray_tooltip(self) -> &'static str {
        match self {
            Self::Ready => "YUAUY Wallpaper — 執行中",
            Self::NoImages => "YUAUY Wallpaper — 沒有圖片",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageSourceEvent {
    NoImages,
    /// First scene can now be composed using the prepared queue entry.
    StartStartup,
    /// Keep the last scene and resume normal scheduling with a full interval.
    ResumeIdle,
}

pub struct NoImagesRecovery<S> {
    interval_seconds: NonZeroU64,
    status: ImageSourceStatus,
    retry_at: Option<Duration>,
    scene: Option<S>,
}

impl<S> NoImagesRecovery<S> {
    pub fn new(interval_seconds: NonZeroU64) -> Self {
        Self {
            interval_seconds,
            status: ImageSourceStatus::Ready,
            retry_at: None,
            scene: None,
        }
    }

    pub fn status(&self) -> ImageSourceStatus {
        self.status
    }

    pub fn retry_at(&self) -> Option<Duration> {
        self.retry_at
    }

    /// Record only a scene successfully presented by the compositor.
    pub fn record_scene(&mut self, scene: S) {
        self.scene = Some(scene);
    }

    pub fn scene(&self) -> Option<&S> {
        self.scene.as_ref()
    }

    /// Call after the shared queue reports NoImages during startup or normal
    /// playback, or to rearm the full interval when resuming an empty source.
    pub fn enter_empty(&mut self, now: Duration) -> ImageSourceEvent {
        self.status = ImageSourceStatus::NoImages;
        self.retry_at = now.checked_add(Duration::from_secs(self.interval_seconds.get()));
        ImageSourceEvent::NoImages
    }

    /// Route running empty-source ticks here before normal load scheduling.
    /// A late tick performs one scan and starts a full interval from now.
    pub fn due<C: FileCatalog, D: ImageDecoder, R: RandomIndex>(
        &mut self,
        now: Duration,
        queue: &mut ImageQueue<C, D, R>,
    ) -> Option<ImageSourceEvent> {
        if now < self.retry_at? {
            return None;
        }
        Some(self.finish_probe(now, queue.retry_empty()))
    }

    /// Apply validated image settings immediately, including while paused.
    /// The lifecycle caller decides when to act on the returned event.
    pub fn reload<C: FileCatalog, D: ImageDecoder, R: RandomIndex>(
        &mut self,
        now: Duration,
        interval_seconds: NonZeroU64,
        folders: Vec<PathBuf>,
        queue: &mut ImageQueue<C, D, R>,
    ) -> ImageSourceEvent {
        self.interval_seconds = interval_seconds;
        self.finish_probe(now, queue.reload(folders))
    }

    fn finish_probe(&mut self, now: Duration, result: Result<(), AppError>) -> ImageSourceEvent {
        if result.is_err() {
            return self.enter_empty(now);
        }
        self.status = ImageSourceStatus::Ready;
        self.retry_at = None;
        if self.scene.is_some() {
            ImageSourceEvent::ResumeIdle
        } else {
            ImageSourceEvent::StartStartup
        }
    }
}
