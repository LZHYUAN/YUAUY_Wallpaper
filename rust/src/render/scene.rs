//! Pure back-to-front geometry for one physical output.

use crate::{
    animation::{
        AnimationFrame,
        legacy_math::{BitmapGeometry, LegacyFrame, LegacyMotion, OldPictureTransform, Phase},
        legacy_math::{progress_at, sample},
        startup::StartupLayer,
    },
    monitor::MonitorBounds,
};

const WHITE: [f32; 4] = [1.0; 4];
const FULL_UV: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

pub struct Picture<T> {
    image: T,
    size: [u32; 2],
}

impl<T> Picture<T> {
    pub fn new(image: T, size: [u32; 2]) -> Self {
        Self { image, size }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneError {
    EmptyOutput,
    InvalidPictureGeometry,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub position: [f32; 2],
    pub uv: [f32; 2],
    /// Premultiplied tint for a premultiplied texture.
    pub color: [f32; 4],
}

pub struct Quad<'a, T> {
    image: Option<&'a T>,
    vertices: [Vertex; 6],
}

impl<'a, T> Quad<'a, T> {
    pub fn image(&self) -> Option<&'a T> {
        self.image
    }

    pub fn vertices(&self) -> &[Vertex; 6] {
        &self.vertices
    }
}

pub struct Scene<'a, T> {
    output: MonitorBounds,
    quads: Vec<Quad<'a, T>>,
}

impl<'a, T> Scene<'a, T> {
    pub fn new(output: MonitorBounds) -> Result<Self, SceneError> {
        if output.area() == 0 {
            return Err(SceneError::EmptyOutput);
        }
        Ok(Self {
            output,
            quads: Vec::new(),
        })
    }

    pub fn output(&self) -> MonitorBounds {
        self.output
    }

    pub fn quads(&self) -> &[Quad<'a, T>] {
        &self.quads
    }

    /// Append a centered, opaque white frame with the photo composited inside it.
    pub fn draw_centered(&mut self, picture: &'a Picture<T>) -> Result<(), SceneError> {
        let geometry = self.fit(picture)?;
        self.centered(picture, geometry, self.output.center().into());
        Ok(())
    }

    /// Append a settled old photo to the caller's retained background layers.
    pub fn draw_committed_old(
        &mut self,
        picture: &'a Picture<T>,
        motion: LegacyMotion,
    ) -> Result<(), SceneError> {
        let geometry = self.fit(picture)?;
        self.old(picture, geometry, motion.committed());
        Ok(())
    }

    /// Append a transition over any background layers already in the scene.
    pub fn draw_legacy(
        &mut self,
        old: &'a Picture<T>,
        new: &'a Picture<T>,
        motion: LegacyMotion,
        frame: AnimationFrame,
    ) -> Result<(), SceneError> {
        match frame {
            AnimationFrame::Active { elapsed } => {
                self.draw_legacy_sample(old, new, sample(progress_at(elapsed), motion))
            }
            AnimationFrame::Final => {
                let (old_geometry, new_geometry) = (self.fit(old)?, self.fit(new)?);
                self.old(old, old_geometry, motion.committed());
                self.centered(new, new_geometry, self.output.center().into());
                Ok(())
            }
        }
    }

    pub fn draw_legacy_sample(
        &mut self,
        old: &'a Picture<T>,
        new: &'a Picture<T>,
        frame: LegacyFrame,
    ) -> Result<(), SceneError> {
        let (old_geometry, new_geometry) = (self.fit(old)?, self.fit(new)?);
        self.old(old, old_geometry, frame.old);
        if matches!(frame.phase, Phase::NewWithWhiteCover | Phase::NewFull) {
            self.centered(new, new_geometry, self.output.center().into());
        }
        if let Some(rect) = frame.white_rect(self.output, new_geometry) {
            self.push(rect.map(f64::from), &|p| p, None, FULL_UV, WHITE);
        }
        Ok(())
    }

    /// Consume the startup iterator in its back-to-front order. The main uses
    /// the same fit and frame as the legacy composition. Tiles use centered cover.
    pub fn draw_startup(
        &mut self,
        layers: impl IntoIterator<Item = StartupLayer<'a, Picture<T>>>,
    ) -> Result<(), SceneError> {
        let previous_len = self.quads.len();
        for layer in layers {
            let result = match layer {
                StartupLayer::Background { image, rect } => self.cover(image, rect),
                StartupLayer::Main { image, center } => self.fit(image).map(|geometry| {
                    self.centered(image, geometry, center);
                }),
            };
            if result.is_err() {
                self.quads.truncate(previous_len);
                return result;
            }
        }
        Ok(())
    }

