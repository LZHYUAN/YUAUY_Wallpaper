mod scheduler_support;

use scheduler_support::{Call, Fixture, seconds};
use std::time::Duration;
use yuauy_wallpaper::{
    diagnostics::DiagnosticCode,
    scheduler::{DeadlineOutcome, ImageAvailability, Scheduler, SchedulerSettings, SkipReason},
    usage::{SAMPLE_BUDGET, UsageMetric, UsageSample},
};

#[test]
fn startup_idle_and_active_presentation_do_no_work_until_an_eligible_deadline() {
    let fixture = Fixture::new();
    let mut scheduler = Scheduler::new(SchedulerSettings::default());
    fixture.0.borrow_mut().sample = UsageSample::Percent(100.0);
    for time in [0, 30, 300] {
        fixture.at(seconds(time));
        assert_eq!(fixture.tick(&mut scheduler), DeadlineOutcome::NoWork);
    }
    assert!(fixture.take_calls().is_empty());

    scheduler.enter_idle(&fixture.clock(), ImageAvailability::Available);
    fixture.at(seconds(329));
    assert_eq!(fixture.tick(&mut scheduler), DeadlineOutcome::NoWork);
    assert!(fixture.take_calls().is_empty());

    fixture.0.borrow_mut().sample = UsageSample::Percent(25.0);
    fixture.at(seconds(330));
    assert_eq!(
        fixture.tick(&mut scheduler),
        DeadlineOutcome::Transition(42)
    );
    assert_eq!(
        fixture.take_calls(),
        [
            Call::Sample(UsageMetric::GpuTotal, Duration::from_millis(400)),
            Call::Claim
        ]
    );
    fixture.at(seconds(600));
    assert_eq!(fixture.tick(&mut scheduler), DeadlineOutcome::NoWork);
    assert!(fixture.take_calls().is_empty());
    scheduler.enter_idle(&fixture.clock(), ImageAvailability::Available);
    assert_eq!(scheduler.next_deadline(), Some(seconds(630)));
}

#[test]
fn malformed_unknown_and_late_samples_skip_once_and_use_the_full_interval() {
    let fixture = Fixture::new();
    let mut scheduler = Scheduler::new(SchedulerSettings::default());
    scheduler.enter_idle(&fixture.clock(), ImageAvailability::Available);
    for (reading, latency) in [
        (UsageSample::Percent(f32::NAN), Duration::ZERO),
        (UsageSample::Percent(f32::INFINITY), Duration::ZERO),
        (UsageSample::Percent(-0.1), Duration::ZERO),
        (UsageSample::Percent(100.1), Duration::ZERO),
        (UsageSample::Unknown, Duration::from_millis(140)),
        (
            UsageSample::Percent(0.0),
            SAMPLE_BUDGET + Duration::from_millis(1),
        ),
    ] {
        let due = scheduler.next_deadline().unwrap();
        fixture.at(due);
        fixture.0.borrow_mut().sample = reading;
        fixture.0.borrow_mut().latency = latency;
        assert_eq!(
            fixture.tick(&mut scheduler),
            DeadlineOutcome::Skipped(SkipReason::UnknownLoad),
            "reading {reading:?}, latency {latency:?}"
        );
        assert_eq!(
            fixture.take_calls(),
            [Call::Sample(UsageMetric::GpuTotal, SAMPLE_BUDGET)]
        );
        assert_eq!(scheduler.next_deadline(), Some(due + latency + seconds(30)));
        assert_eq!(fixture.tick(&mut scheduler), DeadlineOutcome::NoWork);
        assert!(fixture.take_calls().is_empty());
    }

    fixture.0.borrow_mut().sample = UsageSample::Percent(0.0);
    fixture.0.borrow_mut().latency = SAMPLE_BUDGET;
    fixture.at(scheduler.next_deadline().unwrap());
    assert_eq!(
        fixture.tick(&mut scheduler),
        DeadlineOutcome::Transition(42)
    );
    assert_eq!(
        fixture.take_calls(),
        [
            Call::Sample(UsageMetric::GpuTotal, SAMPLE_BUDGET),
            Call::Claim
        ]
    );
}

#[test]
fn disabled_guard_claims_at_a_deadline_without_sampling() {
    let fixture = Fixture::new();
    let mut scheduler = Scheduler::new(SchedulerSettings::new(seconds(30), None).unwrap());
    scheduler.enter_idle(&fixture.clock(), ImageAvailability::Available);
    fixture.0.borrow_mut().sample = UsageSample::Unknown;
    fixture.at(seconds(30));
    assert_eq!(
        fixture.tick(&mut scheduler),
        DeadlineOutcome::Transition(42)
    );
    assert_eq!(fixture.take_calls(), [Call::Claim]);
}

#[test]
fn pause_discards_an_overdue_deadline_and_resume_arms_a_full_interval() {
    let fixture = Fixture::new();
    let mut scheduler = Scheduler::new(SchedulerSettings::default());
    scheduler.enter_idle(&fixture.clock(), ImageAvailability::Available);
    fixture.at(seconds(60));
    scheduler.pause();
    assert_eq!(scheduler.next_deadline(), None);
    assert_eq!(fixture.tick(&mut scheduler), DeadlineOutcome::NoWork);
    assert!(fixture.take_calls().is_empty());
    fixture.at(seconds(100));
    scheduler.resume(&fixture.clock());
    assert_eq!(scheduler.next_deadline(), Some(seconds(130)));
    assert_eq!(fixture.tick(&mut scheduler), DeadlineOutcome::NoWork);
    assert!(fixture.take_calls().is_empty());
    fixture.at(seconds(130));
    assert_eq!(
        fixture.tick(&mut scheduler),
        DeadlineOutcome::Transition(42)
    );
    assert_eq!(
        fixture.take_calls(),
        [
            Call::Sample(UsageMetric::GpuTotal, SAMPLE_BUDGET),
            Call::Claim
        ]
    );
}

#[test]
fn only_unknown_load_exposes_the_redacted_diagnostic() {
    assert_eq!(
        SkipReason::UnknownLoad.diagnostic(),
        Some(DiagnosticCode::UnknownLoad)
    );
    assert_eq!(SkipReason::HighLoad.diagnostic(), None);
}
