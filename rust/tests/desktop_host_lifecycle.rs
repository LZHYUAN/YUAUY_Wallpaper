use std::{cell::RefCell, collections::VecDeque, rc::Rc};

use yuauy_wallpaper::{
    app_state::AppCommand,
    desktop_host_gate::HostTopology,
    shell::{
        ShellSignal, command_for_signal,
        desktop_host::{DesktopHost, DesktopHostAdapter, HostError},
    },
};

const OLD: HostTopology = HostTopology {
    explorer_pid: 1,
    shell: 10,
    progman: 10,
    defview: 11,
    workerw: 12,
};
const NEW: HostTopology = HostTopology {
    explorer_pid: 2,
    ..OLD
};
type Failure = &'static str;

#[derive(Debug, PartialEq, Eq)]
enum Call {
    Discover,
    Validate(u32),
    Attach(HostTopology),
    Frame(u32),
    Release(u32),
    Drop(u32),
}

#[derive(Default)]
struct Fake {
    calls: Rc<RefCell<Vec<Call>>>,
    discoveries: VecDeque<Result<Option<HostTopology>, Failure>>,
    validations: VecDeque<Result<bool, Failure>>,
    releases: VecDeque<Result<(), Failure>>,
    attachments: VecDeque<Result<(), Failure>>,
    next_surface: u32,
}

struct Surface {
    id: u32,
    calls: Rc<RefCell<Vec<Call>>>,
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.calls.borrow_mut().push(Call::Drop(self.id));
    }
}

impl DesktopHostAdapter for Fake {
    type Surface = Surface;
    type Error = Failure;

    fn discover_existing(&mut self) -> Result<Option<HostTopology>, Failure> {
        self.calls.borrow_mut().push(Call::Discover);
        self.discoveries.pop_front().expect("unexpected discovery")
    }

    fn validate_owned(&mut self, surface: &Surface, _: HostTopology) -> Result<bool, Failure> {
        self.calls.borrow_mut().push(Call::Validate(surface.id));
        self.validations.pop_front().expect("unexpected validation")
    }

    fn attach_owned(&mut self, topology: HostTopology) -> Result<Surface, Failure> {
        self.calls.borrow_mut().push(Call::Attach(topology));
        self.attachments.pop_front().unwrap_or(Ok(()))?;
        self.next_surface += 1;
        Ok(Surface {
            id: self.next_surface,
            calls: self.calls.clone(),
        })
    }

    fn release_owned(&mut self, surface: &mut Surface) -> Result<(), Failure> {
        self.calls.borrow_mut().push(Call::Release(surface.id));
        self.releases.pop_front().unwrap_or(Ok(()))
    }
}

#[test]
fn missing_and_malformed_topologies_never_attach() {
    let fake = Fake {
        discoveries: [
            Ok(None),
            Ok(Some(HostTopology { workerw: 0, ..OLD })),
            Ok(Some(HostTopology {
                workerw: OLD.defview,
                ..OLD
            })),
            Ok(Some(OLD)),
        ]
        .into(),
        ..Fake::default()
    };
    let calls = fake.calls.clone();
    let mut host = DesktopHost::new(fake);
    for command in [
        AppCommand::Start,
        AppCommand::Tick,
        AppCommand::DisplayChanged,
    ] {
        host.handle_command(command).unwrap();
        assert_eq!(host.active_topology(), None);
    }
    host.handle_command(AppCommand::ShellRestart).unwrap();
    assert_eq!(host.active_topology(), Some(OLD));
    assert_eq!(
        *calls.borrow(),
        [
            Call::Discover,
            Call::Discover,
            Call::Discover,
            Call::Discover,
            Call::Attach(OLD)
        ]
    );
}

#[test]
fn tick_keeps_a_valid_surface_then_recovers_after_observed_loss() {
    let fake = Fake {
        discoveries: [Ok(Some(OLD)), Ok(Some(OLD)), Ok(None), Ok(Some(OLD))].into(),
        validations: [Ok(true)].into(),
        ..Fake::default()
    };
    let calls = fake.calls.clone();
    let mut host = DesktopHost::new(fake);
    let tick = command_for_signal(ShellSignal::SlideshowDeadline);
    for command in [AppCommand::Start, tick] {
        host.handle_command(command).unwrap();
        assert_eq!(host.active_topology(), Some(OLD));
    }
    host.handle_command(tick).unwrap();
    assert_eq!(host.active_topology(), None);
    host.handle_command(tick).unwrap();
    assert_eq!(host.active_topology(), Some(OLD));
    assert_eq!(
        *calls.borrow(),
        [
            Call::Discover,
            Call::Attach(OLD),
            Call::Discover,
            Call::Validate(1),
            Call::Discover,
            Call::Release(1),
            Call::Drop(1),
            Call::Discover,
            Call::Attach(OLD),
        ]
    );
}

