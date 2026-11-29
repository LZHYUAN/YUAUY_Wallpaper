//! Same-thread DesktopHost diagnostic on a single monotonic deadline.

use super::{
    Apartment, ClientPosition, ExistingWorkerW, LifecycleBounds, Outcome, PhysicalDpi, failure,
};
use crate::{
    app_state::AppCommand,
    render::native::OwnedWin32Window,
    shell::{
        ShellSignal, command_for_signal,
        desktop_host::{DesktopHost, HostError},
    },
};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WAIT_FAILED, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DispatchMessageW, IsWindow, MSG, MWMO_INPUTAVAILABLE,
            MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, QS_ALLINPUT, RegisterClassW,
            RegisterWindowMessageW, TranslateMessage, WM_CLOSE, WM_DISPLAYCHANGE, WM_QUIT,
            WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
        },
    },
    core::{Error, w},
};

use super::super::{LifecycleArgs, readiness::Retry};

const SHELL: u8 = 1;
const DISPLAY: u8 = 2;
const QUIT: u8 = 4;

thread_local! {
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static PENDING: Cell<u8> = const { Cell::new(0) };
}

unsafe extern "system" fn receive(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let event = match message {
        WM_DISPLAYCHANGE => DISPLAY,
        WM_CLOSE => QUIT,
        id if id != 0 && id == TASKBAR_CREATED.get() => SHELL,
        _ => return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    };
    // Sent broadcasts can arrive inside Win32 calls. Defer all host work
    // until control returns to the diagnostic's outer loop.
    PENDING.set(PENDING.get() | event);
    LRESULT(0)
}

fn event_window() -> Result<OwnedWin32Window, Outcome> {
    let class = w!("YUAUY DesktopHost lifecycle notifications");
    let instance = unsafe { GetModuleHandleW(None) }.map_err(|e| failure("GetModuleHandleW", e))?;
    let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    if taskbar_created == 0 {
        return Err(failure("RegisterWindowMessageW", Error::from_thread()));
    }
    TASKBAR_CREATED.set(taskbar_created);
    PENDING.set(0);
    let registered = unsafe {
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(receive),
            hInstance: instance.into(),
            lpszClassName: class,
            ..Default::default()
        })
    };
    if registered == 0 {
        return Err(failure("RegisterClassW", Error::from_thread()));
    }
    // Hidden top-level window so it can receive both broadcasts. It has no
    // Explorer parent and remains available after an attached child is lost.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
            None,
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }
    .map_err(|e| failure("CreateWindowExW_lifecycle_events", e))?;
    unsafe { OwnedWin32Window::from_new_owned_hwnd(hwnd) }
        .map_err(|e| Outcome::Fail(format!("stage=own_lifecycle_event_window {e}")))
}

