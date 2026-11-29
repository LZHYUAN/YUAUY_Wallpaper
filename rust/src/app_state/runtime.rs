//! Serialized slideshow orchestration. A host supplies wakeups and consumes
//! scene submissions on the same thread.
mod scene;

use std::{
    collections::HashMap,
    fs,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use crate::{
    animation::{AnimationFrame, legacy_math, startup::StartupComposition},
    error::AppError,
    image_queue::{ImageClaim, ImageQueue},
    monitor::{MonitorId, MonitorRecord, MonitorScenes, MonitorTopology, SurfaceChange},
    pacing::FramePacer,
    platform::{FileCatalog, MonotonicClock, RandomIndex, SeededRandom},
    render::image_decode::ImageDecoder,
    scheduler::{
        DeadlineOutcome, ImageAvailability, LoadGuard, Scheduler, SchedulerSettings, SkipReason,
    },
    settings::WallpaperSettings,
    tray::{TrayAction, TrayModel},
    usage::UtilizationSampler,
};

use super::{
    AppAction, AppCommand, AppPhase, AppState,
    queue_source::QueueSource,
    scene_model::{BindReason, SceneImage, SceneSink},
};
use scene::{Output, Transition, View};

const PRESENT_RETRY_DELAY: Duration = Duration::from_millis(100);

/// A validated monitor snapshot and each output's refresh rate.
pub struct Displays {
    topology: MonitorTopology,
    refresh: HashMap<MonitorId, f64>,
}

impl Displays {
    pub fn new(outputs: Vec<(MonitorRecord, f64)>) -> Result<Self, AppError> {
        let (records, refresh): (Vec<_>, Vec<_>) = outputs.into_iter().unzip();
        let topology = if records.is_empty() {
            MonitorTopology::empty()
        } else {
            MonitorTopology::new(records).map_err(|_| AppError::DesktopUnavailable)?
        };
        let refresh = topology
            .records()
            .iter()
            .zip(refresh)
            .map(|(record, hz)| {
                FramePacer::new(hz, 1).map_err(|_| AppError::DesktopUnavailable)?;
                Ok((record.id.clone(), hz))
            })
            .collect::<Result<_, AppError>>()?;
        Ok(Self { topology, refresh })
    }
}

pub struct AppServices<C, D, K, U, P> {
    pub catalog: C,
    pub decoder: D,
    pub clock: K,
    pub sampler: U,
    pub scene_sink: P,
}

enum Playback<T> {
    WaitingForStartup,
    OpeningMains,
    Opening,
    Idle,
    Transition(MonitorId, Transition<T>),
}

pub struct AppRuntime<C, D: ImageDecoder, K, U, P> {
    state: AppState,
    settings: WallpaperSettings,
    config_path: PathBuf,
    queue: Option<ImageQueue<C, D>>,
    scheduler: Scheduler,
    scenes: MonitorScenes<Output<D::Image>>,
    playback: Playback<D::Image>,
    availability: ImageAvailability,
    clock: K,
    sampler: U,
    sink: P,
    rng: SeededRandom,
    startup_seed: u64,
    tray: TrayModel,
    bound: bool,
    connected: bool,
    surface_topology: MonitorTopology,
    replay_from: Option<usize>,
    present_retry_at: Option<Duration>,
}

impl<C, D, K, U, P> AppRuntime<C, D, K, U, P>
where
    C: FileCatalog,
    D: ImageDecoder,
    D::Image: SceneImage,
    K: MonotonicClock,
    U: UtilizationSampler,
    P: SceneSink<D::Image>,
{
    pub fn new(
        settings: WallpaperSettings,
        config_path: PathBuf,
        displays: Displays,
        services: AppServices<C, D, K, U, P>,
        seed: u64,
    ) -> Self {
        let queue = ImageQueue::from_seed(
            settings.image_folders().to_vec(),
            services.catalog,
            services.decoder,
            seed,
        );
        let scheduler = Scheduler::new(scheduler_settings(&settings));
        let cap = settings.max_fps().get();
        let connected = !displays.topology.records().is_empty();
        let mut scenes = MonitorScenes::new(displays.topology);
        for (id, hz) in displays.refresh {
            scenes.replace(&id, Output::new(hz, cap)).unwrap();
        }
        Self {
            state: AppState::default(),
            settings,
            config_path,
            queue: Some(queue),
            scheduler,
            scenes,
            playback: Playback::WaitingForStartup,
            availability: ImageAvailability::Available,
            clock: services.clock,
            sampler: services.sampler,
            sink: services.scene_sink,
            rng: SeededRandom::from_seed(seed),
            startup_seed: seed,
            tray: TrayModel::default(),
            bound: false,
            connected,
            surface_topology: MonitorTopology::empty(),
            replay_from: None,
            present_retry_at: None,
        }
    }

    pub fn settings(&self) -> &WallpaperSettings {
        &self.settings
    }

    pub fn tray(&self) -> TrayModel {
        self.tray
    }

    /// The only wakeup a host needs. An event such as reload can change it.
    pub fn next_deadline(&self) -> Option<Duration> {
        if !self.bound || !self.connected {
            return None;
        }
        let deadline = if self.replay_from.is_some() {
            Some(self.clock.elapsed())
        } else {
            match &self.playback {
                Playback::OpeningMains => Some(self.clock.elapsed()),
                Playback::Opening => self.opening_deadline(),
                Playback::Transition(id, _) => self.scenes.get(id)?.timeline.next_deadline(),
                Playback::WaitingForStartup if self.can_open() => Some(self.clock.elapsed()),
                Playback::Idle | Playback::WaitingForStartup => self.scheduler.next_deadline(),
            }
        }?;
        Some(
            self.present_retry_at
                .map_or(deadline, |retry| deadline.max(retry)),
        )
    }

    pub fn dispatch(&mut self, command: AppCommand) -> Result<(), AppError> {
        for action in self.state.handle(command) {
            match action {
                AppAction::InitializeNativeShell => {
                    self.bind(BindReason::Startup)?;
                    if self.can_open() {
                        self.begin_opening()?;
                    }
                }
                AppAction::HandleDueTick => self.tick()?,
                AppAction::RequestValidatedReload => self.reload(),
                AppAction::StopSlideshowDeadline => {
                    self.scheduler.pause();
                    self.tray.paused = true;
                }
                AppAction::ArmFullSlideshowInterval => {
                    self.scheduler.resume(&self.clock);
                    self.tray.paused = false;
                    if self.can_open() {
                        self.begin_opening()?;
                    }
                }
                AppAction::ReattachDesktop => self.bind(BindReason::ShellRestart)?,
                // The tray host re-registers its icon on its own taskbar event.
                AppAction::ReregisterTray => {}
                AppAction::ReconcileDisplaySurfaces => self.bind(BindReason::DisplayChanged)?,
                AppAction::ReleaseOwnedResources => self.shutdown(),
            }
        }
        // Pause suppresses future slideshow opportunities. Already selected
        // frames can still finish on their presentation deadlines.
        if command == AppCommand::Tick && self.state.phase() == AppPhase::Paused && self.bound {
            self.advance_animation()?;
        }
        Ok(())
    }

    /// Open Settings delegates the configured path to the host's file opener.
    /// Autostart is handled by the separate registry transaction adapter.
    pub fn dispatch_tray(
        &mut self,
        action: TrayAction,
        open_settings: impl FnOnce(&Path) -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        if !matches!(self.state.phase(), AppPhase::Running | AppPhase::Paused) {
            return Ok(());
        }
        if action == TrayAction::OpenSettings {
            return open_settings(&self.config_path);
        }
        if let Some(command) = action.app_command() {
            self.dispatch(command)?;
        }
        Ok(())
    }

    /// Display-change entry point after the host obtains a fresh snapshot.
    pub fn update_displays(&mut self, displays: Displays) -> Result<(), AppError> {
        if self.state.handle(AppCommand::DisplayChanged).is_empty() {
            return Ok(());
        }
        let was_disconnected = !self.connected;
        self.connected = !displays.topology.records().is_empty();
        if !self.connected {
            // Keep the last logical topology and scenes through a transient
            // all-offline snapshot. Native surfaces still reconcile to empty.
            self.scheduler.suspend();
            return self.bind(BindReason::DisplayChanged);
        }
        let changes = self.scenes.reconcile(displays.topology);
        let cap = self.settings.max_fps().get();
        for (id, hz) in displays.refresh {
            if let Some(output) = self.scenes.get_mut(&id) {
                output.reconfigure(hz, cap);
            } else {
                self.scenes.replace(&id, Output::new(hz, cap)).unwrap();
            }
        }
        for change in &changes {
            if let SurfaceChange::Recreate { current, .. } = change {
                self.scenes
                    .get_mut(&current.id)
                    .unwrap()
                    .scene
                    .relayout(current.bounds);
            }
        }
        self.reconcile_playback(was_disconnected);
        self.bind(BindReason::DisplayChanged)
    }

    fn bind(&mut self, reason: BindReason) -> Result<(), AppError> {
        self.bound = false;
        self.replay_from = None;
        self.present_retry_at = None;
        let topology = if self.connected {
            self.scenes.topology().clone()
        } else {
            MonitorTopology::empty()
        };
        let mut next_surfaces = self.surface_topology.clone();
        let changes = next_surfaces.reconcile(topology);
        let changes = if reason == BindReason::DisplayChanged {
            changes.as_slice()
        } else {
            &[]
        };
        self.sink.bind(reason, next_surfaces.records(), changes)?;
        self.surface_topology = next_surfaces;
        self.bound = true;
        if self.connected {
            self.replay_from = Some(0);
            self.advance_animation()?;
        }
        Ok(())
    }

    fn replay_scenes(&mut self, from: usize) -> Result<(), AppError> {
        for (index, monitor) in self
            .surface_topology
            .records()
            .iter()
            .enumerate()
            .skip(from)
        {
            let output = self.scenes.get_mut(&monitor.id).unwrap();
            let scene = &output.scene;
            let Some(view) = scene.last else { continue };
            let frame = match (&self.playback, view) {
                (Playback::Transition(id, transition), View::Transition(elapsed))
                    if id == &monitor.id =>
                {
                    scene.transition_frame(monitor.bounds, Some(elapsed), transition)
                }
                _ => scene.frame(monitor.bounds, view),
            };
            self.replay_from = Some(index);
            self.sink.present(monitor, frame)?;
            output.timeline.record_static_submit(self.clock.elapsed());
        }
        self.replay_from = None;
        Ok(())
    }

    fn opening_deadline(&self) -> Option<Duration> {
        self.scenes
            .topology()
            .records()
            .iter()
            .filter_map(|record| self.scenes.get(&record.id)?.timeline.next_deadline())
            .min()
    }

    fn reconcile_playback(&mut self, was_disconnected: bool) {
        if matches!(&self.playback, Playback::Transition(id, _) if self.scenes.get(id).is_none())
            || matches!(self.playback, Playback::Opening) && self.opening_deadline().is_none()
        {
            self.finish_animation();
        } else if was_disconnected
            && matches!(self.playback, Playback::WaitingForStartup | Playback::Idle)
        {
            self.enter_idle();
        }
    }

    fn can_open(&self) -> bool {
        self.bound
            && self.replay_from.is_none()
            && self.state.phase() == AppPhase::Running
            && matches!(self.playback, Playback::WaitingForStartup)
            && self.availability == ImageAvailability::Available
            && self.connected
    }

    fn begin_opening(&mut self) -> Result<(), AppError> {
        self.scheduler.suspend();
        let queue = self.queue.as_mut().unwrap();
        let mut availability = ImageAvailability::Available;
        let composition =
            StartupComposition::claim(self.scenes.topology(), self.startup_seed, || {
                match queue.claim() {
                    Ok(image) => Some(Rc::new(image)),
                    Err(_) => {
                        availability = ImageAvailability::Empty;
                        None
                    }
                }
            });
        self.set_availability(availability);
        if composition.monitors().is_empty() {
            self.enter_idle();
            return Ok(());
        }
        self.playback = Playback::OpeningMains;
        for opening in composition.into_monitors() {
            self.scenes
                .get_mut(opening.id())
                .unwrap()
                .scene
                .prepare_opening(opening);
        }
        self.advance_animation()
    }

    fn tick(&mut self) -> Result<(), AppError> {
        if !self.bound || !self.connected {
            return Ok(());
        }
        if self.replay_from.is_some() {
            return self.advance_animation();
        }
        match self.playback {
            Playback::OpeningMains | Playback::Opening | Playback::Transition(..) => {
                return self.advance_animation();
            }
            Playback::WaitingForStartup if self.can_open() => return self.begin_opening(),
            Playback::WaitingForStartup | Playback::Idle => {}
        }
        let mut source = QueueSource {
            queue: self.queue.as_mut().unwrap(),
            reload_folders: None,
        };
        match self
            .scheduler
            .tick(&self.clock, &mut self.sampler, &mut source)
        {
            DeadlineOutcome::NoWork => {}
            DeadlineOutcome::Skipped(reason) => {
                self.tray.load_unknown = reason == SkipReason::UnknownLoad
            }
            DeadlineOutcome::NoImages => self.set_availability(ImageAvailability::Empty),
            DeadlineOutcome::Rescanned(availability) => self.set_availability(availability),
            DeadlineOutcome::Transition(image) => {
                self.tray.load_unknown = false;
                self.begin_transition(image)?;
            }
        }
        Ok(())
    }

    fn begin_transition(&mut self, image: ImageClaim<D::Image>) -> Result<(), AppError> {
        let topology = self.scenes.topology();
        let Ok(index) = topology.choose_index(self.rng.unit_draw()) else {
            self.enter_idle();
            return Ok(());
        };
        let monitor = &topology.records()[index];
        let draws = legacy_math::LegacyMotion::offset_draw_limits(monitor.bounds).map(|limit| {
            self.rng
                .index(NonZeroUsize::new(limit.max(1) as usize).unwrap()) as u32
        });
        let rotation = self.rng.index(NonZeroUsize::new(40).unwrap()) as i32 - 20;
        let motion =
            legacy_math::LegacyMotion::from_draws(monitor.bounds, draws, rotation).unwrap();
        let id = monitor.id.clone();
        self.scenes
            .get_mut(&id)
            .unwrap()
            .timeline
            .start(self.clock.elapsed(), legacy_math::DURATION);
        self.playback = Playback::Transition(
            id,
            Transition {
                incoming: Rc::new(image),
                motion,
            },
        );
        self.advance_animation()
    }

    fn advance_animation(&mut self) -> Result<(), AppError> {
        if !self.connected
            || self
                .present_retry_at
                .is_some_and(|at| self.clock.elapsed() < at)
        {
            return Ok(());
        }

        let result = match self.replay_from {
            Some(from) => self.replay_scenes(from),
            None => self.submit_animation(),
        };
        self.present_retry_at = result
            .is_err()
            .then(|| self.clock.elapsed().saturating_add(PRESENT_RETRY_DELAY));
        result
    }

    fn submit_animation(&mut self) -> Result<(), AppError> {
        match &self.playback {
            Playback::OpeningMains => {
                // All mains must submit before any output starts the shared slide clock.
                for monitor in self.scenes.topology().records().to_vec() {
                    let output = self.scenes.get_mut(&monitor.id).unwrap();
                    if output.scene.opening_duration().is_none() || output.scene.last.is_some() {
                        continue;
                    }
                    self.sink
                        .present(&monitor, output.scene.frame(monitor.bounds, View::Main))?;
                    output.timeline.record_static_submit(self.clock.elapsed());
                    output.scene.last = Some(View::Main);
                }
                let start = self.clock.elapsed();
                for output in self.scenes.iter_mut() {
                    if let Some(duration) = output.scene.opening_duration()
                        && !duration.is_zero()
                    {
                        output.timeline.start(start, duration);
                    }
                }
                if self.opening_deadline().is_some() {
                    self.playback = Playback::Opening;
                } else {
                    self.finish_animation();
                }
            }
            Playback::Opening => {
                let mut active = false;
                for monitor in self.scenes.topology().records().to_vec() {
                    let output = self.scenes.get_mut(&monitor.id).unwrap();
                    output.timeline.present_if_due_with_completion(
                        self.clock.elapsed(),
                        |frame| {
                            let view = match frame {
                                AnimationFrame::Active { elapsed } => View::Opening(elapsed),
                                AnimationFrame::Final => View::Static,
                            };
                            self.sink
                                .present(&monitor, output.scene.frame(monitor.bounds, view))?;
                            output.scene.last = Some(view);
                            Ok(self.clock.elapsed())
                        },
                    )?;
                    active |= output.timeline.next_deadline().is_some();
                }
                if !active {
                    self.finish_animation();
                }
            }
            Playback::Transition(id, transition) => {
                let Some(monitor) = self
                    .scenes
                    .topology()
                    .records()
                    .iter()
                    .find(|record| &record.id == id)
                    .cloned()
                else {
                    self.finish_animation();
                    return Ok(());
                };
                let output = self.scenes.get_mut(id).unwrap();
                output
                    .timeline
                    .present_if_due_with_completion(self.clock.elapsed(), |frame| {
                        match frame {
                            AnimationFrame::Active { elapsed } => {
                                self.sink.present(
                                    &monitor,
                                    output.scene.transition_frame(
                                        monitor.bounds,
                                        Some(elapsed),
                                        transition,
                                    ),
                                )?;
                                output.scene.last = Some(View::Transition(elapsed));
                            }
                            AnimationFrame::Final => {
                                self.sink.present(
                                    &monitor,
                                    output
                                        .scene
                                        .transition_frame(monitor.bounds, None, transition),
                                )?;
                                output.scene.commit(transition);
                            }
                        }
                        Ok(self.clock.elapsed())
                    })?;
                if output.timeline.next_deadline().is_none() {
                    self.finish_animation();
                }
            }
            Playback::Idle | Playback::WaitingForStartup => {}
        }
        Ok(())
    }

    fn finish_animation(&mut self) {
        self.playback = Playback::Idle;
        self.enter_idle();
    }

    fn enter_idle(&mut self) {
        if !self.connected {
            self.scheduler.suspend();
        } else {
            self.scheduler.enter_idle(&self.clock, self.availability);
        }
    }

    fn set_availability(&mut self, availability: ImageAvailability) {
        self.availability = availability;
        self.tray.has_images = availability == ImageAvailability::Available;
        if !self.tray.has_images {
            self.tray.load_unknown = false;
        }
    }

    fn reload(&mut self) {
        let settings = fs::read_to_string(&self.config_path)
            .map_err(|error| AppError::Filesystem(error.kind()))
            .and_then(|yaml| WallpaperSettings::parse(&yaml));
        let settings = match settings {
            Ok(settings) => settings,
            Err(error) => {
                self.tray.settings_notice = Err(error).into();
                return;
            }
        };
        let mut source = QueueSource {
            queue: self.queue.as_mut().unwrap(),
            reload_folders: Some(settings.image_folders().to_vec()),
        };
        let availability =
            self.scheduler
                .reload(scheduler_settings(&settings), &self.clock, &mut source);
        for output in self.scenes.iter_mut() {
            output.reconfigure(output.refresh_hz, settings.max_fps().get());
        }
        self.settings = settings;
        self.set_availability(availability);
        self.tray.load_unknown = false;
        self.tray.settings_notice = Ok(()).into();
        // If startup is now possible, its immediate wakeup is separate from
        // this rescan. The startup claims may legitimately roll the queue.
    }

    fn shutdown(&mut self) {
        self.bound = false;
        self.scheduler.suspend();
        self.sink.shutdown();
        self.replay_from = None;
        self.present_retry_at = None;
        self.surface_topology = MonitorTopology::empty();
        self.connected = false;
        self.playback = Playback::Idle;
        self.scenes = MonitorScenes::new(MonitorTopology::empty());
        self.queue = None;
        self.tray = TrayModel::default();
    }
}

fn scheduler_settings(settings: &WallpaperSettings) -> SchedulerSettings {
    let guard = settings.load_guard();
    let guard = guard
        .enabled
        .then(|| LoadGuard::new(guard.metric, guard.threshold_percent as f32).unwrap());
    SchedulerSettings::new(settings.slideshow_interval(), guard).unwrap()
}
