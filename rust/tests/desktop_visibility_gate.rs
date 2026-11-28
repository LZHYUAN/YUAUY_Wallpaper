//! A successful Present does not certify an Explorer-behind-icons wallpaper.
use std::num::NonZeroUsize;
use yuauy_wallpaper::desktop_host_gate::{
    CompositorEvidence, GateBlocker, GateDecision, HostParent, HostRecoveryEvidence, HostTopology,
    Layer, OwnedWindowAbsence, TopologyObservation, decide, decide_recovery,
};

fn evidence(
    layer: Layer,
    present_ok: u32,
    changed_pixels: Option<u32>,
    icons_preserved: Option<bool>,
) -> CompositorEvidence {
    CompositorEvidence {
        layer,
        parent: HostParent::Progman,
        below_defview: layer == Layer::BelowIcons,
        present_ok,
        marker_pixels_during: changed_pixels,
        marker_samples: 2,
        marker_region_pixels: 1_000,
        marker_pixels_after_cleanup: Some(0),
        icons_preserved,
        own_window_destroyed: true,
    }
}

#[test]
fn successful_present_without_visible_pixels_must_not_approve_host() {
    let diagnostic = evidence(Layer::BelowIcons, 303, Some(0), Some(true));
    assert_eq!(
        decide(diagnostic),
        GateDecision::Blocked(GateBlocker::InvisibleUnderlay)
    );
}

#[test]
fn visible_overlay_that_covers_icons_is_not_wallpaper() {
    let diagnostic = evidence(Layer::AboveIcons, 456, Some(41_800), Some(false));
    assert_eq!(
        decide(diagnostic),
        GateDecision::Blocked(GateBlocker::WrongLayer)
    );
}

#[test]
fn missing_pixel_proof_is_a_blocker_not_a_pass() {
    let diagnostic = evidence(Layer::BelowIcons, 303, None, None);
    assert_eq!(
        decide(diagnostic),
        GateDecision::Blocked(GateBlocker::VisualEvidenceMissing)
    );
}

#[test]
fn unknown_or_changed_icon_interaction_is_never_approved() {
    let diagnostic = evidence(Layer::BelowIcons, 303, Some(100), Some(false));
    assert_eq!(
        decide(diagnostic),
        GateDecision::Blocked(GateBlocker::IconsNotPreserved)
    );
    let diagnostic = evidence(Layer::BelowIcons, 303, Some(100), None);
    assert_eq!(
        decide(diagnostic),
        GateDecision::Blocked(GateBlocker::IconsNotPreserved)
    );
}

#[test]
fn a_failed_cleanup_or_wrong_parent_blocks_even_if_pixels_show() {
    let mut diagnostic = evidence(Layer::BelowIcons, 303, Some(100), Some(true));
    diagnostic.own_window_destroyed = false;
    assert_eq!(
        decide(diagnostic),
        GateDecision::Blocked(GateBlocker::CleanupUnverified)
    );
    diagnostic.own_window_destroyed = true;
    diagnostic.parent = HostParent::Other;
    assert_eq!(
        decide(diagnostic),
        GateDecision::Blocked(GateBlocker::WrongLayer)
    );
}

#[test]
fn approve_only_actual_underlay_with_all_evidence_present() {
    let diagnostic = evidence(Layer::BelowIcons, 303, Some(300), Some(true));
    assert_eq!(decide(diagnostic), GateDecision::HostAccepted);
}

#[test]
fn a_verified_workerw_host_can_qualify_only_with_pixel_and_icon_evidence() {
    let mut diagnostic = evidence(Layer::BelowIcons, 303, Some(300), Some(true));
    diagnostic.parent = HostParent::ValidatedWorkerW;
    assert_eq!(decide(diagnostic), GateDecision::HostAccepted);
    diagnostic.marker_pixels_during = Some(0);
    assert_eq!(
        decide(diagnostic),
        GateDecision::Blocked(GateBlocker::InvisibleUnderlay)
    );
}

#[test]
fn one_pixel_and_one_screenshot_cannot_certify_visible_wallpaper() {
    let mut diagnostic = evidence(Layer::BelowIcons, 303, Some(1), Some(true));
    assert_eq!(
        decide(diagnostic),
        GateDecision::Blocked(GateBlocker::InsufficientMarkerCoverage)
    );
    diagnostic.marker_pixels_during = Some(300);
    diagnostic.marker_samples = 1;
    assert_eq!(
        decide(diagnostic),
        GateDecision::Blocked(GateBlocker::InsufficientTemporalEvidence)
    );
}

#[test]
fn marker_must_disappear_after_own_window_is_destroyed() {
    let mut diagnostic = evidence(Layer::BelowIcons, 303, Some(300), Some(true));
    diagnostic.marker_pixels_after_cleanup = Some(300);
    assert_eq!(
        decide(diagnostic),
        GateDecision::Blocked(GateBlocker::CleanupVisualMismatch)
    );
}

#[test]
fn success_without_d3d11_present_does_not_qualify() {
    assert_eq!(
        decide(evidence(Layer::BelowIcons, 0, Some(300), Some(true))),
        GateDecision::Blocked(GateBlocker::NoSuccessfulPresent)
    );
}

