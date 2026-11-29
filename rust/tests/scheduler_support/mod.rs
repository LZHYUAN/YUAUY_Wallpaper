use std::{cell::RefCell, collections::VecDeque, time::Duration};
use yuauy_wallpaper::{
    platform::MonotonicClock,
    scheduler::{DeadlineOutcome, ImageAvailability, ImageSource, Scheduler},
    usage::{UsageMetric, UsageSample, UtilizationSampler},
};

pub fn seconds(value: u64) -> Duration {
    Duration::from_secs(value)
}

#[derive(Debug, PartialEq)]
pub enum Call {
    Sample(UsageMetric, Duration),
    Claim,
    Rescan,
}

pub struct Harness {
    now: Duration,
    pub calls: Vec<Call>,
    pub sample: UsageSample,
    pub latency: Duration,
    pub queue: VecDeque<u32>,
    pub scan_result: ImageAvailability,
    pub scan_latency: Duration,
}

impl Default for Harness {
    fn default() -> Self {
        Self {
            now: Duration::ZERO,
            calls: Vec::new(),
            sample: UsageSample::Percent(0.0),
            latency: Duration::ZERO,
            queue: VecDeque::from([42, 43]),
            scan_result: ImageAvailability::Empty,
            scan_latency: Duration::ZERO,
        }
    }
}

pub struct Fixture(pub RefCell<Harness>);

impl Fixture {
    pub fn new() -> Self {
        Self(RefCell::new(Harness::default()))
    }

    pub fn at(&self, time: Duration) {
        self.0.borrow_mut().now = time;
    }

    pub fn clock(&self) -> Clock<'_> {
        Clock(self)
    }

    pub fn sampler(&self) -> Sampler<'_> {
        Sampler(self)
    }

    pub fn images(&self) -> Images<'_> {
        Images(self)
    }

    pub fn take_calls(&self) -> Vec<Call> {
        std::mem::take(&mut self.0.borrow_mut().calls)
    }

    pub fn tick(&self, scheduler: &mut Scheduler) -> DeadlineOutcome<u32> {
        scheduler.tick(&self.clock(), &mut self.sampler(), &mut self.images())
    }
}

pub struct Clock<'a>(&'a Fixture);

impl MonotonicClock for Clock<'_> {
    fn elapsed(&self) -> Duration {
        self.0.0.borrow().now
    }
}

pub struct Sampler<'a>(&'a Fixture);

impl UtilizationSampler for Sampler<'_> {
    fn sample(&mut self, metric: UsageMetric, budget: Duration) -> UsageSample {
        let mut state = self.0.0.borrow_mut();
        state.calls.push(Call::Sample(metric, budget));
        let latency = state.latency;
        state.now += latency;
        state.sample
    }
}

pub struct Images<'a>(&'a Fixture);

impl ImageSource for Images<'_> {
    type Image = u32;

    fn claim(&mut self) -> Option<Self::Image> {
        let mut state = self.0.0.borrow_mut();
        state.calls.push(Call::Claim);
        state.queue.pop_front()
    }

    fn rescan(&mut self) -> ImageAvailability {
        let mut state = self.0.0.borrow_mut();
        state.calls.push(Call::Rescan);
        let latency = state.scan_latency;
        state.now += latency;
        state.scan_result
    }
}