fn pump(deadline: Instant) -> u8 {
    let mut msg = MSG::default();
    while Instant::now() < deadline
        && unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() }
    {
        if msg.message == WM_QUIT {
            return QUIT;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    PENDING.replace(0)
}

fn host_outcome(error: HostError<Outcome>) -> Outcome {
    match error {
        HostError::Discovery(outcome)
        | HostError::Validation(outcome)
        | HostError::Attach(outcome)
        | HostError::Frame(outcome) => outcome,
        HostError::Release(outcome) => Outcome::Fail(format!("stage=host_release {outcome:?}")),
    }
}

#[derive(Default)]
struct Progress {
    attachments: u32,
    presented_generation: u32,
    presented_attachments: u32,
    simulated_generation: Option<u32>,
    attached_at_exit: bool,
}

impl Progress {
    fn reconcile(
        &mut self,
        host: &mut DesktopHost<ExistingWorkerW>,
        command: AppCommand,
        source: &str,
    ) -> Result<(), Outcome> {
        println!(
            "HOST_EVENT command={command:?} source={source} previous_topology={:?}",
            host.active_topology()
        );
        host.handle_command(command).map_err(host_outcome)?;
        if let Some(topology) = host.active_topology() {
            self.attachments += 1;
            println!(
                "HOST_ATTACHED generation={} topology={topology:?}",
                self.attachments
            );
        } else if command != AppCommand::Tick {
            println!("HOST_DETACHED reason=no_eligible_topology");
        }
        Ok(())
    }
}

fn run_loop(
    host: &mut DesktopHost<ExistingWorkerW>,
    deadline: Instant,
    simulate_at: Instant,
    mut simulated_event: Option<AppCommand>,
) -> Result<Progress, Outcome> {
    let mut progress = Progress::default();
    let mut retry = Retry::default();
    progress.reconcile(host, AppCommand::Start, "startup")?;
    if host.active_topology().is_none() {
        retry.arm(Instant::now());
    }

    let mut next_frame = Instant::now();
    while Instant::now() < deadline {
        let events = pump(deadline);
        if events & QUIT != 0 || Instant::now() >= deadline {
            break;
        }
        for (flag, signal) in [
            (SHELL, ShellSignal::ExplorerRestart),
            (DISPLAY, ShellSignal::DisplayChanged),
        ] {
            if events & flag != 0 && PENDING.get() & QUIT == 0 && Instant::now() < deadline {
                progress.reconcile(host, command_for_signal(signal), "windows_notification")?;
                next_frame = Instant::now();
                if host.active_topology().is_some() {
                    retry.clear();
                } else {
                    retry.arm(next_frame);
                }
            }
        }
        if PENDING.get() != 0 {
            continue;
        }
        if host.active_topology().is_none() && retry.take_due(Instant::now(), deadline) {
            progress.reconcile(host, AppCommand::Tick, "readiness_retry")?;
            if host.active_topology().is_some() {
                retry.clear();
                next_frame = Instant::now();
            }
        }
        if PENDING.get() != 0 {
            continue;
        }
        if let Some(command) = simulated_event
            && progress.presented_generation == progress.attachments
            && host.active_topology().is_some()
            && (simulate_at..deadline).contains(&Instant::now())
        {
            // A simulated command exercises a single rebind. Readiness waits
            // are armed only by startup or observations of the real desktop.
            simulated_event = None;
            progress.reconcile(host, command, "simulated_event")?;
            progress.simulated_generation = host.active_topology().map(|_| progress.attachments);
            next_frame = Instant::now();
        }
        if let Some(topology) = host.active_topology()
            && (next_frame..deadline).contains(&Instant::now())
        {
            let frame = host
                .with_verified_surface(|surface| {
                    let interrupted = || Instant::now() >= deadline || PENDING.get() != 0;
                    if interrupted() {
                        return Ok(None);
                    }
                    surface.clear_marker();
                    if interrupted() {
                        return Ok(None);
                    }
                    let (hwnd, hr) = surface.present_marker()?;
                    Ok(surface.record_present(hr)?.then_some(hwnd))
                })
                .map_err(host_outcome)?
                .flatten();
            if let Some(hwnd) = frame
                && progress.presented_generation != progress.attachments
            {
                println!(
                    "HOST_PRESENT generation={} hwnd={hwnd:?} driver=warp HRESULT=0x00000000 topology={topology:?}",
                    progress.attachments
                );
                progress.presented_generation = progress.attachments;
                progress.presented_attachments += 1;
            }
            if host.active_topology().is_none() {
                println!("HOST_DETACHED reason=sampled_invalidation prior_topology={topology:?}");
                retry.arm(Instant::now());
            }
            next_frame = Instant::now() + Duration::from_millis(16);
        }

        // A synchronous notification received during host work must be
        // processed before blocking. Detached runs can also wake for an armed
        // readiness retry, always within the same final deadline.
        if PENDING.get() != 0 {
            continue;
        }
        let mut wake = retry.wake_before(deadline).unwrap_or(deadline);
        if host.active_topology().is_some() {
            wake = wake.min(next_frame);
            if simulated_event.is_some() && Instant::now() < simulate_at {
                wake = wake.min(simulate_at);
            }
        }
        let remaining = wake.saturating_duration_since(Instant::now());
        let millis = remaining.as_nanos().div_ceil(1_000_000) as u32;
        if unsafe { MsgWaitForMultipleObjectsEx(None, millis, QS_ALLINPUT, MWMO_INPUTAVAILABLE) }
            == WAIT_FAILED
        {
            return Err(failure("MsgWaitForMultipleObjectsEx", Error::from_thread()));
        }
    }
    progress.attached_at_exit = host.active_topology().is_some();
    Ok(progress)
}

pub(in super::super) fn run_lifecycle(args: LifecycleArgs) -> Result<String, Outcome> {
    let started = Instant::now();
    let duration = Duration::from_millis(args.duration_ms);
    let deadline = started + duration;
    let position = Some(
        args.client_position
            .unwrap_or(ClientPosition { x: 12, y: 12 }),
    );
    let _dpi = PhysicalDpi::enter(position)?;
    let _apartment = Apartment::enter()?;
    let listener = event_window()?;
    let mut adapter = ExistingWorkerW::new(args.duration_ms, position, None)?;
    adapter.lifecycle = Some(LifecycleBounds {
        deadline,
        invalidated: Default::default(),
    });
    let mut host = DesktopHost::new(adapter);
    println!(
        "HOST_LIFECYCLE_START pid={} duration_ms={}",
        std::process::id(),
        args.duration_ms
    );

    let result = run_loop(
        &mut host,
        deadline,
        started + duration / 2,
        args.simulated_event,
    );
    println!("HOST_EVENT command=Quit source=diagnostic_exit");
    let quit = host.handle_command(AppCommand::Quit).map_err(host_outcome);
    drop(host);
    let listener_hwnd = listener.hwnd();
    drop(listener);
    if unsafe { IsWindow(Some(listener_hwnd)).as_bool() } {
        return Err(Outcome::Fail(
            "lifecycle_event_window_cleanup_unverified".to_owned(),
        ));
    }
    quit?;
    println!("HOST_QUIT cleanup_verified=true listener_destroyed=true");
    let progress = result?;
    if progress.attachments == 0 {
        return Err(Outcome::Skip(
            "host_lifecycle_initial_topology_unavailable".to_owned(),
        ));
    }
    if !progress.attached_at_exit {
        return Err(Outcome::Skip("host_lifecycle_ended_detached".to_owned()));
    }
    if progress.presented_attachments == 0
        || progress.presented_attachments != progress.attachments
        || (args.simulated_event.is_some() && progress.simulated_generation.is_none())
    {
        return Err(Outcome::Fail(
            "host_lifecycle_missing_required_present_or_rebind".to_owned(),
        ));
    }
    Ok(format!(
        "HOST_LIFECYCLE_API_SUBMISSIONS_ONLY attachments={} last_presented_generation={} simulated_generation={:?} duration_ms={} visual_wallpaper=UNVERIFIED",
        progress.attachments,
        progress.presented_generation,
        progress.simulated_generation,
        args.duration_ms,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

    #[test]
    fn owned_listener_captures_sent_and_queued_events_on_the_owning_thread() {
        use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

        let listener = event_window().unwrap();
        let hwnd = listener.hwnd();
        unsafe {
            SendMessageW(hwnd, TASKBAR_CREATED.get(), None, None);
            PostMessageW(Some(hwnd), WM_DISPLAYCHANGE, WPARAM(0), LPARAM(0)).unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(1);
        assert_eq!(pump(deadline), SHELL | DISPLAY);
        assert_eq!(pump(deadline), 0);
        unsafe { SendMessageW(hwnd, WM_CLOSE, None, None) };
        assert_eq!(pump(deadline), QUIT);
        assert!(unsafe { IsWindow(Some(hwnd)).as_bool() });
        drop(listener);
        assert!(!unsafe { IsWindow(Some(hwnd)).as_bool() });
    }
}
