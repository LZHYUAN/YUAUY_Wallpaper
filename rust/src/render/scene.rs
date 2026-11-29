//! Logical scene submissions from the app thread to a platform adapter.
use crate::{
    animation::legacy_math::{BitmapGeometry, OldPictureTransform},
    error::AppError,
    image_queue::ImageClaim,
    monitor::{MonitorRecord, SurfaceChange},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindReason {
    Startup,
    ShellRestart,
    DisplayChanged,
}

/// The layers are clipped to the output and drawn in back-to-front order.
/// An empty layer list represents the clear background.
pub struct SceneFrame<'a, T> {
    pub layers: Vec<SceneLayer<'a, T>>,
}

pub enum SceneLayer<'a, T> {
    /// Fill this desktop-space rectangle, cropping the photo as needed.
    Tile {
        image: &'a ImageClaim<T>,
        rect: [f64; 4],
    },
    /// A white-framed photo centered on the output, with the optional legacy
    /// center-relative translation, rotation, scale and black overlay.
    Framed {
        image: &'a ImageClaim<T>,
        geometry: BitmapGeometry,
        transform: Option<OldPictureTransform>,
    },
    White {
        rect: [f32; 4],
    },
}

pub trait SceneSink<T> {
    /// Reconcile owned surfaces with the full topology. On shell restart all
    /// surfaces may need replacement, even when the monitor IDs match.
    fn bind(
        &mut self,
        reason: BindReason,
        monitors: &[MonitorRecord],
        changes: &[SurfaceChange],
    ) -> Result<(), AppError>;

    /// Success means the frame was submitted. Failure leaves it uncommitted.
    fn present(
        &mut self,
        monitor: &MonitorRecord,
        frame: SceneFrame<'_, T>,
    ) -> Result<(), AppError>;

    fn shutdown(&mut self);
}

/// Pixel dimensions used by the exact legacy framed-bitmap geometry.
pub trait SceneImage {
    fn pixel_size(&self) -> [u32; 2];
}

impl SceneImage for super::image_decode::DecodedImage {
    fn pixel_size(&self) -> [u32; 2] {
        [self.width, self.height]
    }
}
