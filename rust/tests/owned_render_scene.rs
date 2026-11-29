use std::time::Duration;

use serde::Deserialize;
use yuauy_wallpaper::{
    animation::{
        AnimationFrame,
        legacy_math::{DURATION, LegacyMotion, sample},
        startup::StartupComposition,
    },
    monitor::{MonitorBounds, MonitorId, MonitorRecord, MonitorTopology},
    render::scene::{Picture, Scene, Vertex},
};

const OUTPUT: MonitorBounds = MonitorBounds {
    left: -100,
    top: -50,
    width: 101,
    height: 51,
};
#[derive(Deserialize)]
struct Golden {
    float32_direct_samples: Vec<Sample>,
}

#[derive(Deserialize)]
struct Sample {
    time_input: f32,
    phase: String,
    old_cover_alpha_trunc: u8,
}

fn pixel(vertex: Vertex) -> [f32; 2] {
    [
        (vertex.position[0] + 1.0) * OUTPUT.width as f32 / 2.0,
        (1.0 - vertex.position[1]) * OUTPUT.height as f32 / 2.0,
    ]
}

fn near(actual: [f32; 2], expected: [f32; 2]) {
    for (actual, expected) in actual.into_iter().zip(expected) {
        assert!((actual - expected).abs() < 0.0001, "{actual} != {expected}");
    }
}

#[test]
fn golden_phases_order_framed_textures_and_white_mask() {
    let reference: Golden =
        yaml_serde::from_str(include_str!("fixtures/legacy_reference.json")).unwrap();
    let old = Picture::new("old", [43, 41]);
    let new = Picture::new("new", [43, 41]);
    let motion = LegacyMotion::from_draws(OUTPUT, [21, 11], 19).unwrap();
    for golden in reference.float32_direct_samples {
        let mut scene = Scene::new(OUTPUT).unwrap();
        scene
            .draw_legacy_sample(&old, &new, sample(golden.time_input, motion))
            .unwrap();
        let quads = scene.quads();
        let expected = match golden.phase.as_str() {
            "old_only" => vec![None, Some(&"old"), None],
            "white_reveal_only" => vec![None, Some(&"old"), None, None],
            "new_visible_white_cover_slides" => {
                vec![None, Some(&"old"), None, None, Some(&"new"), None]
            }
            "new_full" => vec![None, Some(&"old"), None, None, Some(&"new")],
            phase => panic!("unknown phase {phase}"),
        };
        assert_eq!(
            quads.iter().map(|quad| quad.image()).collect::<Vec<_>>(),
            expected
        );
        assert_eq!(
            quads[2].vertices()[0].color,
            [
                0.0,
                0.0,
                0.0,
                f32::from(golden.old_cover_alpha_trunc) / 255.0
            ]
        );
        if golden.time_input == 0.5 {
            near(pixel(quads[3].vertices()[0]), [17.0, -7.0]);
            near(pixel(quads[4].vertices()[0]), [27.0, 3.0]);
            near(pixel(quads[5].vertices()[0]), [16.5, -7.5]);
            assert_eq!(quads[5].vertices()[0].color, [1.0; 4]);
        }
    }
}

#[test]
fn committed_rotation_scale_and_center_match_pixel_geometry() {
    let old = Picture::new("old", [43, 41]);
    let new = Picture::new("new", [43, 41]);
    let motion = LegacyMotion {
        x: 4.0,
        y: -3.0,
        rotation: 19,
    };
    let mut final_scene = Scene::new(OUTPUT).unwrap();
    final_scene
        .draw_legacy(&old, &new, motion, AnimationFrame::Final)
        .unwrap();
    let quads = final_scene.quads();
    assert_eq!(quads.len(), 5);
    let vertices = quads[0].vertices();
    let (sin, cos) = 19.0_f32.to_radians().sin_cos();
    near(
        pixel(vertices[0]),
        [
            54.0 - 26.8 * cos + 26.0 * sin,
            22.0 - 26.8 * sin - 26.0 * cos,
        ],
    );
    near(
        pixel(vertices[5]),
        [
            54.0 + 26.8 * cos - 26.0 * sin,
            22.0 + 26.8 * sin + 26.0 * cos,
        ],
    );
    assert_eq!(quads[2].vertices()[0].color[3], 174.0 / 255.0);
    assert_eq!(quads[4].image(), Some(&"new"));

    let mut last_sample = Scene::new(OUTPUT).unwrap();
    last_sample
        .draw_legacy(
            &old,
            &new,
            motion,
            AnimationFrame::Active {
                elapsed: DURATION - Duration::from_nanos(1),
            },
        )
        .unwrap();
    assert_ne!(last_sample.quads()[0].vertices(), vertices);
}

#[test]
fn startup_orders_visible_tiles_behind_main_and_crops_in_both_axes() {
    let topology = MonitorTopology::new(vec![MonitorRecord::new(
        MonitorId::new("output").unwrap(),
        OUTPUT,
    )])
    .unwrap();
    let mut claims = [
        Picture::new("main", [43, 41]),
        Picture::new("wide", [40, 10]),
        Picture::new("tall", [10, 40]),
    ]
    .into_iter();
    let opening = StartupComposition::claim(&topology, 0, || claims.next());
    let monitor = &opening.monitors()[0];

    for elapsed in [Duration::ZERO, monitor.slides()[0].delay] {
        let mut scene = Scene::new(OUTPUT).unwrap();
        scene.draw_startup(monitor.layers_at(elapsed)).unwrap();
        assert_eq!(scene.quads().len(), 2);
        assert_eq!(scene.quads()[1].image(), Some(&"main"));
    }

    let mut scene = Scene::new(OUTPUT).unwrap();
    scene
        .draw_startup(monitor.layers_at(opening.duration()))
        .unwrap();
    let quads = scene.quads();
    assert_eq!(
        quads.iter().map(|quad| quad.image()).collect::<Vec<_>>(),
        [Some(&"wide"), Some(&"tall"), None, Some(&"main")]
    );
    let wide = quads[0].vertices();
    near(pixel(wide[0]), [0.0, 0.0]);
    near(pixel(wide[5]), [20.0, 25.0]);
    near(wide[0].uv, [0.4, 0.0]);
    near(wide[5].uv, [0.6, 1.0]);
    let tall = quads[1].vertices();
    near(tall[0].uv, [0.0, 0.34375]);
    near(tall[5].uv, [1.0, 0.65625]);

    // Keep UVs attached to the original tile as it moves across the clip edge.
    let elapsed = monitor.slides()[0].delay + Duration::from_millis(40);
    let mut moving = Scene::new(OUTPUT).unwrap();
    moving.draw_startup(monitor.layers_at(elapsed)).unwrap();
    let moving_wide = moving.quads()[0].vertices();
    assert!(moving_wide[0].position[1] > 1.0);
    assert!(moving_wide[5].position[1] < 1.0);
    near(moving_wide[0].uv, wide[0].uv);
    near(moving_wide[5].uv, wide[5].uv);
}

#[test]
fn rejects_wrong_sizes_before_adding_legacy_layers() {
    assert!(Scene::<()>::new(MonitorBounds { width: 0, ..OUTPUT }).is_err());
    let mut scene = Scene::new(OUTPUT).unwrap();
    let valid = Picture::new((), [43, 41]);
    let invalid = Picture::new((), [0, 41]);
    assert!(
        scene
            .draw_legacy(
                &valid,
                &invalid,
                LegacyMotion::from_draws(OUTPUT, [21, 11], 19).unwrap(),
                AnimationFrame::Final
            )
            .is_err()
    );
    assert!(scene.quads().is_empty());
}