    fn fit(&self, picture: &Picture<T>) -> Result<BitmapGeometry, SceneError> {
        BitmapGeometry::fit(self.output, picture.size).ok_or(SceneError::InvalidPictureGeometry)
    }

    fn cover(&mut self, picture: &'a Picture<T>, rect: [f64; 4]) -> Result<(), SceneError> {
        let [iw, ih] = picture.size.map(f64::from);
        let [x, y, width, height] = rect;
        if iw == 0.0 || ih == 0.0 || width <= 0.0 || height <= 0.0 {
            return Err(SceneError::InvalidPictureGeometry);
        }
        if x + width <= f64::from(self.output.left)
            || y + height <= f64::from(self.output.top)
            || x >= self.output.right() as f64
            || y >= self.output.bottom() as f64
        {
            return Ok(());
        }
        let scale = (width / iw).max(height / ih);
        let u = (1.0 - width / (iw * scale)) * 0.5;
        let v = (1.0 - height / (ih * scale)) * 0.5;
        self.push(
            rect,
            &|p| p,
            Some(&picture.image),
            [u as f32, v as f32, (1.0 - u) as f32, (1.0 - v) as f32],
            WHITE,
        );
        Ok(())
    }

    fn centered(&mut self, picture: &'a Picture<T>, geometry: BitmapGeometry, center: [i64; 2]) {
        let [width, height] = geometry.size();
        let origin = [
            center[0] - i64::from(width / 2),
            center[1] - i64::from(height / 2),
        ];
        self.framed(picture, geometry, &|[x, y]| {
            [origin[0] as f64 + x, origin[1] as f64 + y]
        });
    }

    fn old(&mut self, picture: &'a Picture<T>, geometry: BitmapGeometry, old: OldPictureTransform) {
        let (cx, cy) = self.output.center();
        let center = [cx as f64 + f64::from(old.dx), cy as f64 + f64::from(old.dy)];
        let [width, height] = geometry.size().map(f64::from);
        let scale = f64::from(old.scale);
        let (sin, cos) = f64::from(old.rotation_degrees).to_radians().sin_cos();
        let transform = |[x, y]: [f64; 2]| {
            let x = (x - width / 2.0) * scale;
            let y = (y - height / 2.0) * scale;
            [center[0] + x * cos - y * sin, center[1] + x * sin + y * cos]
        };
        self.framed(picture, geometry, &transform);
        if old.black_alpha != 0 {
            self.push(
                [0.0, 0.0, width, height],
                &transform,
                None,
                FULL_UV,
                [0.0, 0.0, 0.0, f32::from(old.black_alpha) / 255.0],
            );
        }
    }

    fn framed(
        &mut self,
        picture: &'a Picture<T>,
        geometry: BitmapGeometry,
        transform: &impl Fn([f64; 2]) -> [f64; 2],
    ) {
        let [width, height] = geometry.size().map(f64::from);
        self.push([0.0, 0.0, width, height], transform, None, FULL_UV, WHITE);
        self.push(
            geometry.image_rect().map(f64::from),
            transform,
            Some(&picture.image),
            FULL_UV,
            WHITE,
        );
    }

    fn push(
        &mut self,
        [x, y, width, height]: [f64; 4],
        transform: &impl Fn([f64; 2]) -> [f64; 2],
        image: Option<&'a T>,
        [u0, v0, u1, v1]: [f32; 4],
        color: [f32; 4],
    ) {
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        let vertex = |corner, uv| {
            let [x, y] = transform(corner);
            Vertex {
                position: [
                    (2.0 * (x - f64::from(self.output.left)) / f64::from(self.output.width) - 1.0)
                        as f32,
                    (1.0 - 2.0 * (y - f64::from(self.output.top)) / f64::from(self.output.height))
                        as f32,
                ],
                uv,
                color,
            }
        };
        let tl = vertex([x, y], [u0, v0]);
        let tr = vertex([x + width, y], [u1, v0]);
        let bl = vertex([x, y + height], [u0, v1]);
        let br = vertex([x + width, y + height], [u1, v1]);
        // The rasterizer clips intersecting triangles and interpolates their
        // original UVs at the clip boundary.
        self.quads.push(Quad {
            image,
            vertices: [tl, tr, bl, bl, tr, br],
        });
    }
}
