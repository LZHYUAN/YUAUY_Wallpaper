use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};
use yuauy_wallpaper::{
    app_state::{
        AppCommand, AppRuntime, AppServices, Displays,
        scene_model::{BindReason, SceneFrame, SceneLayer, SceneSink},
    },
    error::AppError,
    monitor::{MonitorBounds, MonitorId, MonitorRecord, SurfaceChange},
    platform::{FileCatalog, MonotonicClock, TotalUsageSampler, UsageMetric, UsageReading},
    render::image_decode::{DecodedImage, ImageDecodeError, ImageDecoder, ImageFormat},
    settings::WallpaperSettings,
    tray::{SettingsNotice, TrayAction},
};

const YAML: &str = "image_folders: ['C:/photos']\n";
const INTERVAL: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq)]
enum Event {
    Scan(Vec<PathBuf>),
    Decode(PathBuf),
    Sample(UsageMetric, Duration),
    Bind(BindReason, Vec<SurfaceChange>),
    Draw(String, Vec<(PathBuf, u64)>),
    Quit,
    Open(PathBuf),
}

#[derive(Clone)]
struct Fixture(Rc<FixtureState>);
#[derive(Clone, Copy, Debug, PartialEq)]
enum LayerSample {
    Tile([f64; 4]),
    Framed(Option<yuauy_wallpaper::animation::legacy_math::OldPictureTransform>),
    White([f32; 4]),
}

struct FixtureState {
    now: Cell<Duration>,
    paths: RefCell<Vec<PathBuf>>,
    load: Cell<UsageReading>,
    sample_latency: Cell<Duration>,
    fail_bind: Cell<bool>,
    fail_present: Cell<bool>,
    frames: RefCell<Vec<LayerSample>>,
    events: RefCell<Vec<Event>>,
}

impl Fixture {
    fn new(count: usize) -> Self {
        Self(Rc::new(FixtureState {
            now: Cell::default(),
            paths: RefCell::new((0..count).map(|n| format!("{n}.png").into()).collect()),
            load: Cell::new(UsageReading::Percent(100.0)),
            sample_latency: Cell::default(),
            fail_bind: Cell::default(),
            fail_present: Cell::default(),
            frames: RefCell::default(),
            events: RefCell::default(),
        }))
    }

    fn take(&self) -> Vec<Event> {
        self.0.events.take()
    }

    fn mark(&self, event: Event) {
        self.0.events.borrow_mut().push(event);
    }

    fn set_time(&self, now: Duration) {
        self.0.now.set(now);
    }

    fn tick(&self, app: &mut Runtime, now: Duration) -> Vec<Event> {
        self.set_time(now);
        app.dispatch(AppCommand::Tick).unwrap();
        self.take()
    }

    fn tray(&self, app: &mut Runtime, action: TrayAction) -> Vec<Event> {
        app.dispatch_tray(action, |path| {
            self.mark(Event::Open(path.into()));
            Ok(())
        })
        .unwrap();
        self.take()
    }

    fn replace_paths(&self, paths: &[&str]) {
        *self.0.paths.borrow_mut() = paths.iter().map(PathBuf::from).collect();
    }

    fn app(&self, monitors: usize, config: PathBuf) -> Runtime {
        AppRuntime::new(
            WallpaperSettings::parse(YAML).unwrap(),
            config,
            displays(monitors),
            AppServices {
                catalog: self.clone(),
                decoder: self.clone(),
                clock: self.clone(),
                sampler: self.clone(),
                scene_sink: self.clone(),
            },
            42,
        )
    }
}

type Runtime = AppRuntime<Fixture, Fixture, Fixture, Fixture, Fixture>;

impl MonotonicClock for Fixture {
    fn elapsed(&self) -> Duration {
        self.0.now.get()
    }
}
impl FileCatalog for Fixture {
    fn list_paths(&mut self, folders: &[PathBuf]) -> Result<Vec<PathBuf>, &'static str> {
        self.mark(Event::Scan(folders.to_vec()));
        Ok(self.0.paths.borrow().clone())
    }
}
impl ImageDecoder for Fixture {
    type Image = DecodedImage;

