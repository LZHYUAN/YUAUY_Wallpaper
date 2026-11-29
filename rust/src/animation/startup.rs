//! Seeded startup choreography using a caller-owned global image claim.
use std::{num::NonZeroUsize, time::Duration};

use crate::{
    monitor::{MonitorBounds, MonitorId, MonitorTopology},
    pacing::normalized_progress,
    platform::{RandomIndex, SeededRandom},
};

const BACKGROUND_COUNT: usize = 10;
const MAIN_LEAD: Duration = Duration::from_millis(80);
const SLIDE_DURATION: Duration = Duration::from_millis(420);
const MIN_GAP_MS: u64 = 16;
const GAP_VARIANTS: NonZeroUsize = NonZeroUsize::new(29).unwrap();
const JITTER_VARIANTS: NonZeroUsize = NonZeroUsize::new(101).unwrap();

#[derive(Debug, Clone, PartialEq)]
pub struct StartupComposition<T> {
    monitors: Vec<StartupMonitor<T>>,
}

impl<T> StartupComposition<T> {
    /// Claim all monitors' mains first, then up to ten backgrounds per monitor.
    /// The caller owns cycle boundaries and validation. A missing claim ends
    /// preparation immediately, keeping any usable layers already claimed.
    pub fn claim(
        topology: &MonitorTopology,
        seed: u64,
        mut claim: impl FnMut() -> Option<T>,
    ) -> Self {
        let mut monitors = Vec::with_capacity(topology.records().len());
        for record in topology.records() {
            let Some(main) = claim() else {
                return Self { monitors };
            };
            monitors.push(StartupMonitor {
                id: record.id.clone(),
                bounds: record.bounds,
                main,
                slides: Vec::new(),
            });
        }

        let mut rng = SeededRandom::from_seed(seed);
        for monitor in &mut monitors {
            let mut delay = MAIN_LEAD;
            for index in 0..BACKGROUND_COUNT {
                let Some(image) = claim() else {
                    return Self { monitors };
                };
                delay += Duration::from_millis(MIN_GAP_MS + rng.index(GAP_VARIANTS) as u64);
                let jitter = rng.index(JITTER_VARIANTS) as f64 / 100.0 - 0.5;
                let (destination, entry_offset) = placement(monitor.bounds, index, jitter);
                monitor.slides.push(StartupSlide {
                    image,
                    delay,
                    destination,
                    entry_offset,
                    jitter,
                });
            }
        }
        Self { monitors }
    }

    pub fn monitors(&self) -> &[StartupMonitor<T>] {
        &self.monitors
    }

    pub(crate) fn into_monitors(self) -> Vec<StartupMonitor<T>> {
        self.monitors
    }

    pub fn duration(&self) -> Duration {
        self.monitors
            .iter()
            .map(StartupMonitor::duration)
            .max()
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct StartupMonitor<T> {
    id: MonitorId,
    bounds: MonitorBounds,
    main: T,
    slides: Vec<StartupSlide<T>>,
}

impl<T> StartupMonitor<T> {
    pub fn id(&self) -> &MonitorId {
        &self.id
    }

    pub(crate) fn main_image(&self) -> &T {
        &self.main
    }

    pub(crate) fn relayout(&mut self, bounds: MonitorBounds) {
        self.bounds = bounds;
        for (index, slide) in self.slides.iter_mut().enumerate() {
            (slide.destination, slide.entry_offset) = placement(bounds, index, slide.jitter);
        }
    }

    pub fn slides(&self) -> &[StartupSlide<T>] {
        &self.slides
    }

    pub fn duration(&self) -> Duration {
        self.slides.last().map_or(Duration::ZERO, StartupSlide::end)
    }

    /// Present every monitor's main layer before starting the shared slide clock.
    pub fn main_layer(&self) -> StartupLayer<'_, T> {
        let (cx, cy) = self.bounds.center();
        StartupLayer::Main {
            image: &self.main,
            center: [cx, cy],
        }
    }

    /// Back-to-front order with the main image always last. Elapsed time is
    /// measured from the end of the initial main-only presentation step.
    pub fn layers_at(&self, elapsed: Duration) -> impl Iterator<Item = StartupLayer<'_, T>> {
        self.slides
            .iter()
            .filter_map(move |slide| {
                slide.rect_at(elapsed).map(|rect| StartupLayer::Background {
                    image: &slide.image,
                    rect,
                })
            })
            .chain(std::iter::once(self.main_layer()))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum StartupLayer<'a, T> {
    /// Cover the specified tile with the image, cropping as needed.
    Background {
        image: &'a T,
        rect: [f64; 4],
    },
    Main {
        image: &'a T,
        center: [i64; 2],
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct StartupSlide<T> {
    pub image: T,
    pub delay: Duration,
    /// Desktop-space [left, top, width, height].
    pub destination: [f64; 4],
    entry_offset: [f64; 2],
    jitter: f64,
}

impl<T> StartupSlide<T> {
    pub fn end(&self) -> Duration {
        self.delay + SLIDE_DURATION
    }

    pub fn rect_at(&self, elapsed: Duration) -> Option<[f64; 4]> {
        let progress = normalized_progress(elapsed.checked_sub(self.delay)?, SLIDE_DURATION);
        let remaining = (1.0 - progress).powi(3);
        let [left, top, width, height] = self.destination;
        let [dx, dy] = self.entry_offset;
        Some([left + dx * remaining, top + dy * remaining, width, height])
    }
}

fn placement(bounds: MonitorBounds, index: usize, jitter: f64) -> ([f64; 4], [f64; 2]) {
    let landscape = bounds.width >= bounds.height;
    let [columns, rows] = if landscape { [5, 2] } else { [2, 5] };
    let (column, row) = (index % columns, index / columns);
    let tile_edge = |index: usize, count: usize, span: u32| {
        let edge = f64::from(span) * index as f64 / count as f64;
        // Align tiles to pixels when every tile can occupy at least one pixel.
        if span as usize >= count {
            edge.floor()
        } else {
            edge
        }
    };
    let x = tile_edge(column, columns, bounds.width);
    let y = tile_edge(row, rows, bounds.height);
    let width = tile_edge(column + 1, columns, bounds.width) - x;
    let height = tile_edge(row + 1, rows, bounds.height) - y;
    let offset = if landscape {
        let dy = if row == 0 {
            -y - height - 1.0
        } else {
            f64::from(bounds.height) - y + 1.0
        };
        [width * jitter, dy]
    } else {
        let dx = if column == 0 {
            -x - width - 1.0
        } else {
            f64::from(bounds.width) - x + 1.0
        };
        [dx, height * jitter]
    };
    (
        [
            f64::from(bounds.left) + x,
            f64::from(bounds.top) + y,
            width,
            height,
        ],
        offset,
    )
}
