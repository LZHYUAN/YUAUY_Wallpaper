mod scheduler_support;

use scheduler_support::{Call, Fixture, seconds};
use std::time::Duration;
use yuauy_wallpaper::{
    scheduler::{DeadlineOutcome, ImageAvailability, Scheduler, SchedulerSettings},
    usage::{SAMPLE_BUDGET, UsageMetric},
};

#[test]
fn empty_deadlines_scan_once_and_recover_without_sampling_or_claiming() {
    let fixture = Fixture::new();
    let mut scheduler = Scheduler::new(SchedulerSettings::default());
    scheduler.enter_idle(&fixture.clock(), ImageAvailability::Empty);
    assert!(fixture.take_calls().is_empty());

    let scan_latency = Duration::from_millis(50);
    fixture.0.borrow_mut().scan_latency = scan_latency;
    for due in [seconds(30), seconds(60) + scan_latency, seconds(300)] {
        let deadline = scheduler.next_deadline().unwrap();
        fixture.at(deadline - Duration::from_millis(1));
        assert_eq!(fixture.tick(&mut scheduler), DeadlineOutcome::NoWork);
        assert!(fixture.take_calls().is_empty());
        fixture.at(due);
        assert_eq!(
            fixture.tick(&mut scheduler),
            DeadlineOutcome::Rescanned(ImageAvailability::Empty)
        );
        assert_eq!(
            scheduler.next_deadline(),
            Some(due + scan_latency + seconds(30))
        );
        assert_eq!(fixture.take_calls(), [Call::Rescan]);
        assert_eq!(fixture.tick(&mut scheduler), DeadlineOutcome::NoWork);
        assert!(fixture.take_calls().is_empty());
    }

    let recovery_time = scheduler.next_deadline().unwrap();
    fixture.0.borrow_mut().scan_result = ImageAvailability::Available;
    fixture.at(recovery_time - Duration::from_millis(1));
    assert_eq!(fixture.tick(&mut scheduler), DeadlineOutcome::NoWork);
    assert!(fixture.take_calls().is_empty());
    fixture.at(recovery_time);
    assert_eq!(
        fixture.tick(&mut scheduler),
        DeadlineOutcome::Rescanned(ImageAvailability::Available)
    );
    assert_eq!(fixture.take_calls(), [Call::Rescan]);
    assert_eq!(fixture.tick(&mut scheduler), DeadlineOutcome::NoWork);
    assert!(fixture.take_calls().is_empty());
    fixture.at(recovery_time + scan_latency + seconds(30));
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
fn failed_claim_enters_empty_state_and_waits_for_its_next_rescan() {
    let fixture = Fixture::new();
    fixture.0.borrow_mut().queue.clear();
    let mut scheduler = Scheduler::new(SchedulerSettings::default());
    scheduler.enter_idle(&fixture.clock(), ImageAvailability::Available);
    fixture.at(seconds(30));
    assert_eq!(fixture.tick(&mut scheduler), DeadlineOutcome::NoImages);
    assert_eq!(
        fixture.take_calls(),
        [
            Call::Sample(UsageMetric::GpuTotal, SAMPLE_BUDGET),
            Call::Claim
        ]
    );
    assert_eq!(scheduler.next_deadline(), Some(seconds(60)));
    assert_eq!(fixture.tick(&mut scheduler), DeadlineOutcome::NoWork);
    assert!(fixture.take_calls().is_empty());
    fixture.at(seconds(60));
    assert_eq!(
        fixture.tick(&mut scheduler),
        DeadlineOutcome::Rescanned(ImageAvailability::Empty)
    );
    assert_eq!(fixture.take_calls(), [Call::Rescan]);
}

#[test]
fn validated_reload_scans_immediately_while_paused_and_applies_the_new_interval() {
    let fixture = Fixture::new();
    let mut scheduler = Scheduler::new(SchedulerSettings::default());
    scheduler.enter_idle(&fixture.clock(), ImageAvailability::Empty);
    scheduler.pause();
    fixture.at(seconds(5));
    fixture.0.borrow_mut().scan_result = ImageAvailability::Available;
    let settings = SchedulerSettings::new(seconds(7), None).unwrap();
    assert_eq!(
        scheduler.reload(settings, &fixture.clock(), &mut fixture.images()),
        ImageAvailability::Available
    );
    assert_eq!(fixture.take_calls(), [Call::Rescan]);
    assert_eq!(scheduler.next_deadline(), None);
    fixture.at(seconds(40));
    assert_eq!(fixture.tick(&mut scheduler), DeadlineOutcome::NoWork);
    assert!(fixture.take_calls().is_empty());
    scheduler.resume(&fixture.clock());
    assert_eq!(scheduler.next_deadline(), Some(seconds(47)));
    fixture.at(seconds(47));
    assert_eq!(
        fixture.tick(&mut scheduler),
        DeadlineOutcome::Transition(42)
    );
    assert_eq!(fixture.take_calls(), [Call::Claim]);
}
