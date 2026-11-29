# T081 · Retention and performance · 2026-11-29

**FAIL** for bounded aggregate scene/texture retention. A finite per-image decode limit exists. Scene payload and texture demand grow with the number of successful normal transitions. **BLOCKED / NOT TESTED** for native memory residency, WARP versus hardware overhead and idle CPU/power measurement.

## Source and resource accounting

- `app_state/runtime/scene.rs` retains the opening's ten tiles and main. The main's `Rc` is shared with the original current photo and, after the first normal commit, with its historical layer. `Scene::commit` pushes each displaced photo and its committed transform into `background`. Static and animated frames replay that list in order. For a fully opened output after `k` successful normal commits, there are `11 + k` distinct decoded claims, plus up to one incoming claim outside that static scene. A transient all-offline topology deliberately keeps the logical scene while releasing native surfaces.
- `render/d3d11/scene_sink.rs` keys per-output textures by `(generation, path)`. It stages missing uploads, then retains only used textured quads after a successful submission. Failed submissions drop staged resources and preserve the last successful set. Device loss drops the affected surface. A repeated path in a later generation can have new pixels and has a distinct key. The cache therefore prunes obsolete draws, yet retains all visible history. Clipping can lower the number of cached claims for a particular frame. Rebind or a failed frame can transiently hold replacement surfaces or staged resources. `d3d11.rs` submits one draw per quad, so replay work grows with the visible history as well.
- For tightly packed RGBA, use `sum(4 × width × height)` over retained claims for CPU pixel payload, and over currently cached unique textured claims for nominal base texture bytes. Exclude metadata, capacity, D3D alignment/residency overhead, staging and WARP's use of system memory. WIC checks 64 MiB encoded and 128 MiB decoded per image, with maximum side 16,384. Encoded input can coexist with the decoded buffer during a decode. Two full opening scenes at the permitted per-image maximum account for 2.75 GiB of decoded payload and up to another nominal 2.75 GiB of texture payload if all 22 are uploaded. This calculation did not allocate those buffers.
- One 3840×2160 image is 33,177,600 bytes (31.64 MiB). At that source size, 512 new retained claims add 15.82 GiB of CPU pixels and up to 15.82 GiB of nominal texture bytes if all remain drawable. The swap chain adds two output-sized RGBA buffers per private surface (63.28 MiB nominal for a 3840×2160 output) before driver overhead. The example is an extrapolation from the code and bounded test. It is not a working-set measurement.

## Observed deterministic stress and opening

Ran one temporary integration test reusing `tests/app_orchestration.rs` (source below). The actual `AppRuntime` ran with two 640×480 mock outputs, seed 42, three reusable synthetic paths, fresh 2×2 RGBA decodes and a virtual clock. At each checkpoint the test requested a logical shell replay to inspect both outputs, and separately ticked one millisecond before the next scheduled deadline. No real shell, D3D device or wall-clock slideshow was used.

| Commits | Replay layers by output | Distinct generation/path keys | Observed decoded pixel bytes represented in replay | Pre-deadline events |
| ---: | --- | ---: | ---: | ---: |
| 0 | 11, 11 | 22 | 352 | 0 |
| 1 | 11, 12 | 23 | 368 | 0 |
| 64 | 45, 41 | 86 | 1,376 | 0 |
| 256 | 139, 139 | 278 | 4,448 | 0 |
| 512 | 258, 276 | 534 | 8,544 | 0 |

Every commit performed one synthetic decode and one sampled due event. The test measured retained layer/key counts; bytes are those counts multiplied by the fixture's 16-byte pixel payload, excluding RSS and other allocations. The opening's seed-42 first/last slide starts and finish were 99/394/814 ms on output 0 and 119/425/845 ms on output 1. All ten slides were simultaneously active at each output's last start. Analytically, the first-to-tenth span is at most `9 × 44 ms = 396 ms`, shorter than the 420 ms slide duration. The two-output main-first draw order and zero opening load reads have separate deterministic tests. [Test summary](test-summary.md).

The prior hosted hidden-WARP runtime logged 11 opening claims, zero startup CPU reads, 26 opening presents, one 200 ms system CPU measurement (0.0%) at a normal deadline, one normal claim and 67 total presents. These are submission and sampler observations. The CPU reading is from the load gate and does not measure the application's idle CPU cost. This audit measured no native allocation, GPU residency, WARP overhead, hardware overhead, idle power or native idle CPU baseline. [Hosted runtime log and scope](test-summary.md#hosted-windows-results).

