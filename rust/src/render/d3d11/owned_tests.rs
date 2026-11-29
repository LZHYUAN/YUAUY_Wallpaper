use std::{path::Path, thread};

use crate::{
    animation::{
        legacy_math::{LegacyMotion, sample},
        startup::StartupComposition,
    },
    monitor::{MonitorBounds, MonitorId, MonitorRecord, MonitorTopology},
    render::image_decode::{ImageDecoder, ImageFormat, WicDecoder},
};

use super::*;

const OUTPUT: MonitorBounds = MonitorBounds {
    left: -100,
    top: -80,
    width: 100,
    height: 80,
};

#[test]
#[ignore = "requires native Windows D3D11/WARP on an application-owned hidden surface"]
fn owned_renderer_warp() {
    exercise(RenderBackend::Warp);
}

#[test]
#[ignore = "requires a native Windows hardware device on an application-owned hidden surface"]
fn owned_renderer_hardware() {
    exercise(RenderBackend::Hardware);
}

fn exercise(backend: RenderBackend) {
    let size = [OUTPUT.width, OUTPUT.height];
    let mut renderer = OwnedRenderer::hidden_with_cap(size, backend, 240.0, 60).unwrap();
    assert_eq!(renderer.backend(), backend);
    assert_eq!(
        renderer.present_if_due(|_| panic!("idle draw")).unwrap(),
        None
    );

    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/us5/color.jpg");
    let jpeg = WicDecoder::new().unwrap().decode(&fixture).unwrap();
    let jpeg = renderer.upload(&jpeg).unwrap();
    let mut scene = Scene::new(OUTPUT).unwrap();
    scene.draw_centered(&jpeg).unwrap();
    renderer.draw(&scene).unwrap();
    near(read_pixel(&renderer, [50, 40]), [210, 40, 80, 255], 5);

    let upload = |width, height, rgba| {
        renderer
            .upload(&DecodedImage {
                format: ImageFormat::Png,
                width,
                height,
                stride: width * 4,
                rgba,
            })
            .unwrap()
    };

    let old = upload(1, 1, vec![255, 0, 0, 128]);
    let new = upload(1, 1, vec![0, 255, 0, 255]);
    let motion = LegacyMotion {
        x: -20.0,
        y: 0.0,
        rotation: 0,
    };
    let mut masked = Scene::new(OUTPUT).unwrap();
    masked
        .draw_legacy_sample(&old, &new, sample(0.5, motion))
        .unwrap();
    renderer.draw(&masked).unwrap();
    near(read_pixel(&renderer, [50, 40]), [255; 4], 0);

    let mut final_scene = Scene::new(OUTPUT).unwrap();
    final_scene
        .draw_legacy(&old, &new, motion, AnimationFrame::Final)
        .unwrap();
    renderer.draw(&final_scene).unwrap();
    near(read_pixel(&renderer, [50, 40]), [0, 255, 0, 255], 0);
    near(read_pixel(&renderer, [2, 40]), [81, 81, 81, 255], 1);
    near(read_pixel(&renderer, [5, 40]), [81, 40, 40, 255], 1);

    let main = renderer
        .upload(&DecodedImage {
            format: ImageFormat::Png,
            width: 1,
            height: 1,
            stride: 4,
            rgba: vec![255, 0, 0, 128],
        })
        .unwrap();
    let stripe_row = (0..8)
        .flat_map(|column| {
            if (3..=4).contains(&column) {
                [0, 255, 0, 255]
            } else {
                [0, 0, 255, 255]
            }
        })
        .collect::<Vec<_>>();
    let tile = renderer
        .upload(&DecodedImage {
            format: ImageFormat::Png,
            width: 8,
            height: 4,
            stride: 32,
            rgba: stripe_row.repeat(4),
        })
        .unwrap();
    let topology = MonitorTopology::new(vec![MonitorRecord::new(
        MonitorId::new("owned").unwrap(),
        OUTPUT,
    )])
    .unwrap();
    let mut claims = [main, tile].into_iter();
    let opening = StartupComposition::claim(&topology, 0, || claims.next());
    let monitor = &opening.monitors()[0];

    let mut main_scene = Scene::new(OUTPUT).unwrap();
    main_scene.draw_startup([monitor.main_layer()]).unwrap();
    renderer.draw(&main_scene).unwrap();
    near(read_pixel(&renderer, [5, 10]), [0, 0, 0, 255], 0);
    near(read_pixel(&renderer, [8, 10]), [255; 4], 0);
    near(read_pixel(&renderer, [18, 10]), [255, 127, 127, 255], 1);

    let submitted_after = Instant::now();
    assert!(renderer.schedule(submitted_after, Duration::ZERO));
    let main_status = renderer
        .present_if_due(|_| Ok(main_scene))
        .unwrap()
        .unwrap();
    assert_eq!(renderer.next_deadline(), None);
    let start = Instant::now();
    // Skip redundant main-only draws during the startup lead. Keep the
    // choreography's elapsed clock relative to the main presentation.
    let lead = monitor.slides()[0].delay;
    assert!(renderer.schedule(start + lead, opening.duration() - lead));
    assert_eq!(renderer.next_deadline(), Some(start + lead));
    while let Some(deadline) = renderer.next_deadline() {
        thread::sleep(deadline.saturating_duration_since(Instant::now()));
        let before_present = Instant::now();
        let presented = renderer
            .present_if_due(|frame| {
                let mut scene = Scene::new(OUTPUT)?;
                let elapsed = match frame {
                    AnimationFrame::Active { elapsed } => elapsed + lead,
                    AnimationFrame::Final => opening.duration(),
                };
                scene.draw_startup(monitor.layers_at(elapsed))?;
                Ok(scene)
            })
            .unwrap();
        if let (Some(_), Some(next)) = (presented, renderer.next_deadline()) {
            assert!(next >= before_present + Duration::from_nanos(16_666_667));
        }
    }
    assert_eq!(
        renderer.present_if_due(|_| panic!("idle draw")).unwrap(),
        None
    );

    // Flip discard leaves the back buffer undefined after Present. Rebuild
    // the settled scene for readback and inspect pixels before presenting.
    let mut settled = Scene::new(OUTPUT).unwrap();
    settled
        .draw_startup(monitor.layers_at(opening.duration()))
        .unwrap();
    renderer.draw(&settled).unwrap();
    near(read_pixel(&renderer, [5, 10]), [0, 255, 0, 255], 0);
    near(read_pixel(&renderer, [8, 10]), [255; 4], 0);
    near(read_pixel(&renderer, [18, 10]), [255, 127, 127, 255], 1);
    println!("backend={backend:?} main_present={main_status:?} owned readback passed");
}