    fn decode(&mut self, path: &Path) -> Result<Self::Image, ImageDecodeError> {
        self.mark(Event::Decode(path.into()));
        Ok(DecodedImage {
            format: ImageFormat::Png,
            width: 2,
            height: 2,
            stride: 8,
            rgba: vec![255; 16],
        })
    }
}
impl TotalUsageSampler for Fixture {
    fn sample(&mut self, metric: UsageMetric, budget: Duration) -> UsageReading {
        self.mark(Event::Sample(metric, budget));
        self.0.now.set(self.elapsed() + self.0.sample_latency.get());
        self.0.load.get()
    }
}
impl SceneSink<DecodedImage> for Fixture {
    fn bind(
        &mut self,
        reason: BindReason,
        _: &[MonitorRecord],
        changes: &[SurfaceChange],
    ) -> Result<(), AppError> {
        self.mark(Event::Bind(reason, changes.to_vec()));
        if self.0.fail_bind.replace(false) {
            return Err(AppError::DesktopUnavailable);
        }
        Ok(())
    }

    fn present(
        &mut self,
        monitor: &MonitorRecord,
        frame: SceneFrame<'_, DecodedImage>,
    ) -> Result<(), AppError> {
        if self.0.fail_present.replace(false) {
            return Err(AppError::DesktopUnavailable);
        }
        *self.0.frames.borrow_mut() = frame
            .layers
            .iter()
            .map(|layer| match layer {
                SceneLayer::Tile { rect, .. } => LayerSample::Tile(*rect),
                SceneLayer::Framed { transform, .. } => LayerSample::Framed(*transform),
                SceneLayer::White { rect } => LayerSample::White(*rect),
            })
            .collect();
        let images = frame
            .layers
            .iter()
            .filter_map(|layer| match layer {
                SceneLayer::Tile { image, .. } | SceneLayer::Framed { image, .. } => {
                    Some((image.path.clone(), image.generation))
                }
                SceneLayer::White { .. } => None,
            })
            .collect();
        self.mark(Event::Draw(monitor.id.as_str().into(), images));
        Ok(())
    }

    fn shutdown(&mut self) {
        self.mark(Event::Quit);
    }
}

fn records(count: usize) -> Vec<MonitorRecord> {
    (0..count)
        .map(|i| {
            MonitorRecord::new(
                MonitorId::new(format!("output-{i}")).unwrap(),
                MonitorBounds {
                    left: i as i32 * 640 - 640,
                    top: 0,
                    width: 640,
                    height: 480,
                },
            )
        })
        .collect()
}

fn displays(count: usize) -> Displays {
    Displays::new(
        records(count)
            .into_iter()
            .enumerate()
            .map(|(i, record)| (record, if i == 0 { 144.0 } else { 60.0 }))
            .collect(),
    )
    .unwrap()
}

fn finish_opening(fixture: &Fixture, app: &mut Runtime) {
    fixture.set_time(Duration::from_secs(2));
    app.dispatch(AppCommand::Tick).unwrap();
}

