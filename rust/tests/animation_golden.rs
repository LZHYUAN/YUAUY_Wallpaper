use std::time::Duration;

use serde::Deserialize;
use yuauy_wallpaper::{
    animation::legacy_math::{BitmapGeometry, DURATION, LegacyMotion, Phase, progress_at, sample},
    monitor::MonitorBounds,
};

#[derive(Deserialize)]
struct Reference {
    float32_direct_samples: Vec<CurveSample>,
    new_bitmap_geometry_cases: Vec<GeometryCase>,
    normal_loop_time_inputs_f32: Vec<f32>,
}

#[derive(Deserialize)]
struct CurveSample {
    time_input: f32,
    phase: String,
    time_a_approx: f32,
    old_dx_for_x_100_approx: f32,
    old_dy_for_y_minus_50_approx: f32,
    old_rotation_for_degrees_19_approx: f32,
    old_scale_approx: f32,
    old_cover_alpha_trunc: u8,
    white_curve_approx: Option<f32>,
}

#[derive(Deserialize)]
struct GeometryCase {
    monitor: Bounds,
    image: [u32; 2],
    framed_bitmap: [u32; 2],
    draw_bounds: [u32; 4],
    center: [i64; 2],
}

#[derive(Deserialize)]
struct Bounds {
    left: i32,
    top: i32,
    width: u32,
    height: u32,
}

fn reference() -> Reference {
    // JSON is a subset of YAML; use the existing serde parser without a new dependency.
    yaml_serde::from_str(include_str!("fixtures/legacy_reference.json")).unwrap()
}

fn near(actual: f32, expected: f32, tolerance: f32) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} differs from {expected} by more than {tolerance}"
    );
}

#[test]
fn legacy_curves_transforms_and_integer_alpha_match_frozen_vectors() {
    let motion = LegacyMotion {
        x: 100.0,
        y: -50.0,
        rotation: 19,
    };
    for case in reference().float32_direct_samples {
        let frame = sample(case.time_input, motion);
        let phase = match case.phase.as_str() {
            "old_only" => Phase::OldOnly,
            "white_reveal_only" => Phase::WhiteReveal,
            "new_visible_white_cover_slides" => Phase::NewWithWhiteCover,
            "new_full" => Phase::NewFull,
            other => panic!("unknown fixture phase {other}"),
        };
        assert_eq!(frame.phase, phase, "t={}", case.time_input);
        near(frame.time_a, case.time_a_approx, 2e-7);
        near(frame.old.dx, case.old_dx_for_x_100_approx, 2e-5);
        near(frame.old.dy, case.old_dy_for_y_minus_50_approx, 2e-5);
        near(
            frame.old.rotation_degrees,
            case.old_rotation_for_degrees_19_approx,
            4e-6,
        );
        near(frame.old.scale, case.old_scale_approx, 2e-7);
        assert_eq!(frame.old.black_alpha, case.old_cover_alpha_trunc);
        match (frame.white_curve, case.white_curve_approx) {
            (Some(actual), Some(expected)) => near(actual, expected, 2e-7),
            (actual, expected) => assert_eq!(actual, expected),
        }
    }
}

#[test]
fn legacy_sizing_border_and_negative_origin_match_frozen_vectors() {
    for case in reference().new_bitmap_geometry_cases {
        let monitor = MonitorBounds {
            left: case.monitor.left,
            top: case.monitor.top,
            width: case.monitor.width,
            height: case.monitor.height,
        };
        let bitmap = BitmapGeometry::fit(monitor, case.image).unwrap();
        assert_eq!(bitmap.size(), case.framed_bitmap);
        assert_eq!(bitmap.image_rect(), case.draw_bounds);
        assert_eq!(monitor.center(), (case.center[0], case.center[1]));
    }
}

#[test]
fn elapsed_time_keeps_all_historical_binary32_ticks_and_final_wait() {
    let times = reference().normal_loop_time_inputs_f32;
    assert_eq!(DURATION, Duration::from_millis(40 * times.len() as u64));
    for (index, time) in times.into_iter().enumerate() {
        let elapsed = Duration::from_millis(40 * index as u64);
        assert_eq!(progress_at(elapsed), time, "historical tick {index}");
    }
    near(progress_at(Duration::from_millis(20)), 0.015, 1e-8);
    assert_eq!(progress_at(DURATION), 1.0);
}

#[test]
fn white_cover_uses_float_halves_and_new_bitmap_uses_integer_halves() {
    let monitor = MonitorBounds {
        left: -100,
        top: -50,
        width: 101,
        height: 51,
    };
    let bitmap = BitmapGeometry::fit(monitor, [43, 41]).unwrap();
    assert_eq!(bitmap.size(), [67, 65]);
    assert_eq!(bitmap.centered_origin(monitor), [-83, -57]);
    let motion = LegacyMotion::from_draws(monitor, [19, 10], -20).unwrap();
    near(motion.x, -21.4, 2e-6);
    near(motion.y, -10.4, 2e-6);
    assert_eq!(motion.rotation, -20);
    assert!(LegacyMotion::from_draws(monitor, [40, 10], 0).is_none());
    assert!(LegacyMotion::from_draws(monitor, [0, 0], 20).is_none());
    let white = sample(0.5, motion).white_rect(monitor, bitmap).unwrap();
    assert_eq!(white, [-83.5, -57.5, 67.0, 65.0]);
    let white = sample(0.25, motion).white_rect(monitor, bitmap).unwrap();
    assert_eq!(&white[..3], &[-83.5, -57.5, 67.0]);
    near(white[3], 0.24276668, 2e-7);
    assert!(sample(0.75, motion).white_rect(monitor, bitmap).is_none());
}

#[test]
fn the_final_legacy_wait_holds_the_last_sample_before_the_committed_scene() {
    let last = Duration::from_millis(1320);
    assert_eq!(
        progress_at(DURATION - Duration::from_nanos(1)),
        progress_at(last)
    );
    let motion = LegacyMotion {
        x: 100.0,
        y: -50.0,
        rotation: 19,
    };
    let committed = motion.committed();
    assert_eq!(committed.dx, 100.0);
    assert_eq!(committed.dy, -50.0);
    assert_eq!(committed.rotation_degrees, 19.0);
    assert_eq!(committed.scale, 0.8);
    assert_eq!(committed.black_alpha, 174);
}