fn near(actual: [u8; 4], expected: [u8; 4], tolerance: u8) {
    assert!(
        actual
            .into_iter()
            .zip(expected)
            .all(|(channel, expected)| channel.abs_diff(expected) <= tolerance),
        "{actual:?} differs from {expected:?}",
    );
}

fn read_pixel(renderer: &OwnedRenderer, [x, y]: [u32; 2]) -> [u8; 4] {
    assert!(x < renderer.size[0] && y < renderer.size[1]);
    // SAFETY: copy the private, currently unbound RGBA8 target to a matching
    // staging texture and read only an in-bounds four-byte pixel.
    unsafe {
        let buffer: ID3D11Texture2D = renderer.swap.chain.GetBuffer(0).unwrap();
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        buffer.GetDesc(&mut desc);
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        desc.MiscFlags = 0;
        let staging: ID3D11Texture2D = output("create staging texture", &renderer.device, |out| {
            renderer.device.CreateTexture2D(&desc, None, Some(out))
        })
        .unwrap();
        renderer.context.CopyResource(&staging, &buffer);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        renderer
            .context
            .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .unwrap();
        let offset = y as usize * mapped.RowPitch as usize + x as usize * 4;
        let pixel = mapped
            .pData
            .cast::<u8>()
            .add(offset)
            .cast::<[u8; 4]>()
            .read();
        renderer.context.Unmap(&staging, 0);
        pixel
    }
}