#[test]
fn opening_uses_one_global_cycle_and_stays_ahead_of_the_first_load_read() {
    for monitors in [1, 2] {
        for available in [1, 11 * monitors] {
            let fixture = Fixture::new(available);
            let mut app = fixture.app(monitors, "unused.yaml".into());
            app.dispatch(AppCommand::Start).unwrap();
            let events = fixture.take();
            let claims: Vec<_> = events
                .iter()
                .filter_map(|event| match event {
                    Event::Decode(path) => Some(path.clone()),
                    _ => None,
                })
                .collect();
            assert_eq!(claims.len(), 11 * monitors);
            assert_eq!(
                events
                    .iter()
                    .filter(|event| matches!(event, Event::Scan(_)))
                    .count(),
                if available == 1 { 11 * monitors } else { 1 }
            );
            let mains: Vec<_> = events
                .iter()
                .filter_map(|event| match event {
                    Event::Draw(id, images) => Some((id.clone(), images.clone())),
                    _ => None,
                })
                .collect();
            assert_eq!(mains.len(), monitors);
            for (i, (id, images)) in mains.iter().enumerate() {
                assert_eq!(id, &format!("output-{i}"));
                assert_eq!(
                    images,
                    &[(
                        claims[i].clone(),
                        if available == 1 { i as u64 + 1 } else { 1 }
                    )]
                );
            }
            assert!(
                !events
                    .iter()
                    .any(|event| matches!(event, Event::Sample(..)))
            );

            fixture.set_time(Duration::from_millis(350));
            app.dispatch(AppCommand::Tick).unwrap();
            let halfway = fixture.take();
            assert_eq!(halfway.len(), monitors);
            assert!(halfway.iter().all(|event| matches!(event, Event::Draw(..))));
            finish_opening(&fixture, &mut app);
            let final_frames = fixture.take();
            assert_eq!(final_frames.len(), monitors);
            for (i, event) in final_frames.into_iter().enumerate() {
                let Event::Draw(id, layers) = event else {
                    panic!("unexpected opening event")
                };
                assert_eq!(id, format!("output-{i}"));
                let background_start = monitors + i * 10;
                assert_eq!(
                    layers[..10]
                        .iter()
                        .map(|(path, _)| path)
                        .collect::<Vec<_>>(),
                    claims[background_start..background_start + 10]
                        .iter()
                        .collect::<Vec<_>>()
                );
                assert_eq!(layers.last(), mains[i].1.last());
                if available == 1 {
                    assert_eq!(
                        layers[..10]
                            .iter()
                            .map(|(_, generation)| *generation)
                            .collect::<Vec<_>>(),
                        (background_start as u64 + 1..=background_start as u64 + 10)
                            .collect::<Vec<_>>()
                    );
                }
            }
            if available > 1 {
                let mut unique = claims.clone();
                unique.sort();
                unique.dedup();
                assert_eq!(unique.len(), claims.len());
            }
            let first_normal_due = Duration::from_secs(2) + INTERVAL;
            assert_eq!(app.next_deadline(), Some(first_normal_due));
            fixture.set_time(first_normal_due - Duration::from_millis(1));
            app.dispatch(AppCommand::Tick).unwrap();
            assert!(fixture.take().is_empty());
            fixture.set_time(first_normal_due);
            app.dispatch(AppCommand::Tick).unwrap();
            assert_eq!(
                fixture.take(),
                [Event::Sample(
                    UsageMetric::GpuTotal,
                    Duration::from_millis(400)
                )]
            );
        }
    }
}