## Required remediation

The retained references serve replay and visible legacy background composition. Removing older entries would change the scene. The old opening main reference aliases a live allocation, and the native cache already removes textures dropped from successful draws. No independent resource leak with a safe fix was identified here.

Prototype a bounded resident representation of the committed background, keeping the live foreground and transition sources separate. Compare composited pixels to ordered legacy replay, including clipping, blend rounding, negative origins and prior monitors' unchanged scenes. Same-size replay could restore a validated checkpoint. Size changes and device loss need an approved replay source preserving original image bytes and transforms. For resize, a flattened old-resolution raster alone cannot recalculate legacy placements. Specify bounded working-set upload/decoding from a durable replay representation, its storage and failure limits, and the behavior when those limits are reached. Keep the last successful frame on allocation/replay failure. Measure long-run CPU private bytes, DXGI budgets/resident texture bytes, render submission cost and idle CPU/power on matched WARP and hardware runs before closing T081.

## Reproduction

The following temporary test was saved in `rust/tests/final_retention_audit.rs` only for the run, then removed from the worktree. From `rust/` with the environment used in the [test summary](test-summary.md), run:

```sh
cargo test --offline --locked --all-features --target x86_64-unknown-linux-gnu --test final_retention_audit bounded_retention_measurement -- --exact --nocapture
```

Observed exit 0, one test passed, 12 filtered out, 0.06 s test time.

```rust
include!("app_orchestration.rs");

#[test]
fn bounded_retention_measurement() {
    use std::collections::HashSet;
    use yuauy_wallpaper::animation::{legacy_math, startup::StartupComposition};
    use yuauy_wallpaper::monitor::MonitorTopology;

    let topology = MonitorTopology::new(records(2)).unwrap();
    let mut index = 0;
    let opening = StartupComposition::claim(&topology, 42, || {
        index += 1;
        Some(index)
    });
    for monitor in opening.monitors() {
        let slides = monitor.slides();
        let last_start = slides.last().unwrap().delay;
        let active = slides.iter().filter(|slide| slide.delay <= last_start && last_start < slide.end()).count();
        assert_eq!(active, 10);
        println!("{} first_ms={} last_ms={} end_ms={} active_at_last_start={active}",
            monitor.id().as_str(), slides[0].delay.as_millis(), last_start.as_millis(), monitor.duration().as_millis());
    }

    const COMMITS: usize = 512;
    let fixture = Fixture::new(3);
    let mut app = started(&fixture, 2, "unused.yaml".into());
    fixture.0.load.set(UsageReading::Percent(1.0));
    for committed in 0..=COMMITS {
        if matches!(committed, 0 | 1 | 64 | 256 | COMMITS) {
            app.dispatch(AppCommand::ShellRestart).unwrap();
            let events = fixture.take();
            let photos: Vec<_> = events.iter().filter_map(|event| match event {
                Event::Draw(_, images) => Some(images.as_slice()),
                _ => None
            }).collect();
            assert_eq!(photos.len(), 2);
            let total: usize = photos.iter().map(|images| images.len()).sum();
            let keys = photos.iter().flat_map(|images| images.iter()).collect::<HashSet<_>>();
            assert_eq!(total, 22 + committed);
            assert_eq!(keys.len(), total);
            let due = app.next_deadline().unwrap();
            let idle = fixture.tick(&mut app, due - Duration::from_millis(1));
            assert!(idle.is_empty());
            println!("commits={committed} layers=[{},{}] distinct_keys={} rgba_bytes={} idle_events={}",
                photos[0].len(), photos[1].len(), keys.len(), keys.len() * 16, idle.len());
        }
        if committed < COMMITS {
            let due = app.next_deadline().unwrap();
            let events = fixture.tick(&mut app, due);
            assert_eq!(events.iter().filter(|event| matches!(event, Event::Decode(_))).count(), 1);
            assert_eq!(events.iter().filter(|event| matches!(event, Event::Sample(..))).count(), 1);
            assert!(matches!(fixture.tick(&mut app, due + legacy_math::DURATION).as_slice(), [Event::Draw(..)]));
        }
    }
}
```
