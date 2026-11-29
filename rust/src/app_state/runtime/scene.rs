use std::{rc::Rc, time::Duration};

use crate::{
    animation::{
        AnimationTimeline,
        legacy_math::{self, BitmapGeometry, LegacyMotion, OldPictureTransform, Phase},
        startup::{StartupLayer, StartupMonitor},
    },
    image_queue::ImageClaim,
    monitor::MonitorBounds,
};

use super::super::scene_model::{SceneFrame, SceneImage, SceneLayer};

pub(super) type Picture<T> = Rc<ImageClaim<T>>;

#[derive(Clone, Copy)]
pub(super) enum View {
    Main,
    Opening(Duration),
    Static,
    Transition(Duration),
}

pub(super) struct Transition<T> {
    pub incoming: Picture<T>,
    pub motion: LegacyMotion,
}

pub(super) struct Output<T> {
    pub timeline: AnimationTimeline,
    pub refresh_hz: f64,
    pub scene: Scene<T>,
}

impl<T> Output<T> {
    pub fn new(refresh_hz: f64, cap: u32) -> Self {
        Self {
            timeline: AnimationTimeline::new(refresh_hz, cap).unwrap(),
            refresh_hz,
            scene: Scene {
                opening: None,
                current: None,
                background: Vec::new(),
                last: None,
            },
        }
    }

    pub fn reconfigure(&mut self, refresh_hz: f64, cap: u32) {
        self.timeline.reconfigure(refresh_hz, cap).unwrap();
        self.refresh_hz = refresh_hz;
    }
}

pub(super) struct Scene<T> {
    opening: Option<StartupMonitor<Picture<T>>>,
    current: Option<Picture<T>>,
    background: Vec<(Picture<T>, OldPictureTransform)>,
    pub last: Option<View>,
}

impl<T: SceneImage> Scene<T> {
    pub fn opening_duration(&self) -> Option<Duration> {
        self.opening.as_ref().map(StartupMonitor::duration)
    }

    pub fn prepare_opening(&mut self, opening: StartupMonitor<Picture<T>>) {
        self.current = Some(Rc::clone(opening.main_image()));
        self.opening = Some(opening);
    }

    pub fn relayout(&mut self, bounds: MonitorBounds) {
        if let Some(opening) = &mut self.opening {
            opening.relayout(bounds);
        }
    }

    pub fn frame(&self, bounds: MonitorBounds, view: View) -> SceneFrame<'_, T> {
        let mut layers = self.tiles(view);
        for (picture, transform) in &self.background {
            push_framed(&mut layers, bounds, picture, Some(*transform));
        }
        if let Some(current) = &self.current {
            push_framed(&mut layers, bounds, current, None);
        }
        SceneFrame { layers }
    }

    pub fn transition_frame<'a>(
        &'a self,
        bounds: MonitorBounds,
        elapsed: Option<Duration>,
        transition: &'a Transition<T>,
    ) -> SceneFrame<'a, T> {
        let mut layers = self.tiles(View::Static);
        for (picture, transform) in &self.background {
            push_framed(&mut layers, bounds, picture, Some(*transform));
        }
        let old = self.current.as_ref().unwrap_or(&transition.incoming);
        if let Some(elapsed) = elapsed {
            let frame = legacy_math::sample(legacy_math::progress_at(elapsed), transition.motion);
            push_framed(&mut layers, bounds, old, Some(frame.old));
            if matches!(frame.phase, Phase::NewWithWhiteCover | Phase::NewFull) {
                push_framed(&mut layers, bounds, &transition.incoming, None);
            }
            if let Some(bitmap) =
                BitmapGeometry::fit(bounds, transition.incoming.image.pixel_size())
                && let Some(rect) = frame.white_rect(bounds, bitmap)
            {
                layers.push(SceneLayer::White { rect });
            }
        } else {
            push_framed(
                &mut layers,
                bounds,
                old,
                Some(transition.motion.committed()),
            );
            push_framed(&mut layers, bounds, &transition.incoming, None);
        }
        SceneFrame { layers }
    }

    pub fn commit(&mut self, transition: &Transition<T>) {
        let old = self
            .current
            .replace(Rc::clone(&transition.incoming))
            .unwrap_or_else(|| Rc::clone(&transition.incoming));
        self.background.push((old, transition.motion.committed()));
        self.last = Some(View::Static);
    }

    fn tiles(&self, view: View) -> Vec<SceneLayer<'_, T>> {
        let Some(opening) = &self.opening else {
            return Vec::new();
        };
        let elapsed = match view {
            View::Main => return Vec::new(),
            View::Opening(elapsed) => elapsed,
            View::Static | View::Transition(_) => opening.duration(),
        };
        opening
            .layers_at(elapsed)
            .filter_map(|layer| match layer {
                StartupLayer::Background { image, rect } => Some(SceneLayer::Tile { image, rect }),
                StartupLayer::Main { .. } => None,
            })
            .collect()
    }
}

fn push_framed<'a, T: SceneImage>(
    layers: &mut Vec<SceneLayer<'a, T>>,
    bounds: MonitorBounds,
    image: &'a ImageClaim<T>,
    transform: Option<OldPictureTransform>,
) {
    if let Some(geometry) = BitmapGeometry::fit(bounds, image.image.pixel_size()) {
        layers.push(SceneLayer::Framed {
            image,
            geometry,
            transform,
        });
    }
}
