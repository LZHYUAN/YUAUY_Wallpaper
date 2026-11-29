//! Normal transition from the common Form1/Program core at C# commit ec1af8f8.
use std::{f32::consts::PI, time::Duration};

use crate::monitor::MonitorBounds;

const FRAME_MS: u64 = 40;
const PROGRESS_STEP: f32 = 0.03;
const OLD_SHRINK: f32 = 0.2;
const BORDER: u32 = 10;

// Each historical iteration draws, then waits 40 ms, including the last.
const TICKS: [f32; 35] = {
    let mut ticks = [0.0; 35];
    let mut index = 1;
    while index < ticks.len() {
        ticks[index] = ticks[index - 1] + PROGRESS_STEP;
        index += 1;
    }
    ticks
};
const LAST_TICK: usize = TICKS.len() - 2;
const _: () = assert!(TICKS[LAST_TICK] <= 1.0 && TICKS[LAST_TICK + 1] > 1.0);
pub const DURATION: Duration = Duration::from_millis(FRAME_MS * (TICKS.len() - 1) as u64);

/// Interpolate between the original binary32 time samples using elapsed time.
/// The final static composition replaces the animation after the last wait.
pub fn progress_at(elapsed: Duration) -> f32 {
    if elapsed >= DURATION {
        return 1.0;
    }
    let frame_ns = u128::from(FRAME_MS) * 1_000_000;
    let elapsed_ns = elapsed.as_nanos();
    let index = (elapsed_ns / frame_ns) as usize;
    if index == LAST_TICK {
        return TICKS[LAST_TICK];
    }
    let fraction = (elapsed_ns % frame_ns) as f32 / frame_ns as f32;
    TICKS[index] + (TICKS[index + 1] - TICKS[index]) * fraction
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BitmapGeometry {
    inner: [u32; 2],
}

impl BitmapGeometry {
    /// Reproduce the float aspect subtraction, double scale and integer
    /// truncation of the legacy framed bitmap. Dimensions are physical pixels.
    pub fn fit(monitor: MonitorBounds, [width, height]: [u32; 2]) -> Option<Self> {
        if width == 0 || height == 0 || monitor.area() == 0 {
            return None;
        }
        let image_aspect = width as f32 / height as f32;
        let screen_aspect = monitor.width as f32 / monitor.height as f32;
        let scale = f64::from((image_aspect - screen_aspect).abs()) * 0.1 + 0.8;
        let (width, height) = (f64::from(width), f64::from(height));
        let (inner_width, inner_height) = if image_aspect > screen_aspect {
            let span = f64::from(monitor.width) * scale;
            (span, span / width * height)
        } else {
            let span = f64::from(monitor.height) * scale;
            (span / height * width, span)
        };
        let max_inner = f64::from(i32::MAX - 2 * BORDER as i32);
        if inner_width.trunc() > max_inner || inner_height.trunc() > max_inner {
            return None;
        }
        Some(Self {
            inner: [inner_width as u32, inner_height as u32],
        })
    }

    pub fn size(self) -> [u32; 2] {
        self.inner.map(|axis| axis + 2 * BORDER)
    }

    pub fn image_rect(self) -> [u32; 4] {
        [BORDER, BORDER, self.inner[0], self.inner[1]]
    }

    pub fn centered_origin(self, monitor: MonitorBounds) -> [i64; 2] {
        let (cx, cy) = monitor.center();
        let [width, height] = self.size();
        [cx - i64::from(width / 2), cy - i64::from(height / 2)]
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LegacyMotion {
    pub x: f32,
    pub y: f32,
    pub rotation: i32,
}

impl LegacyMotion {
    /// Exclusive upper bounds for the legacy integer X/Y random draws.
    pub fn offset_draw_limits(monitor: MonitorBounds) -> [u32; 2] {
        [monitor.width, monitor.height].map(|size| (f64::from(size) * 0.4) as u32)
    }

    /// Translate the caller's raw integer draws, preserving the half-range
    /// test in double and the subtraction in single precision.
    pub fn from_draws(monitor: MonitorBounds, draws: [u32; 2], rotation: i32) -> Option<Self> {
        let [max_x, max_y] = Self::offset_draw_limits(monitor);
        if !(0..max_x.max(1)).contains(&draws[0])
            || !(0..max_y.max(1)).contains(&draws[1])
            || !(-20..20).contains(&rotation)
        {
            return None;
        }
        let offset = |draw: u32, size: u32| {
            let mut offset = draw as f32;
            if f64::from(offset) < f64::from(size) * 0.2 {
                offset -= size as f32 * 0.4;
            }
            offset
        };
        let x = offset(draws[0], monitor.width);
        let y = offset(draws[1], monitor.height);
        Some(Self { x, y, rotation })
    }

    /// The transform baked into the base scene after the last animated frame.
    pub fn committed(self) -> OldPictureTransform {
        OldPictureTransform {
            dx: self.x,
            dy: self.y,
            rotation_degrees: self.rotation as f32,
            scale: 1.0 - OLD_SHRINK,
            black_alpha: sample(TICKS[LAST_TICK], self).old.black_alpha,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    OldOnly,
    WhiteReveal,
    NewWithWhiteCover,
    NewFull,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OldPictureTransform {
    pub dx: f32,
    pub dy: f32,
    pub rotation_degrees: f32,
    pub scale: f32,
    pub black_alpha: u8,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LegacyFrame {
    pub time_a: f32,
    pub old: OldPictureTransform,
    pub phase: Phase,
    pub white_curve: Option<f32>,
}

impl LegacyFrame {
    /// White mask in desktop coordinates, as [left, top, width, height].
    pub fn white_rect(self, monitor: MonitorBounds, bitmap: BitmapGeometry) -> Option<[f32; 4]> {
        let t = self.white_curve?;
        let (cx, cy) = monitor.center();
        let [width, height] = bitmap.size().map(|axis| axis as f32);
        let left = cx as f32 - width / 2.0;
        match self.phase {
            Phase::WhiteReveal => Some([left, cy as f32 - height / 2.0, width, height * t]),
            Phase::NewWithWhiteCover => Some([
                left,
                cy as f32 + height * (t - 0.5),
                width,
                height * (1.0 - t),
            ]),
            Phase::OldOnly | Phase::NewFull => None,
        }
    }
}

/// Evaluate the original binary32 curves for a time in [0, 1].
pub fn sample(time: f32, motion: LegacyMotion) -> LegacyFrame {
    let time_a = 1.0 - 1.2 / (time * 3.0 * PI + 0.65).cosh();
    let old = OldPictureTransform {
        dx: motion.x * time_a,
        dy: motion.y * time_a,
        rotation_degrees: motion.rotation as f32 * time_a,
        scale: 1.0 - OLD_SHRINK * time_a,
        black_alpha: (time_a * 175.0) as u8,
    };
    let (phase, white_curve) = if time >= 0.75 {
        (Phase::NewFull, None)
    } else if time >= 0.5 {
        let time_b = time * 4.0 - 2.0;
        (
            Phase::NewWithWhiteCover,
            Some(1.0 - 1.0 / (time_b * 2.0 * PI).cosh()),
        )
    } else if time >= 0.25 {
        let time_b = time * 4.0 - 1.0;
        (
            Phase::WhiteReveal,
            Some(1.0 / ((time_b - 1.0) * 2.0 * PI).cosh()),
        )
    } else {
        (Phase::OldOnly, None)
    };
    LegacyFrame {
        time_a,
        old,
        phase,
        white_curve,
    }
}
