# US2 deterministic startup core

Scope is T045–T049 under development gate `b5fa37e`, with load bypass and application scheduling assigned to the shared integration worker.

The tests were run first with `cargo test --manifest-path rust/Cargo.toml --offline --target x86_64-unknown-linux-gnu --test startup_composition`. The first run failed with `` error[E0432]: unresolved import `yuauy_wallpaper::animation::startup` ``. A subsequent test for a valid 3 × 2 output failed on `slide.destination[2] > 0.0 && slide.destination[3] > 0.0` because integer subdivision produced zero-width tiles. Subpixel boundaries cover that case. The final run passed all 5 tests.

| Scenario | Observed |
| --- | --- |
| One monitor and two monitors | 11 and 22 claims through one closure. Every monitor received its main before any background claim. |
| Same seed and changed seed | The same seed reproduced timings and slide positions. A changed seed changed the composition. Each monitor had ten strictly staggered starts with a common overlap, and the main was last in back-to-front layer order. |
| Mixed landscape and portrait, odd sizes, negative origins | The ten destination rectangles cover each output. Slides begin beyond their own output edge and settle at their assigned tiles. |
| One available path | A test supplier returned the same `PathBuf` on every call, modeling the sole path being available every cycle. All 11/22 claims were consumed. Actual queue scanning, uniqueness and rollover belong to US5 and were outside this isolated test. |
| Empty or exhausted supplier | Zero available images produced zero layers and zero animation duration. Partial availability retained claimed layers and made exactly one terminal attempt. |

`StartupComposition::claim` accepts an owned path or a generic image ID through the shared provider closure. Integration presents each monitor's `main_layer` before starting the slide clock. The chosen layout uses a 5 × 2 or 2 × 5 tile grid. Each slide is 420 ms with an 80 ms initial lead and seeded 16–44 ms gaps. The first frame contains the main only, and the final composition is stable at later timestamps. The renderer owns clipping each output and fitting photos into the tiles.

A 100%-utilization startup with a counted production sampler, the first normal deadline, and live desktop presentation remain integration checks. The pure startup API has no sampler parameter. The normal animation golden suite passed in the same 112-test offline Linux run.