fn recovery() -> HostRecoveryEvidence {
    let previous = HostTopology {
        explorer_pid: 1,
        shell: 2,
        progman: 3,
        defview: 4,
        workerw: 5,
    };
    let replacement = HostTopology {
        explorer_pid: 6,
        shell: 7,
        progman: 8,
        defview: 9,
        workerw: 10,
    };
    let previous_owned_window = NonZeroUsize::new(11).unwrap();
    HostRecoveryEvidence {
        previous,
        previous_owned_window,
        last_loss: TopologyObservation {
            sequence: 20,
            verified: None,
        },
        cleanup: Some(OwnedWindowAbsence {
            sequence: 21,
            window: previous_owned_window,
        }),
        run_topology: TopologyObservation {
            sequence: 22,
            verified: Some(replacement),
        },
        current: TopologyObservation {
            sequence: 23,
            verified: Some(replacement),
        },
        compositor: evidence(Layer::BelowIcons, 303, Some(300), Some(true)),
    }
}

#[test]
fn recovery_requires_confirmed_absence_of_the_old_owned_window() {
    let mut recovery = recovery();
    assert_eq!(decide_recovery(recovery), GateDecision::HostAccepted);
    let mut absence = recovery.cleanup.take().unwrap();
    assert_eq!(
        decide_recovery(recovery),
        GateDecision::Blocked(GateBlocker::CleanupUnverified)
    );
    absence.window = NonZeroUsize::new(12).unwrap();
    recovery.cleanup = Some(absence);
    assert_eq!(
        decide_recovery(recovery),
        GateDecision::Blocked(GateBlocker::CleanupUnverified)
    );
}

#[test]
fn recovery_needs_a_verified_observation_after_loss_and_cleanup() {
    let baseline = recovery();
    for cleanup_sequence in [19, 20, 22, 23] {
        let mut recovery = baseline;
        recovery.cleanup.as_mut().unwrap().sequence = cleanup_sequence;
        assert_eq!(
            decide_recovery(recovery),
            GateDecision::Blocked(GateBlocker::RecoverySequenceUnverified)
        );
    }
    let mut recovery = baseline;
    recovery.last_loss.verified = Some(recovery.previous);
    assert_eq!(
        decide_recovery(recovery),
        GateDecision::Blocked(GateBlocker::RecoverySequenceUnverified)
    );
    recovery.last_loss.verified = None;
    recovery.run_topology.verified = None;
    assert_eq!(
        decide_recovery(recovery),
        GateDecision::Blocked(GateBlocker::RecoveryTopologyUnverified)
    );
    let mut recovery = baseline;
    recovery.last_loss.verified = recovery.run_topology.verified;
    assert_eq!(decide_recovery(recovery), GateDecision::HostAccepted);
    recovery.current.sequence = recovery.run_topology.sequence;
    assert_eq!(
        decide_recovery(recovery),
        GateDecision::Blocked(GateBlocker::RecoverySequenceUnverified)
    );
}

#[test]
fn loss_or_each_shell_identity_change_invalidates_the_run_evidence() {
    let baseline = recovery();
    let verified = baseline.run_topology.verified.unwrap();
    for current in [
        None,
        Some(HostTopology {
            explorer_pid: 19,
            ..verified
        }),
        Some(HostTopology {
            shell: 19,
            ..verified
        }),
        Some(HostTopology {
            progman: 19,
            ..verified
        }),
        Some(HostTopology {
            defview: 19,
            ..verified
        }),
        Some(HostTopology {
            workerw: 19,
            ..verified
        }),
    ] {
        let mut recovery = baseline;
        recovery.current.verified = current;
        assert_eq!(
            decide_recovery(recovery),
            GateDecision::Blocked(GateBlocker::RecoveryTopologyUnverified)
        );
    }
}

#[test]
fn a_new_run_can_use_returned_handles_but_old_evidence_remains_stale() {
    let mut recovery = recovery();
    recovery.run_topology.verified = Some(recovery.previous);
    recovery.current.verified = Some(recovery.previous);
    assert_eq!(decide_recovery(recovery), GateDecision::HostAccepted);
    recovery.run_topology.sequence = 19;
    assert_eq!(
        decide_recovery(recovery),
        GateDecision::Blocked(GateBlocker::RecoverySequenceUnverified)
    );
}

#[test]
fn recovery_still_requires_fresh_visual_icon_and_cleanup_evidence() {
    let mut recovery = recovery();
    recovery.compositor.marker_pixels_during = None;
    assert_eq!(
        decide_recovery(recovery),
        GateDecision::Blocked(GateBlocker::VisualEvidenceMissing)
    );
    recovery.compositor.marker_pixels_during = Some(300);
    recovery.compositor.icons_preserved = None;
    assert_eq!(
        decide_recovery(recovery),
        GateDecision::Blocked(GateBlocker::IconsNotPreserved)
    );
    recovery.compositor.icons_preserved = Some(true);
    recovery.compositor.own_window_destroyed = false;
    assert_eq!(
        decide_recovery(recovery),
        GateDecision::Blocked(GateBlocker::CleanupUnverified)
    );
}
