//! Image availability on the normal slideshow timer. The app lifecycle
//! reducer still owns pause/resume, native shell commands and shutdown.
use std::{num::NonZeroU64, path::PathBuf, time::Duration};

use crate::{
    image_queue::ImageQueue,
    platform::{FileCatalog, MonotonicClock, RandomIndex},
    render::image_decode::ImageDecoder,
    scheduler::{ImageAvailability, Scheduler, SchedulerSettings},
};

use super::queue_source::QueueSource;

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

/// Compatibility adapter for standalone image recovery callers. The shared
/// app uses its existing Scheduler and MonitorScenes directly.
pub struct NoImagesRecovery<S> {
    scheduler: Scheduler,
    status: ImageSourceStatus,
    scene: Option<S>,
}

impl<S> NoImagesRecovery<S> {
    pub fn new(interval_seconds: NonZeroU64) -> Self {
        Self {
            scheduler: Scheduler::new(recovery_settings(interval_seconds)),
            status: ImageSourceStatus::Ready,
            scene: None,
        }
    }

    pub fn status(&self) -> ImageSourceStatus {
        self.status
    }

    pub fn retry_at(&self) -> Option<Duration> {
        self.scheduler.next_deadline()
    }

    /// Record only a scene successfully presented by the compositor.
    pub fn record_scene(&mut self, scene: S) {
        self.scene = Some(scene);
    }

    pub fn scene(&self) -> Option<&S> {
        self.scene.as_ref()
    }

    pub fn enter_empty(&mut self, now: Duration) -> ImageSourceEvent {
        self.scheduler
            .enter_idle(&At(now), ImageAvailability::Empty);
        self.status = ImageSourceStatus::NoImages;
        ImageSourceEvent::NoImages
    }

    pub fn due<C: FileCatalog, D: ImageDecoder, R: RandomIndex>(
        &mut self,
        now: Duration,
        queue: &mut ImageQueue<C, D, R>,
    ) -> Option<ImageSourceEvent> {
        let availability = self.scheduler.retry_empty(
            &At(now),
            &mut QueueSource {
                queue,
                reload_folders: None,
            },
        )?;
        Some(self.finish_probe(now, availability))
    }

    pub fn reload<C: FileCatalog, D: ImageDecoder, R: RandomIndex>(
        &mut self,
        now: Duration,
        interval_seconds: NonZeroU64,
        folders: Vec<PathBuf>,
        queue: &mut ImageQueue<C, D, R>,
    ) -> ImageSourceEvent {
        let availability = self.scheduler.reload(
            recovery_settings(interval_seconds),
            &At(now),
            &mut QueueSource {
                queue,
                reload_folders: Some(folders),
            },
        );
        self.finish_probe(now, availability)
    }

    fn finish_probe(&mut self, now: Duration, availability: ImageAvailability) -> ImageSourceEvent {
        if availability == ImageAvailability::Empty {
            return self.enter_empty(now);
        }
        self.status = ImageSourceStatus::Ready;
        self.scheduler.suspend();
        if self.scene.is_some() {
            ImageSourceEvent::ResumeIdle
        } else {
            ImageSourceEvent::StartStartup
        }
    }
}

fn recovery_settings(interval: NonZeroU64) -> SchedulerSettings {
    SchedulerSettings::new(Duration::from_secs(interval.get()), None).unwrap()
}

struct At(Duration);

impl MonotonicClock for At {
    fn elapsed(&self) -> Duration {
        self.0
    }
}
