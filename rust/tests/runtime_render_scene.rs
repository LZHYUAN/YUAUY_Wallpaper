use yuauy_wallpaper::{
    animation::legacy_math::{BitmapGeometry, OldPictureTransform},
    app_state::scene_model::{SceneFrame, SceneImage, SceneLayer},
    image_queue::ImageClaim,
    monitor::MonitorBounds,
    render::scene::{Scene, SceneError, Vertex},
};

const OUTPUT: MonitorBounds = MonitorBounds {
    left: -100,
    top: -50,
    width: 101,
    height: 51,
};

#[derive(Clone, Copy)]
struct Size([u32; 2]);

impl SceneImage for Size {
    fn pixel_size(&self) -> [u32; 2] {
        self.0
    }
}

fn claim(dimensions: [u32; 2]) -> ImageClaim<Size> {
    ImageClaim {
        generation: 1,
        path: "fixture.png".into(),
        image: Size(dimensions),
    }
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
fn maps_moving_tile_framed_photo_and_white_mask_in_submission_order() {
    let tile = claim([40, 10]);
    let photo = claim([43, 41]);
    let scene = Scene::from_frame(
        OUTPUT,
        SceneFrame {
            layers: vec![
                SceneLayer::Tile {
                    image: &tile,
                    rect: [-100.0, -55.0, 20.0, 25.0],
                },
                SceneLayer::Framed {
                    image: &photo,
                    geometry: BitmapGeometry::fit(OUTPUT, photo.image.0).unwrap(),
                    transform: None,
                },
                SceneLayer::White {
                    rect: [-83.5, -57.5, 10.0, 31.0],
                },
            ],
        },
    )
    .unwrap();
    let [tile_quad, border, inner, mask] = scene.quads() else {
        panic!("expected tile, border, photo and mask");
    };
    assert!(std::ptr::eq(tile_quad.image().unwrap(), &tile));
    assert!(border.image().is_none());
    assert!(std::ptr::eq(inner.image().unwrap(), &photo));
    assert!(mask.image().is_none());
    near(pixel(tile_quad.vertices()[0]), [0.0, -5.0]);
    near(tile_quad.vertices()[0].uv, [0.4, 0.0]);
    near(tile_quad.vertices()[5].uv, [0.6, 1.0]);
    near(pixel(border.vertices()[0]), [17.0, -7.0]);
    near(pixel(inner.vertices()[0]), [27.0, 3.0]);
    near(pixel(mask.vertices()[0]), [16.5, -7.5]);
    assert_eq!(mask.vertices()[0].color, [1.0; 4]);
}

#[test]
fn darkening_covers_the_transformed_border_and_photo() {
    let photo = claim([43, 41]);
    let scene = Scene::from_frame(
        OUTPUT,
        SceneFrame {
            layers: vec![SceneLayer::Framed {
                image: &photo,
                geometry: BitmapGeometry::fit(OUTPUT, photo.image.0).unwrap(),
                transform: Some(OldPictureTransform {
                    dx: 4.0,
                    dy: -3.0,
                    rotation_degrees: 90.0,
                    scale: 0.8,
                    black_alpha: 174,
                }),
            }],
        },
    )
    .unwrap();
    let [border, inner, dark] = scene.quads() else {
        panic!("expected border, photo and darkening");
    };
    near(pixel(border.vertices()[0]), [80.0, -4.8]);
    near(pixel(inner.vertices()[0]), [72.0, 3.2]);
    for (border, dark) in border.vertices().iter().zip(dark.vertices()) {
        assert_eq!(border.position, dark.position);
        assert_eq!(dark.color, [0.0, 0.0, 0.0, 174.0 / 255.0]);
    }
    assert!(dark.image().is_none());
}

#[test]
fn rejects_invalid_layers_and_accepts_empty_clear_and_collapsed_masks() {
    let photo = claim([43, 41]);
    for invalid in [
        SceneLayer::Tile {
            image: &photo,
            rect: [f64::NAN, 0.0, 10.0, 10.0],
        },
        SceneLayer::Tile {
            image: &photo,
            rect: [0.0, 0.0, -1.0, 10.0],
        },
        SceneLayer::White {
            rect: [f32::INFINITY, 0.0, 10.0, 10.0],
        },
        SceneLayer::Framed {
            image: &photo,
            geometry: BitmapGeometry::fit(OUTPUT, [1, 1]).unwrap(),
            transform: None,
        },
        SceneLayer::Framed {
            image: &photo,
            geometry: BitmapGeometry::fit(OUTPUT, photo.image.0).unwrap(),
            transform: Some(OldPictureTransform {
                dx: 0.0,
                dy: 0.0,
                rotation_degrees: 0.0,
                scale: f32::NAN,
                black_alpha: 0,
            }),
        },
    ] {
        assert!(matches!(
            Scene::from_frame(
                OUTPUT,
                SceneFrame {
                    layers: vec![invalid]
                }
            ),
            Err(SceneError::InvalidPictureGeometry)
        ));
    }
    let empty = Scene::from_frame(
        OUTPUT,
        SceneFrame::<Size> {
            layers: vec![SceneLayer::White {
                rect: [0.0, 0.0, 0.0, 10.0],
            }],
        },
    )
    .unwrap();
    assert!(empty.quads().is_empty());
}
