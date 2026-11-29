use std::{convert::Infallible, time::Duration};
use yuauy_wallpaper::{
    animation::{
        AnimationFrame, AnimationTimeline,
        legacy_math::{DURATION, progress_at},
    },
    pacing::DEFAULT_MAX_FPS,
};

#[test]
fn legacy_final_frame_is_requested_once_at_every_output_rate() {
    assert_eq!(DEFAULT_MAX_FPS, 120);
    for (hz, expected) in [(60.0, 60.0), (120.0, 120.0), (144.0, 120.0), (240.0, 120.0)] {
        let mut timeline = AnimationTimeline::new(hz, DEFAULT_MAX_FPS).unwrap();
        assert_eq!(timeline.target_fps(), expected);
        let start = Duration::from_secs(5);
        let mut frames = Vec::new();
        let mut present = |frame| {
            frames.push(frame);
            Ok::<_, Infallible>(())
        };
        assert_eq!(timeline.next_deadline(), None);
        assert!(!timeline.present_if_due(start, &mut present).unwrap());
        assert!(timeline.start(start, DURATION));
        assert!(!timeline.start(start, DURATION));
        assert!(
            !timeline
                .present_if_due(start - Duration::from_nanos(1), &mut present)
                .unwrap()
        );

        let earliest_interval = Duration::from_secs_f64(1.0 / expected);
        let mut last = None;
        let mut end = None;
        while let Some(now) = timeline.next_deadline() {
            if let Some(last) = last {
                assert!(now - last >= earliest_interval);
            }
            assert!(timeline.present_if_due(now, &mut present).unwrap());
            last = Some(now);
            if now >= start + DURATION {
                end = Some(now);
            }
        }
        assert!(
            !timeline
                .present_if_due(start + Duration::from_secs(10), &mut present)
                .unwrap()
        );
        let end = end.unwrap();
        assert!(end >= start + DURATION && end < start + DURATION + earliest_interval);
        assert_eq!(
            frames[0],
            AnimationFrame::Active {
                elapsed: Duration::ZERO
            }
        );
        assert_eq!(frames.last(), Some(&AnimationFrame::Final));
        assert_eq!(
            frames
                .iter()
                .filter(|frame| **frame == AnimationFrame::Final)
                .count(),
            1
        );
        assert!(frames[..frames.len() - 1].iter().all(|frame| {
            matches!(frame, AnimationFrame::Active { elapsed } if *elapsed < DURATION)
        }));
    }
}

#[test]
fn cap_and_refresh_changes_keep_the_elapsed_clock_and_last_submission() {
    let mut timeline = AnimationTimeline::new(240.0, DEFAULT_MAX_FPS).unwrap();
    timeline.start(Duration::ZERO, DURATION);
    timeline
        .present_if_due(Duration::ZERO, |_| Ok::<_, ()>(()))
        .unwrap();
    for (hz, cap, expected) in [
        (240.0, 60, 60.0),
        (240.0, 120, 120.0),
        (240.0, 240, 240.0),
        (60.0, 240, 60.0),
        (144.0, 240, 144.0),
        (59.94, 120, 59.94),
    ] {
        timeline.reconfigure(hz, cap).unwrap();
        assert_eq!(timeline.target_fps(), expected);
        let due = timeline.next_deadline().unwrap();
        assert!(due >= Duration::from_secs_f64(1.0 / expected));
        assert!(
            !timeline
                .present_if_due(due - Duration::from_nanos(1), |_| -> Result<(), ()> {
                    panic!("early submission")
                })
                .unwrap()
        );
    }
    let deadline = timeline.next_deadline();
    assert!(timeline.reconfigure(240.0, 0).is_err());
    assert_eq!(timeline.next_deadline(), deadline);
    let now = Duration::from_millis(680);
    assert!(
        timeline
            .present_if_due(now, |frame| {
                assert_eq!(frame, AnimationFrame::Active { elapsed: now });
                assert!((progress_at(now) - 0.51).abs() < 1e-6);
                Ok::<_, ()>(())
            })
            .unwrap()
    );
    assert!(
        !timeline
            .present_if_due(now, |_| -> Result<(), ()> { panic!("catch-up") })
            .unwrap()
    );
}

#[test]
fn failed_final_frame_is_retried_before_entering_idle() {
    let mut timeline = AnimationTimeline::new(144.0, 120).unwrap();
    timeline.start(Duration::ZERO, DURATION);
    let late = DURATION + Duration::from_secs(1);
    assert_eq!(
        timeline.present_if_due(late, |frame| {
            assert_eq!(frame, AnimationFrame::Final);
            Err("surface lost")
        }),
        Err("surface lost")
    );
    assert!(timeline.next_deadline().is_some());
    assert!(
        timeline
            .present_if_due(late, |frame| {
                assert_eq!(frame, AnimationFrame::Final);
                Ok::<_, ()>(())
            })
            .unwrap()
    );
    assert_eq!(timeline.next_deadline(), None);
}
