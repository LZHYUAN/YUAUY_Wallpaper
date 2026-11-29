mod scheduler_support;

use scheduler_support::{Call, Fixture, seconds};
use std::time::Duration;
use yuauy_wallpaper::{
    scheduler::{
        DeadlineOutcome, ImageAvailability, LoadGuard, Scheduler, SchedulerSettings, SkipReason,
    },
    usage::{SAMPLE_BUDGET, UsageMetric, UsageSample},
};

#[test]
fn single_threshold_includes_equality_and_recovers_at_the_same_threshold() {
    let fixture = Fixture::new();
    let mut scheduler = Scheduler::new(SchedulerSettings::default());
    scheduler.enter_idle(&fixture.clock(), ImageAvailability::Available);
    let sample = || Call::Sample(UsageMetric::GpuTotal, SAMPLE_BUDGET);

    for (due, percent, expected, calls) in [
        (
            30,
            59.9,
            DeadlineOutcome::Transition(42),
            vec![sample(), Call::Claim],
        ),
        (
            60,
            60.0,
            DeadlineOutcome::Skipped(SkipReason::HighLoad),
            vec![sample()],
        ),
        (
            90,
            60.1,
            DeadlineOutcome::Skipped(SkipReason::HighLoad),
            vec![sample()],
        ),
        (
            120,
            95.0,
            DeadlineOutcome::Skipped(SkipReason::HighLoad),
            vec![sample()],
        ),
        (
            150,
            59.9,
            DeadlineOutcome::Transition(43),
            vec![sample(), Call::Claim],
        ),
    ] {
        assert_eq!(scheduler.next_deadline(), Some(seconds(due)));
        fixture.at(seconds(due) - Duration::from_millis(1));
        assert_eq!(fixture.tick(&mut scheduler), DeadlineOutcome::NoWork);
        assert!(fixture.take_calls().is_empty());

        fixture.at(seconds(due));
        fixture.0.borrow_mut().sample = UsageSample::Percent(percent);
        assert_eq!(fixture.tick(&mut scheduler), expected);
        assert_eq!(fixture.take_calls(), calls);
        if matches!(expected, DeadlineOutcome::Transition(_)) {
            assert_eq!(scheduler.next_deadline(), None);
            scheduler.enter_idle(&fixture.clock(), ImageAvailability::Available);
        }
    }
}

#[test]
fn overdue_skip_rearms_from_decision_time_with_configured_interval() {
    let fixture = Fixture::new();
    let latency = Duration::from_millis(175);
    fixture.0.borrow_mut().latency = latency;
    fixture.0.borrow_mut().sample = UsageSample::Percent(50.0);
    let guard = LoadGuard::new(UsageMetric::CpuTotal, 50.0).unwrap();
    let settings = SchedulerSettings::new(seconds(7), Some(guard)).unwrap();
    let mut scheduler = Scheduler::new(settings);
    scheduler.enter_idle(&fixture.clock(), ImageAvailability::Available);
    assert_eq!(scheduler.next_deadline(), Some(seconds(7)));

    fixture.at(seconds(100));
    assert_eq!(
        fixture.tick(&mut scheduler),
        DeadlineOutcome::Skipped(SkipReason::HighLoad)
    );
    assert_eq!(
        fixture.take_calls(),
        [Call::Sample(UsageMetric::CpuTotal, SAMPLE_BUDGET)]
    );
    let next_due = seconds(107) + latency;
    assert_eq!(scheduler.next_deadline(), Some(next_due));
    fixture.at(next_due - Duration::from_nanos(1));
    assert_eq!(fixture.tick(&mut scheduler), DeadlineOutcome::NoWork);
    assert!(fixture.take_calls().is_empty());

    fixture.at(next_due);
    fixture.0.borrow_mut().sample = UsageSample::Percent(49.9);
    assert_eq!(
        fixture.tick(&mut scheduler),
        DeadlineOutcome::Transition(42)
    );
    assert_eq!(
        fixture.take_calls(),
        [
            Call::Sample(UsageMetric::CpuTotal, SAMPLE_BUDGET),
            Call::Claim
        ]
    );
    assert_eq!(fixture.tick(&mut scheduler), DeadlineOutcome::NoWork);
    assert!(fixture.take_calls().is_empty());
}
