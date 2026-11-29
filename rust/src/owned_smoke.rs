//! Bounded developer-only integration of WIC, the runtime and hidden WARP.
use std::{
    cell::Cell,
    error::Error,
    fs, io, thread,
    time::{Duration, Instant},
};

use yuauy_wallpaper::{
    app_state::{
        AppCommand, AppRuntime, AppServices, Displays,
        scene_model::{BindReason, SceneFrame, SceneLayer, SceneSink},
    },
    error::{AppError, NativeOperation},
    image_queue::FilesystemCatalog,
    monitor::{MonitorBounds, MonitorId, MonitorRecord, SurfaceChange},
    platform::{MonotonicClock, SystemMonotonicClock},
    render::{
        RenderBackend,
        d3d11::OwnedSceneSink,
        image_decode::{DecodedImage, ImageDecoder, WicDecoder},
    },
    settings::WallpaperSettings,
    usage::{SystemUtilizationSampler, UsageMetric, UsageSample, UtilizationSampler},
};

const RUN_BUDGET: Duration = Duration::from_secs(12);
const SLIDESHOW_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Frames {
    presents: Cell<usize>,
    mains_first: Cell<bool>,
    opening_layers: Cell<usize>,
    transition_layers: Cell<usize>,
}

struct ObservedSink<'a> {
    sink: OwnedSceneSink,
    frames: &'a Frames,
}

impl SceneSink<DecodedImage> for ObservedSink<'_> {
    fn bind(
        &mut self,
        reason: BindReason,
        monitors: &[MonitorRecord],
        changes: &[SurfaceChange],
    ) -> Result<(), AppError> {
        self.sink.bind(reason, monitors, changes)
    }

    fn present(
        &mut self,
        monitor: &MonitorRecord,
        frame: SceneFrame<'_, DecodedImage>,
    ) -> Result<(), AppError> {
        let layers = frame.layers.len();
        let transformed = frame.layers.iter().any(|layer| {
            matches!(
                layer,
                SceneLayer::Framed {
                    transform: Some(_),
                    ..
                }
            )
        });
        let first_main = matches!(
            frame.layers.as_slice(),
            [SceneLayer::Framed {
                transform: None,
                ..
            }]
        );
        self.sink.present(monitor, frame)?;
        let presents = self.frames.presents.get();
        if presents == 0 {
            self.frames.mains_first.set(first_main);
        }
        self.frames.presents.set(presents + 1);
        if transformed {
            self.frames.transition_layers.set(layers);
        } else {
            self.frames.opening_layers.set(layers);
        }
        Ok(())
    }

    fn shutdown(&mut self) {
        self.sink.shutdown();
    }
}

struct ObservedCpu<'a> {
    calls: &'a Cell<usize>,
}