fn seconds(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

fn sample(metric: UsageMetric) -> Event {
    Event::Sample(metric, Duration::from_millis(400))
}

fn started(fixture: &Fixture, monitors: usize, config: PathBuf) -> Runtime {
    let mut app = fixture.app(monitors, config);
    app.dispatch(AppCommand::Start).unwrap();
    finish_opening(fixture, &mut app);
    fixture.take();
    app
}

#[test]
fn due_ticks_gate_before_claim_and_use_exact_legacy_motion_on_one_output() {
    use yuauy_wallpaper::{
        animation::legacy_math::{self, BitmapGeometry, LegacyMotion},
        monitor::MonitorTopology,
    };

    let fixture = Fixture::new(25);
    let mut app = started(&fixture, 2, "unused.yaml".into());
    fixture.0.load.set(UsageReading::Unknown);
    fixture.0.sample_latency.set(Duration::from_millis(200));
    assert_eq!(
        fixture.tick(&mut app, seconds(32)),
        [sample(UsageMetric::GpuTotal)]
    );
    assert!(app.tray().tooltip().contains("負載資訊無法取得"));
    let high_due = seconds(62) + Duration::from_millis(200);
    assert_eq!(app.next_deadline(), Some(high_due));
    assert!(
        fixture
            .tick(&mut app, high_due - Duration::from_nanos(1))
            .is_empty()
    );

    fixture.0.load.set(UsageReading::Percent(60.0));
    assert_eq!(
        fixture.tick(&mut app, high_due),
        [sample(UsageMetric::GpuTotal)]
    );
    assert!(!app.tray().load_unknown);
    let low_due = seconds(92) + Duration::from_millis(400);
    assert_eq!(app.next_deadline(), Some(low_due));
    assert!(
        fixture
            .tick(&mut app, low_due - Duration::from_nanos(1))
            .is_empty()
    );

    fixture.0.load.set(UsageReading::Percent(59.9));
    let events = fixture.tick(&mut app, low_due);
    let [
        Event::Sample(UsageMetric::GpuTotal, _),
        Event::Decode(incoming),
        Event::Draw(id, layers),
    ] = &events[..]
    else {
        panic!("unexpected due-time effects {events:?}");
    };
    assert_eq!(layers.len(), 11);
    assert!(layers.iter().all(|(path, _)| path != incoming));

    let topology = MonitorTopology::new(records(2)).unwrap();
    // Compile the expected output from the actual seeded unit draw (pinned
    // by asserting its chosen stable ID) and the public legacy equations.
    use rand::{RngExt, SeedableRng, rngs::StdRng};
    let draw = StdRng::seed_from_u64(42).random::<f64>();
    let output = &topology.records()[topology.choose_index(draw).unwrap()];
    assert_eq!(id, output.id.as_str());
    // The same random stream supplies the motion after the monitor draw.
    let mut raw = StdRng::seed_from_u64(42);
    let _: f64 = raw.random();
    let limits = LegacyMotion::offset_draw_limits(output.bounds);
    let draws = limits.map(|limit| raw.random_range(0..limit as usize) as u32);
    let rotation = raw.random_range(0..40_usize) as i32 - 20;
    let motion = LegacyMotion::from_draws(output.bounds, draws, rotation).unwrap();

    let started = low_due + Duration::from_millis(200);
    let elapsed = Duration::from_millis(400);
    assert!(
        matches!(&fixture.tick(&mut app, started + elapsed)[..], [Event::Draw(output, _)] if output == id)
    );
    let expected = legacy_math::sample(legacy_math::progress_at(elapsed), motion);
    let bitmap = BitmapGeometry::fit(output.bounds, [2, 2]).unwrap();
    assert_eq!(
        &fixture.0.frames.borrow()[10..],
        [
            LayerSample::Framed(Some(expected.old)),
            LayerSample::White(expected.white_rect(output.bounds, bitmap).unwrap()),
        ]
    );
    let completed = started + legacy_math::DURATION;
    let final_events = fixture.tick(&mut app, completed);
    assert!(
        matches!(&final_events[..], [Event::Draw(output, layers)] if output == id && layers.last().unwrap().0 == *incoming)
    );
    assert_eq!(
        &fixture.0.frames.borrow()[10..],
        [
            LayerSample::Framed(Some(motion.committed())),
            LayerSample::Framed(None),
        ]
    );
    assert_eq!(app.next_deadline(), Some(completed + INTERVAL));
    assert!(
        fixture
            .tick(&mut app, completed + Duration::from_secs(29))
            .is_empty()
    );
}

#[test]
fn reload_is_atomic_and_applies_one_same_folder_scan_and_future_frame_cap() {
    let fixture = Fixture::new(25);
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("wallpaper.yaml");
    let mut app = started(&fixture, 1, config.clone());
    let before = app.settings().clone();
    assert_eq!(
        fixture.tray(&mut app, TrayAction::OpenSettings),
        [Event::Open(config.clone())]
    );
    assert!(fixture.tray(&mut app, TrayAction::Reload).is_empty());
    assert_eq!(app.tray().settings_notice, SettingsNotice::Unreadable);
    std::fs::write(&config, format!("{YAML}max_fps: 0\n")).unwrap();
    assert!(fixture.tray(&mut app, TrayAction::Reload).is_empty());
    assert_eq!(app.tray().settings_notice, SettingsNotice::Invalid);
    assert_eq!(app.settings(), &before);
    assert_eq!(app.next_deadline(), Some(seconds(32)));

    fixture.0.load.set(UsageReading::Percent(5.0));
    assert!(matches!(
        &fixture.tick(&mut app, seconds(32))[..],
        [Event::Sample(..), Event::Decode(_), Event::Draw(..)]
    ));
    assert_eq!(
        app.next_deadline(),
        Some(seconds(32) + Duration::from_nanos(8_333_334))
    );
    std::fs::write(
        &config,
        format!(
            "{YAML}slideshow_interval_seconds: 7\nmax_fps: 25\nload_guard: {{metric: cpu_total}}\n"
        ),
    )
    .unwrap();
    assert!(
        matches!(&fixture.tray(&mut app, TrayAction::Reload)[..], [Event::Scan(folders), Event::Decode(_)] if folders == &[PathBuf::from("C:/photos")])
    );
    assert_eq!(app.tray().settings_notice, SettingsNotice::Reloaded);
    assert_eq!(
        app.next_deadline(),
        Some(seconds(32) + Duration::from_millis(40))
    );
    assert!(
        fixture
            .tick(&mut app, seconds(32) + Duration::from_millis(15))
            .is_empty()
    );
    assert!(matches!(
        &fixture.tick(&mut app, seconds(32) + Duration::from_millis(40))[..],
        [Event::Draw(..)]
    ));
    assert!(fixture.tray(&mut app, TrayAction::Pause).is_empty());
    assert!(app.tray().tooltip().contains("已暫停"));
    assert!(matches!(
        &fixture.tick(&mut app, seconds(34))[..],
        [Event::Draw(..)]
    ));
    assert_eq!(app.next_deadline(), None);
    assert!(fixture.tick(&mut app, seconds(100)).is_empty());

    assert!(fixture.tray(&mut app, TrayAction::Resume).is_empty());
    assert_eq!(app.next_deadline(), Some(seconds(107)));
    assert!(fixture.tick(&mut app, seconds(106)).is_empty());
    assert!(matches!(
        &fixture.tick(&mut app, seconds(107))[..],
        [Event::Sample(UsageMetric::CpuTotal, _), Event::Draw(..)]
    ));
    assert_eq!(fixture.tray(&mut app, TrayAction::Quit), [Event::Quit]);
    assert_eq!(app.next_deadline(), None);
    assert!(fixture.tick(&mut app, seconds(200)).is_empty());
    assert!(fixture.tray(&mut app, TrayAction::Quit).is_empty());
    assert!(fixture.tray(&mut app, TrayAction::OpenSettings).is_empty());
}

#[test]
fn empty_retries_and_reload_each_scan_once_before_initial_opening_or_retained_idle() {
    let fixture = Fixture::new(0);
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("wallpaper.yaml");
    let mut app = fixture.app(1, config.clone());
    app.dispatch(AppCommand::Start).unwrap();
    assert!(matches!(
        &fixture.take()[..],
        [Event::Bind(BindReason::Startup, _), Event::Scan(_)]
    ));
    assert!(app.tray().tooltip().contains("沒有圖片"));
    assert_eq!(app.next_deadline(), Some(seconds(30)));
    assert_eq!(fixture.tick(&mut app, seconds(90)).len(), 1);
    assert_eq!(app.next_deadline(), Some(seconds(120)));
    assert!(fixture.tick(&mut app, seconds(90)).is_empty());
    assert!(fixture.tray(&mut app, TrayAction::Pause).is_empty());
    assert_eq!(app.next_deadline(), None);
    assert!(fixture.tick(&mut app, seconds(200)).is_empty());

    fixture.replace_paths(&["only.png"]);
    std::fs::write(&config, YAML).unwrap();
    assert!(matches!(
        &fixture.tray(&mut app, TrayAction::Reload)[..],
        [Event::Scan(_), Event::Decode(_)]
    ));
    assert!(app.tray().has_images && app.tray().paused);
    assert!(matches!(
        fixture.tray(&mut app, TrayAction::Resume).last(),
        Some(Event::Draw(_, layers)) if layers.len() == 1
    ));
    let opening_done = fixture.tick(&mut app, seconds(202));
    assert!(matches!(&opening_done[..], [Event::Draw(_, layers)] if layers.len() == 11));

    fixture.replace_paths(&[]);
    fixture.0.load.set(UsageReading::Percent(15.0));
    assert!(matches!(
        &fixture.tick(&mut app, seconds(232))[..],
        [Event::Sample(..), Event::Scan(_)]
    ));
    assert!(!app.tray().has_images);
    app.dispatch(AppCommand::ShellRestart).unwrap();
    assert!(
        matches!(&fixture.take()[..], [Event::Bind(BindReason::ShellRestart, _), draw] if draw == &opening_done[0])
    );
    fixture.replace_paths(&["replacement.png"]);
    assert!(matches!(
        &fixture.tick(&mut app, seconds(262))[..],
        [Event::Scan(_), Event::Decode(_)]
    ));
    assert!(app.tray().has_images);
    assert_eq!(app.next_deadline(), Some(seconds(292)));
    assert!(fixture.tick(&mut app, seconds(291)).is_empty());
    assert!(matches!(
        &fixture.tick(&mut app, seconds(292))[..],
        [Event::Sample(..), Event::Draw(..)]
    ));
}

#[test]
fn running_empty_recovery_and_reload_schedule_opening_as_a_separate_wakeup() {
    for reload in [false, true] {
        let fixture = Fixture::new(0);
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("wallpaper.yaml");
        std::fs::write(&config, YAML).unwrap();
        let mut app = fixture.app(1, config);
        app.dispatch(AppCommand::Start).unwrap();
        fixture.take();
        fixture.replace_paths(&["only.png"]);
        let events = if reload {
            fixture.tray(&mut app, TrayAction::Reload)
        } else {
            fixture.tick(&mut app, seconds(30))
        };
        assert!(matches!(&events[..], [Event::Scan(_), Event::Decode(_)]));
        assert_eq!(app.next_deadline(), Some(fixture.elapsed()));
        let opening = fixture.tick(&mut app, fixture.elapsed());
        assert!(matches!(opening.last(), Some(Event::Draw(_, layers)) if layers.len() == 1));
        assert_eq!(
            opening
                .iter()
                .filter(|event| matches!(event, Event::Scan(_)))
                .count(),
            10
        );
        assert!(
            opening
                .iter()
                .all(|event| !matches!(event, Event::Sample(..)))
        );
    }
}

#[test]
fn shell_and_display_changes_replay_last_submission_without_restarting_opening() {
    let fixture = Fixture::new(25);
    let mut app = fixture.app(2, "unused.yaml".into());
    app.dispatch(AppCommand::Start).unwrap();
    fixture.take();
    let part = fixture.tick(&mut app, Duration::from_millis(350));
    assert_eq!(part.len(), 2);
    app.dispatch(AppCommand::ShellRestart).unwrap();
    let replay = fixture.take();
    assert_eq!(replay[0], Event::Bind(BindReason::ShellRestart, vec![]));
    assert_eq!(replay[1..], part);

    let mut changed = records(3);
    changed.remove(1);
    changed[0].bounds.width = 800;
    app.update_displays(
        Displays::new(changed.into_iter().map(|record| (record, 60.0)).collect()).unwrap(),
    )
    .unwrap();
    let rebind = fixture.take();
    assert!(
        matches!(&rebind[..], [Event::Bind(BindReason::DisplayChanged, changes), draw]
        if matches!(&changes[..], [SurfaceChange::Remove(_), SurfaceChange::Recreate { .. }, SurfaceChange::Add(_)])
        && draw == &part[0])
    );
    assert!(
        matches!(&fixture.tick(&mut app, seconds(2))[..], [Event::Draw(id, layers)] if id == "output-0" && layers.len() == 11)
    );
    assert_eq!(app.next_deadline(), Some(seconds(32)));
    assert!(fixture.tick(&mut app, seconds(3)).is_empty());
}

#[test]
fn failed_display_bind_with_removed_transition_output_recovers_without_a_new_claim() {
    let fixture = Fixture::new(25);
    let mut app = started(&fixture, 1, "unused.yaml".into());
    fixture.0.load.set(UsageReading::Percent(0.0));
    assert!(matches!(
        &fixture.tick(&mut app, seconds(32))[..],
        [Event::Sample(..), Event::Decode(_), Event::Draw(..)]
    ));
    let mut next = records(2);
    next.remove(0);
    fixture.0.fail_bind.set(true);
    assert_eq!(
        app.update_displays(Displays::new(vec![(next.remove(0), 60.0)]).unwrap()),
        Err(AppError::DesktopUnavailable)
    );
    fixture.take();
    assert_eq!(app.next_deadline(), None);
    app.dispatch(AppCommand::ShellRestart).unwrap();
    assert_eq!(
        fixture.take(),
        [Event::Bind(BindReason::ShellRestart, vec![])]
    );
    assert_eq!(app.next_deadline(), Some(seconds(62)));
}

#[test]
fn failed_final_submission_does_not_commit_or_start_the_idle_interval() {
    let fixture = Fixture::new(25);
    let mut app = started(&fixture, 1, "unused.yaml".into());
    fixture.0.load.set(UsageReading::Percent(0.0));
    let active = fixture.tick(&mut app, seconds(32));
    fixture.set_time(seconds(34));
    fixture.0.fail_present.set(true);
    assert_eq!(
        app.dispatch(AppCommand::Tick),
        Err(AppError::DesktopUnavailable)
    );
    assert!(fixture.take().is_empty());
    app.dispatch(AppCommand::ShellRestart).unwrap();
    assert_eq!(
        fixture.take(),
        [
            Event::Bind(BindReason::ShellRestart, vec![]),
            active.last().unwrap().clone()
        ]
    );
    let final_frames = fixture.tick(&mut app, seconds(35));
    assert!(matches!(&final_frames[..], [Event::Draw(_, layers)] if layers.len() == 12));
    assert_eq!(app.next_deadline(), Some(seconds(65)));
}

#[test]
fn failed_frame_retries_on_one_future_wakeup_without_resampling_or_reclaiming() {
    let fixture = Fixture::new(25);
    let mut app = started(&fixture, 1, "unused.yaml".into());
    fixture.0.load.set(UsageReading::Percent(0.0));
    fixture.set_time(seconds(32));
    fixture.0.fail_present.set(true);
    assert_eq!(
        app.dispatch(AppCommand::Tick),
        Err(AppError::DesktopUnavailable)
    );
    assert!(matches!(
        &fixture.take()[..],
        [Event::Sample(..), Event::Decode(_)]
    ));
    let retry = app.next_deadline().unwrap();
    assert!(retry > fixture.elapsed());
    fixture.0.fail_present.set(true);
    assert!(fixture.tick(&mut app, seconds(32)).is_empty());
    fixture.set_time(retry);
    assert_eq!(
        app.dispatch(AppCommand::Tick),
        Err(AppError::DesktopUnavailable)
    );
    assert!(fixture.take().is_empty());
    let retry_again = app.next_deadline().unwrap();
    assert!(retry_again > retry);
    assert!(matches!(
        &fixture.tick(&mut app, retry_again)[..],
        [Event::Draw(..)]
    ));
    assert_eq!(fixture.tray(&mut app, TrayAction::Quit), [Event::Quit]);
    assert_eq!(app.next_deadline(), None);
}

#[test]
fn reconnecting_the_same_outputs_after_an_empty_snapshot_replays_retained_scenes() {
    let fixture = Fixture::new(25);
    let mut app = fixture.app(2, "unused.yaml".into());
    app.dispatch(AppCommand::Start).unwrap();
    fixture.take();
    let composed = fixture.tick(&mut app, seconds(2));
    app.update_displays(displays(0)).unwrap();
    assert!(
        matches!(&fixture.take()[..], [Event::Bind(BindReason::DisplayChanged, changes)]
        if matches!(&changes[..], [SurfaceChange::Remove(_), SurfaceChange::Remove(_)]))
    );
    assert_eq!(app.next_deadline(), None);
    assert!(fixture.tick(&mut app, seconds(100)).is_empty());
    app.update_displays(displays(2)).unwrap();
    let restored = fixture.take();
    assert!(
        matches!(&restored[0], Event::Bind(BindReason::DisplayChanged, changes)
        if matches!(&changes[..], [SurfaceChange::Add(_), SurfaceChange::Add(_)]))
    );
    assert_eq!(restored[1..], composed);
    assert_eq!(app.next_deadline(), Some(seconds(130)));
}

#[test]
fn retrying_a_failed_display_bind_keeps_the_unapplied_surface_changes() {
    let fixture = Fixture::new(25);
    let mut app = started(&fixture, 1, "unused.yaml".into());
    fixture.0.fail_bind.set(true);
    assert_eq!(
        app.update_displays(displays(2)),
        Err(AppError::DesktopUnavailable)
    );
    let failed = fixture.take();
    assert!(
        matches!(&failed[..], [Event::Bind(BindReason::DisplayChanged, changes)]
        if matches!(&changes[..], [SurfaceChange::Add(_)]))
    );
    assert_eq!(app.next_deadline(), None);
    app.dispatch(AppCommand::DisplayChanged).unwrap();
    let retry = fixture.take();
    assert_eq!(retry[0], failed[0]);
    assert!(
        matches!(&retry[1..], [Event::Draw(id, layers)] if id == "output-0" && layers.len() == 11)
    );
    assert_eq!(app.next_deadline(), Some(seconds(32)));
}

#[test]
fn failed_scene_replay_retries_while_paused_without_restarting_playback() {
    let fixture = Fixture::new(25);
    let mut app = fixture.app(1, "unused.yaml".into());
    app.dispatch(AppCommand::Start).unwrap();
    fixture.take();
    let composed = fixture.tick(&mut app, seconds(2));
    assert!(fixture.tray(&mut app, TrayAction::Pause).is_empty());

    fixture.0.fail_present.set(true);
    assert_eq!(
        app.dispatch(AppCommand::ShellRestart),
        Err(AppError::DesktopUnavailable)
    );
    assert_eq!(
        fixture.take(),
        [Event::Bind(BindReason::ShellRestart, vec![])]
    );
    let retry = app.next_deadline().unwrap();
    assert!(retry > fixture.elapsed());
    assert!(fixture.tick(&mut app, seconds(2)).is_empty());
    assert_eq!(fixture.tick(&mut app, retry), composed);
    assert_eq!(app.next_deadline(), None);
}