#[test]
fn changed_topology_is_rediscovered_after_release() {
    let fake = Fake {
        discoveries: [Ok(Some(OLD)), Ok(Some(NEW)), Ok(None), Ok(Some(NEW))].into(),
        ..Fake::default()
    };
    let calls = fake.calls.clone();
    let mut host = DesktopHost::new(fake);
    host.handle_command(AppCommand::Start).unwrap();
    host.handle_command(AppCommand::Tick).unwrap();
    assert_eq!(host.active_topology(), None);
    host.handle_command(AppCommand::Tick).unwrap();
    assert_eq!(host.active_topology(), Some(NEW));
    assert_eq!(
        *calls.borrow(),
        [
            Call::Discover,
            Call::Attach(OLD),
            Call::Discover,
            Call::Release(1),
            Call::Drop(1),
            Call::Discover,
            Call::Discover,
            Call::Attach(NEW),
        ]
    );
}

#[test]
fn restart_and_display_change_invalidate_even_identical_handles() {
    let fake = Fake {
        discoveries: [Ok(Some(OLD)); 3].into(),
        ..Fake::default()
    };
    let calls = fake.calls.clone();
    let mut host = DesktopHost::new(fake);
    host.handle_command(AppCommand::Start).unwrap();
    for signal in [ShellSignal::ExplorerRestart, ShellSignal::DisplayChanged] {
        host.handle_command(command_for_signal(signal)).unwrap();
        assert_eq!(host.active_topology(), Some(OLD));
    }
    host.handle_command(command_for_signal(ShellSignal::ExitRequested))
        .unwrap();
    for command in [
        AppCommand::Quit,
        AppCommand::Start,
        AppCommand::ShellRestart,
        AppCommand::Tick,
    ] {
        host.handle_command(command).unwrap();
        assert_eq!(host.active_topology(), None);
    }
    assert_eq!(
        *calls.borrow(),
        [
            Call::Discover,
            Call::Attach(OLD),
            Call::Release(1),
            Call::Drop(1),
            Call::Discover,
            Call::Attach(OLD),
            Call::Release(2),
            Call::Drop(2),
            Call::Discover,
            Call::Attach(OLD),
            Call::Release(3),
            Call::Drop(3),
        ]
    );
}

#[test]
fn lost_owned_surface_is_replaced_only_after_fresh_discovery() {
    let fake = Fake {
        discoveries: [Ok(Some(OLD)), Ok(Some(OLD)), Ok(Some(NEW))].into(),
        validations: [Ok(false)].into(),
        ..Fake::default()
    };
    let calls = fake.calls.clone();
    let mut host = DesktopHost::new(fake);
    host.handle_command(AppCommand::Start).unwrap();
    host.handle_command(AppCommand::Tick).unwrap();
    assert_eq!(host.active_topology(), Some(NEW));
    assert_eq!(
        *calls.borrow(),
        [
            Call::Discover,
            Call::Attach(OLD),
            Call::Discover,
            Call::Validate(1),
            Call::Release(1),
            Call::Drop(1),
            Call::Discover,
            Call::Attach(NEW),
        ]
    );
}

#[test]
fn discovery_validation_and_attachment_errors_leave_no_active_surface() {
    let fake = Fake {
        discoveries: [
            Ok(Some(OLD)),
            Err("scan"),
            Ok(Some(OLD)),
            Ok(Some(OLD)),
            Ok(Some(OLD)),
        ]
        .into(),
        validations: [Err("surface")].into(),
        attachments: [Ok(()), Ok(()), Err("attach")].into(),
        ..Fake::default()
    };
    let calls = fake.calls.clone();
    let mut host = DesktopHost::new(fake);
    host.handle_command(AppCommand::Start).unwrap();
    assert_eq!(
        host.handle_command(AppCommand::Tick),
        Err(HostError::Discovery("scan"))
    );
    assert_eq!(host.active_topology(), None);
    host.handle_command(AppCommand::Tick).unwrap();
    assert_eq!(
        host.handle_command(AppCommand::Tick),
        Err(HostError::Validation("surface"))
    );
    assert_eq!(host.active_topology(), None);
    assert_eq!(
        host.handle_command(AppCommand::Tick),
        Err(HostError::Attach("attach"))
    );
    assert_eq!(host.active_topology(), None);
    assert_eq!(
        *calls.borrow(),
        [
            Call::Discover,
            Call::Attach(OLD),
            Call::Discover,
            Call::Release(1),
            Call::Drop(1),
            Call::Discover,
            Call::Attach(OLD),
            Call::Discover,
            Call::Validate(2),
            Call::Release(2),
            Call::Drop(2),
            Call::Discover,
            Call::Attach(OLD),
        ]
    );
}