impl UtilizationSampler for ObservedCpu<'_> {
    fn sample(&mut self, metric: UsageMetric, budget: Duration) -> UsageSample {
        assert_eq!(metric, UsageMetric::CpuTotal);
        self.calls.set(self.calls.get() + 1);
        let start = Instant::now();
        let reading = SystemUtilizationSampler.sample(metric, budget);
        println!(
            "cpu_sample={reading:?} elapsed_ms={}",
            start.elapsed().as_millis()
        );
        reading
    }
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let files = tempfile::Builder::new()
        .prefix("yuauy-owned-")
        .tempdir()
        .map_err(filesystem)?;
    let png = include_bytes!("../tests/fixtures/us5/alpha.png").as_slice();
    let jpg = include_bytes!("../tests/fixtures/us5/color.jpg").as_slice();
    for index in 0..12 {
        let (extension, data) = if index % 2 == 0 {
            ("png", png)
        } else {
            ("jpg", jpg)
        };
        fs::write(
            files.path().join(format!("fixture-{index}.{extension}")),
            data,
        )
        .map_err(filesystem)?;
    }
    let folder = files
        .path()
        .to_str()
        .ok_or("non-Unicode temporary directory")?;
    let yaml = format!(
        "image_folders: ['{}']\nslideshow_interval_seconds: {}\nmax_fps: 30\nload_guard:\n  metric: cpu_total\n  threshold_percent: 100\n",
        folder.replace('\'', "''"),
        SLIDESHOW_INTERVAL.as_secs(),
    );
    let config = files.path().join("settings.yaml");
    fs::write(&config, &yaml).map_err(filesystem)?;
    let settings = WallpaperSettings::parse(&fs::read_to_string(&config).map_err(filesystem)?)?;
    let displays = Displays::new(vec![(
        MonitorRecord::new(
            MonitorId::new("owned-smoke").unwrap(),
            MonitorBounds {
                left: -320,
                top: -180,
                width: 320,
                height: 180,
            },
        ),
        60.0,
    )])?;

    let mut wic =
        WicDecoder::new().map_err(|err| format!("WIC initialization failed ({err:?})"))?;
    let decodes = Cell::new(0);
    let calls = Cell::new(0);
    let frames = Frames::default();
    let clock = SystemMonotonicClock::default();
    let mut app = AppRuntime::new(
        settings,
        config,
        displays,
        AppServices {
            catalog: FilesystemCatalog,
            decoder: |path: &std::path::Path| {
                let image = wic.decode(path)?;
                decodes.set(decodes.get() + 1);
                Ok(image)
            },
            clock: clock.clone(),
            sampler: ObservedCpu { calls: &calls },
            scene_sink: ObservedSink {
                sink: OwnedSceneSink::new(RenderBackend::Warp),
                frames: &frames,
            },
        },
        0,
    );

    check_tick(app.dispatch(AppCommand::Start))?;
    let mut opening_complete = false;
    let mut transition_complete = false;
    while let Some(next) = app.next_deadline() {
        let now = clock.elapsed();
        if now >= RUN_BUDGET || next >= RUN_BUDGET {
            break;
        }
        thread::sleep(next.saturating_sub(now));
        let before_tick = clock.elapsed();
        if before_tick >= RUN_BUDGET {
            break;
        }
        let calls_before = calls.get();
        let claims_before = decodes.get();
        check_tick(app.dispatch(AppCommand::Tick))?;
        if calls.get() != calls_before
            && (!opening_complete || claims_before != 11 || calls.get() != calls_before + 1)
        {
            return Err(
                "expected one load sample per due opportunity before the normal claim".into(),
            );
        }
        if app
            .next_deadline()
            .is_some_and(|next| next >= before_tick + SLIDESHOW_INTERVAL)
        {
            if !opening_complete {
                if !frames.mains_first.get()
                    || frames.opening_layers.get() != 11
                    || decodes.get() != 11
                    || calls.get() != 0
                {
                    return Err(
                        "startup did not submit main first and settle 11 claims without sampling"
                            .into(),
                    );
                }
                opening_complete = true;
                println!(
                    "opening_claims=11 startup_cpu_calls=0 opening_presents={}",
                    frames.presents.get()
                );
            } else if decodes.get() == 12 && frames.transition_layers.get() == 12 {
                transition_complete = true;
                break;
            }
        }
    }

    app.dispatch(AppCommand::Quit)?;
    let presents = frames.presents.get();
    if !transition_complete || calls.get() == 0 || app.next_deadline().is_some() {
        return Err(format!(
            "opening_complete={opening_complete} transition_complete={transition_complete} decodes={} cpu_calls={} presents={presents}",
            decodes.get(), calls.get(),
        ).into());
    }
    files.close().map_err(filesystem)?;
    println!(
        "PASS owned_smoke backend=WARP normal_claims=1 cpu_calls={} presents={presents}",
        calls.get()
    );
    Ok(())
}

fn check_tick(result: Result<(), AppError>) -> Result<(), AppError> {
    if let Err(
        error @ AppError::Native {
            operation: NativeOperation::DxgiPresent,
            ..
        },
    ) = result
    {
        eprintln!("owned presentation will retry: {error}");
        Ok(())
    } else {
        result
    }
}

fn filesystem(error: io::Error) -> AppError {
    AppError::Filesystem(error.kind())
}