#[test]
fn failed_release_blocks_discovery_and_quit_can_retry_cleanup() {
    let fake = Fake {
        discoveries: [Ok(Some(OLD)), Ok(Some(NEW))].into(),
        releases: [Err("restart"), Err("tick"), Ok(()), Err("quit"), Ok(())].into(),
        ..Fake::default()
    };
    let calls = fake.calls.clone();
    let mut host = DesktopHost::new(fake);
    host.handle_command(AppCommand::Start).unwrap();
    for (command, error) in [
        (AppCommand::ShellRestart, "restart"),
        (AppCommand::Tick, "tick"),
    ] {
        assert_eq!(host.handle_command(command), Err(HostError::Release(error)));
        assert_eq!(host.active_topology(), None);
    }
    host.handle_command(AppCommand::Tick).unwrap();
    assert_eq!(host.active_topology(), Some(NEW));
    assert_eq!(
        host.handle_command(AppCommand::Quit),
        Err(HostError::Release("quit"))
    );
    host.handle_command(AppCommand::Tick).unwrap();
    assert_eq!(host.active_topology(), None);
    host.handle_command(AppCommand::Quit).unwrap();
    assert_eq!(
        *calls.borrow(),
        [
            Call::Discover,
            Call::Attach(OLD),
            Call::Release(1),
            Call::Release(1),
            Call::Release(1),
            Call::Drop(1),
            Call::Discover,
            Call::Attach(NEW),
            Call::Release(2),
            Call::Release(2),
            Call::Drop(2),
        ]
    );
}

#[test]
fn dropping_manager_releases_via_the_surface_guard() {
    let fake = Fake {
        discoveries: [Ok(Some(OLD))].into(),
        ..Fake::default()
    };
    let calls = fake.calls.clone();
    let mut host = DesktopHost::new(fake);
    host.handle_command(AppCommand::Start).unwrap();
    drop(host);
    assert_eq!(
        *calls.borrow(),
        [Call::Discover, Call::Attach(OLD), Call::Drop(1)]
    );
}

#[test]
fn explicit_events_present_on_fresh_owned_surfaces_even_with_the_same_topology() {
    let fake = Fake {
        discoveries: [Ok(Some(OLD)); 3].into(),
        validations: [Ok(true); 3].into(),
        ..Fake::default()
    };
    let calls = fake.calls.clone();
    let mut host = DesktopHost::new(fake);
    for (command, id) in [
        (AppCommand::Start, 1),
        (command_for_signal(ShellSignal::ExplorerRestart), 2),
        (command_for_signal(ShellSignal::DisplayChanged), 3),
    ] {
        host.handle_command(command).unwrap();
        assert_eq!(
            host.with_verified_surface(|surface| {
                surface.calls.borrow_mut().push(Call::Frame(surface.id));
                Ok(surface.id)
            }),
            Ok(Some(id))
        );
    }
    host.handle_command(AppCommand::Quit).unwrap();
    assert_eq!(
        host.with_verified_surface(|_| panic!("frame after quit")),
        Ok(None::<()>)
    );
    assert_eq!(
        *calls.borrow(),
        [
            Call::Discover,
            Call::Attach(OLD),
            Call::Validate(1),
            Call::Frame(1),
            Call::Release(1),
            Call::Drop(1),
            Call::Discover,
            Call::Attach(OLD),
            Call::Validate(2),
            Call::Frame(2),
            Call::Release(2),
            Call::Drop(2),
            Call::Discover,
            Call::Attach(OLD),
            Call::Validate(3),
            Call::Frame(3),
            Call::Release(3),
            Call::Drop(3),
        ]
    );
}

#[test]
fn stale_surface_is_hidden_from_frames_even_when_release_needs_a_retry() {
    let fake = Fake {
        discoveries: [Ok(Some(OLD)), Ok(Some(NEW))].into(),
        validations: [Ok(false), Ok(true)].into(),
        releases: [Err("busy"), Ok(())].into(),
        ..Fake::default()
    };
    let calls = fake.calls.clone();
    let mut host = DesktopHost::new(fake);
    host.handle_command(AppCommand::Start).unwrap();
    let reject = |_: &Surface| -> Result<(), Failure> { panic!("stale guard reached frame") };
    assert_eq!(
        host.with_verified_surface(reject),
        Err(HostError::Release("busy"))
    );
    assert_eq!(host.active_topology(), None);
    assert_eq!(host.with_verified_surface(reject), Ok(None));
    host.handle_command(AppCommand::ShellRestart).unwrap();
    assert_eq!(
        host.with_verified_surface(|surface| {
            assert_eq!(surface.id, 2);
            Err::<(), _>("failed after verification")
        }),
        Err(HostError::Frame("failed after verification"))
    );
    assert_eq!(host.with_verified_surface(reject), Ok(None));
    assert_eq!(
        *calls.borrow(),
        [
            Call::Discover,
            Call::Attach(OLD),
            Call::Validate(1),
            Call::Release(1),
            Call::Release(1),
            Call::Drop(1),
            Call::Discover,
            Call::Attach(NEW),
            Call::Validate(2),
            Call::Release(2),
            Call::Drop(2),
        ]
    );
}
