//! Opt-in DirectComposition counterpart to probe_desktop_d3d11. No product code.
//! Default inspection creates no HWND, COM device, log file or swapchain.
#[cfg(any(windows, test))]
use crate::workerw_probe_options::DesktopTopology;
use crate::workerw_probe_options::{Mode, parse_args};
use crate::{
    app_state::AppCommand,
    shell::{ShellSignal, command_for_signal},
};

#[cfg(any(windows, test))]
mod readiness;

/// Placement experiments reuse the same DirectComposition WARP visual.
/// Only owned windows are created, positioned and destroyed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ZLayer {
    BelowDefView,
    AboveDefView,
    TopLevelBelowProgman,
    TopLevelAboveProgman,
}

const PROBE_WIDTH: i32 = 220;
const PROBE_HEIGHT: i32 = 190;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientPosition {
    pub x: i32,
    pub y: i32,
}

impl ClientPosition {
    fn parse(x: &str, y: &str) -> Result<Self, &'static str> {
        fn coordinate(value: &str) -> Option<i32> {
            if !value.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            value.parse().ok()
        }
        let invalid = "--client-position requires two nonnegative decimal client coordinates";
        let position = Self {
            x: coordinate(x).ok_or(invalid)?,
            y: coordinate(y).ok_or(invalid)?,
        };
        position
            .rect()
            .ok_or("--client-position rectangle overflows")?;
        Ok(position)
    }

    fn rect(self) -> Option<[i32; 4]> {
        if self.x < 0 || self.y < 0 {
            return None;
        }
        Some([
            self.x,
            self.y,
            self.x.checked_add(PROBE_WIDTH)?,
            self.y.checked_add(PROBE_HEIGHT)?,
        ])
    }

    #[cfg(any(windows, test))]
    fn fits(self, bounds: [i32; 4]) -> bool {
        self.rect().is_some_and(|rect| contains(bounds, rect))
    }
}

#[cfg(any(windows, test))]
fn contains([left, top, right, bottom]: [i32; 4], inner: [i32; 4]) -> bool {
    left <= inner[0] && top <= inner[1] && right >= inner[2] && bottom >= inner[3]
}

impl ZLayer {
    const fn is_top_level(self) -> bool {
        matches!(
            self,
            Self::TopLevelBelowProgman | Self::TopLevelAboveProgman
        )
    }

    #[cfg(windows)]
    const fn name(self) -> &'static str {
        match self {
            Self::BelowDefView => "below_defview",
            Self::AboveDefView => "above_defview",
            Self::TopLevelBelowProgman => "top_level_below_progman",
            Self::TopLevelAboveProgman => "top_level_above_progman",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ProbeArgs {
    mode: Mode,
    layer: ZLayer,
    layered_alpha: Option<u8>,
    require_existing_workerw: bool,
    client_position: Option<ClientPosition>,
}

fn take_client_position(args: &mut Vec<String>) -> Result<Option<ClientPosition>, &'static str> {
    Ok(match args.as_slice() {
        [.., flag, x, y] if flag == "--client-position" => {
            let position = ClientPosition::parse(x, y)?;
            args.truncate(args.len() - 3);
            Some(position)
        }
        _ => None,
    })
}

fn options(args: impl IntoIterator<Item = String>) -> Result<ProbeArgs, &'static str> {
    let mut args: Vec<String> = args.into_iter().collect();
    let client_position = take_client_position(&mut args)?;
    let mut top_level = None;
    let mut require_existing_workerw = false;
    let mut remaining = Vec::new();
    for arg in args {
        let placement = match arg.as_str() {
            "--top-level-below-progman" => Some(ZLayer::TopLevelBelowProgman),
            "--top-level-above-progman" => Some(ZLayer::TopLevelAboveProgman),
            "--require-existing-workerw" => {
                if std::mem::replace(&mut require_existing_workerw, true) {
                    return Err("--require-existing-workerw cannot repeat");
                }
                continue;
            }
            _ => None,
        };
        if let Some(placement) = placement {
            if top_level.replace(placement).is_some() {
                return Err("top-level placement modes are mutually exclusive and cannot repeat");
            }
        } else {
            remaining.push(arg);
        }
    }
    args = remaining;
    if client_position.is_some() && !require_existing_workerw {
        return Err("--client-position requires --require-existing-workerw");
    }
    if require_existing_workerw
        && (args.first().is_none_or(|arg| arg != "--attach-modern")
            || !args.iter().any(|arg| arg == "--duration-ms")
            || args.iter().any(|arg| arg == "--above-icon-view")
            || top_level.is_some())
    {
        return Err(
            "--require-existing-workerw requires below-DefView --attach-modern --duration-ms 1..10000",
        );
    }
    if top_level.is_some()
        && (args
            .iter()
            .any(|arg| arg == "--above-icon-view" || arg == "--layered-alpha")
            || args.first().is_none_or(|arg| arg != "--attach-modern")
            || !args.iter().any(|arg| arg == "--duration-ms"))
    {
        return Err(
            "top-level placement requires --attach-modern --duration-ms 1..10000 and forbids child diagnostics",
        );
    }
    // The above-icon-view control is deliberately accepted only as the final
    // token on an explicitly bounded modern attach command.
    let layer = if args.last().is_some_and(|arg| arg == "--above-icon-view") {
        args.pop();
        ZLayer::AboveDefView
    } else {
        ZLayer::BelowDefView
    };
    let layered_alpha = if args.len() >= 2 && args[args.len() - 2] == "--layered-alpha" {
        let value = args.pop().ok_or("missing layered alpha value")?;
        args.pop();
        match value.as_str() {
            "0" => Some(0),
            "128" => Some(128),
            "255" => Some(255),
            _ => return Err("--layered-alpha must be 0, 128, or 255"),
        }
    } else {
        None
    };
    let layer = top_level.unwrap_or(layer);
    match parse_args(args)? {
        Mode::Attach { .. } => Err("legacy --attach is forbidden; use --attach-modern"),
        Mode::Inspect
            if layer == ZLayer::AboveDefView || layer.is_top_level() || layered_alpha.is_some() =>
        {
            Err("diagnostic flags require explicit --attach-modern")
        }
        mode => Ok(ProbeArgs {
            mode,
            layer,
            layered_alpha,
            require_existing_workerw,
            client_position,
        }),
    }
}

#[derive(Debug, PartialEq, Eq)]
struct LifecycleArgs {
    duration_ms: u64,
    simulated_event: Option<AppCommand>,
    client_position: Option<ClientPosition>,
}

fn lifecycle_options(mut args: Vec<String>) -> Result<LifecycleArgs, &'static str> {
    let client_position = take_client_position(&mut args)?;
    let [_, duration_flag, duration, rest @ ..] = args.as_slice() else {
        return Err("host lifecycle requires an explicit duration");
    };
    if duration_flag != "--duration-ms" {
        return Err("host lifecycle requires --duration-ms first");
    }
    let Mode::AttachModern { duration_ms } =
        parse_args(["--attach-modern", duration_flag, duration])?
    else {
        unreachable!("fixed modern attach mode");
    };
    let simulated_event = match rest {
        [] => None,
        [flag, event] if flag == "--simulate-event" => {
            Some(command_for_signal(match event.as_str() {
                "shell" => ShellSignal::ExplorerRestart,
                "display" => ShellSignal::DisplayChanged,
                _ => return Err("--simulate-event requires shell or display"),
            }))
        }
        _ => return Err("unexpected host lifecycle argument"),
    };
    Ok(LifecycleArgs {
        duration_ms,
        simulated_event,
        client_position,
    })
}

enum Invocation {
    Probe(ProbeArgs),
    Lifecycle(LifecycleArgs),
}

#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WorkerW<Handle> {
    hwnd: Handle,
    parent: Handle,
    owner: u32,
    visible: bool,
    below_defview: bool,
    rect: Option<[i32; 4]>,
    progman_rect: Option<[i32; 4]>,
}

#[cfg(any(windows, test))]
impl<Handle: PartialEq> WorkerW<Handle> {
    fn is_usable(&self, progman: Handle, explorer_pid: u32) -> bool {
        let (Some([left, top, right, bottom]), Some([p_left, p_top, p_right, p_bottom])) =
            (self.rect, self.progman_rect)
        else {
            return false;
        };
        explorer_pid != 0
            && self.owner == explorer_pid
            && self.parent == progman
            && self.visible
            && self.below_defview
            && left.max(p_left) < right.min(p_right)
            && top.max(p_top) < bottom.min(p_bottom)
    }
}

#[cfg(any(windows, test))]
fn require_modern(
    mode: Mode,
    topology: DesktopTopology,
    matches_shell: bool,
) -> Result<u64, &'static str> {
    match mode {
        Mode::AttachModern { duration_ms }
            if (1..=10_000).contains(&duration_ms)
                && topology.has_progman
                && topology.has_defview_child
                && topology.raised_desktop
                && topology.same_icon_owner
                && matches_shell =>
        {
            Ok(duration_ms)
        }
        _ => Err(
            "explicit bounded modern opt-in and raised Progman/DefView matching Explorer required",
        ),
    }
}

pub fn run_cli(args: impl IntoIterator<Item = String>) -> std::process::ExitCode {
    let args: Vec<String> = args.into_iter().collect();
    let lifecycle = args.first().is_some_and(|arg| arg == "--host-lifecycle");
    let parsed = if lifecycle {
        lifecycle_options(args).map(Invocation::Lifecycle)
    } else {
        options(args).map(Invocation::Probe)
    };
    let mode = match parsed {
        Ok(mode) => mode,
        Err(message) if lifecycle => {
            eprintln!(
                "REFUSED {message}; use --host-lifecycle --duration-ms 1..10000 [--simulate-event shell|display] [--client-position X Y]"
            );
            return std::process::ExitCode::FAILURE;
        }
        Err(message) => {
            eprintln!(
                "REFUSED {message}; use --inspect or --attach-modern [--duration-ms 1..10000] [--layered-alpha 0|128|255] [--above-icon-view] or --attach-modern --duration-ms 1..10000 (--require-existing-workerw [--client-position X Y] | --top-level-below-progman | --top-level-above-progman)"
            );
            return std::process::ExitCode::FAILURE;
        }
    };
    #[cfg(windows)]
    let (code, message) = match match mode {
        Invocation::Probe(args) => native::run(args),
        Invocation::Lifecycle(args) => native::run_lifecycle(args),
    } {
        Ok(message) => (0, message),
        Err(native::Outcome::Skip(message)) => (2, format!("SKIPPED {message}")),
        Err(native::Outcome::Fail(message)) => (1, format!("API_FAILED {message}")),
    };
    #[cfg(not(windows))]
    let (code, message) = {
        match mode {
            Invocation::Probe(_args) => {}
            Invocation::Lifecycle(_args) => {}
        }
        (
            2,
            "SKIPPED Windows-only; visual_wallpaper=UNVERIFIED".to_owned(),
        )
    };
    println!("{message}");
    std::process::ExitCode::from(code)
}

#[cfg(windows)]
pub mod native;

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(args: &[&str]) -> Result<ProbeArgs, &'static str> {
        options(args.iter().map(|s| (*s).to_owned()))
    }

    #[test]
    fn lifecycle_requires_its_own_bounded_opt_in_and_explicit_simulation() {
        let parse_lifecycle =
            |args: &[&str]| lifecycle_options(args.iter().map(|arg| (*arg).to_owned()).collect());
        let base = ["--host-lifecycle", "--duration-ms", "10000"];
        assert_eq!(parse_lifecycle(&base).unwrap().simulated_event, None);
        for (event, command) in [
            ("shell", AppCommand::ShellRestart),
            ("display", AppCommand::DisplayChanged),
        ] {
            let mut args = base.to_vec();
            args.extend(["--simulate-event", event, "--client-position", "128", "64"]);
            assert_eq!(
                parse_lifecycle(&args),
                Ok(LifecycleArgs {
                    duration_ms: 10_000,
                    simulated_event: Some(command),
                    client_position: Some(ClientPosition { x: 128, y: 64 }),
                })
            );
            assert!(parse(&args).is_err());
        }
        assert!(parse_lifecycle(&["--host-lifecycle"]).is_err());
        for duration in ["0", "10001"] {
            assert!(parse_lifecycle(&["--host-lifecycle", "--duration-ms", duration]).is_err());
        }
        for extra in [
            &["--attach-modern"][..],
            &["--require-existing-workerw"],
            &["--above-icon-view"],
            &["--simulate-event", "loss"],
            &["--simulate-event", "shell", "--simulate-event", "display"],
        ] {
            let mut args = base.to_vec();
            args.extend(extra);
            assert!(parse_lifecycle(&args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn explicit_client_position_requires_guarded_attach() {
        let guarded = [
            "--attach-modern",
            "--duration-ms",
            "3000",
            "--require-existing-workerw",
        ];
        assert_eq!(parse(&guarded).unwrap().client_position, None);
        let with_position = [&guarded[..], &["--client-position", "1024", "0"]].concat();
        assert_eq!(
            parse(&with_position).unwrap().client_position,
            Some(ClientPosition { x: 1024, y: 0 })
        );
        for prefix in [
            &[][..],
            &["--inspect"],
            &[
                "--attach",
                "--duration-ms",
                "3000",
                "--require-existing-workerw",
            ],
            &["--attach-modern", "--require-existing-workerw"],
            &["--attach-modern", "--duration-ms", "3000"],
            &[&guarded[..], &["--above-icon-view"]].concat(),
            &[&guarded[..], &["--top-level-below-progman"]].concat(),
            &[&guarded[..], &["--top-level-above-progman"]].concat(),
        ] {
            assert!(parse(&[prefix, &["--client-position", "0", "0"]].concat()).is_err());
        }
        for suffix in [
            &["--client-position"][..],
            &["--client-position", "0"],
            &["--client-position", "-1", "0"],
            &["--client-position", "0", "-1"],
            &["--client-position", "1.5", "0"],
            &["--client-position", "0", "NaN"],
            &["--client-position", "", "0"],
            &["--client-position", "2147483648", "0"],
            &["--client-position", "2147483428", "0"],
            &["--client-position", "0", "2147483458"],
            &["--client-position", "0", "0", "--client-position", "1", "1"],
        ] {
            assert!(
                parse(&[&guarded[..], suffix].concat()).is_err(),
                "{suffix:?}"
            );
        }
    }

    #[test]
    fn explicit_client_position_requires_full_client_fit() {
        let position = ClientPosition { x: 1024, y: 890 };
        assert_eq!(position.rect(), Some([1024, 890, 1244, 1080]));
        assert!(position.fits([0, 0, 1920, 1080]));
        assert!(!position.fits([0, 0, 1920, 1079]));
        assert!(!position.fits([0, 0, 1243, 1080]));
        assert!(!position.fits([1025, 0, 1920, 1080]));
        assert!(
            ClientPosition {
                x: i32::MAX - 220,
                y: i32::MAX - 190
            }
            .rect()
            .is_some()
        );
        assert!(ClientPosition { x: i32::MAX, y: 0 }.rect().is_none());
        assert!(ClientPosition { x: 0, y: i32::MAX }.rect().is_none());
        assert!(ClientPosition { x: 0, y: -1 }.rect().is_none());
    }
    fn eligible() -> DesktopTopology {
        DesktopTopology {
            has_progman: true,
            has_defview_child: true,
            has_workerw_child: false,
            raised_desktop: true,
            same_icon_owner: true,
        }
    }
    #[test]
    fn existing_workerw_requires_explicit_bounded_below_defview_attach() {
        let flag = "--require-existing-workerw";
        for duration in ["1", "10000"] {
            let args = parse(&["--attach-modern", "--duration-ms", duration, flag]).unwrap();
            assert_eq!(args.layer, ZLayer::BelowDefView);
            assert!(args.require_existing_workerw);
            assert_eq!(
                args.mode,
                Mode::AttachModern {
                    duration_ms: duration.parse().unwrap()
                }
            );
        }
        assert!(
            parse(&[
                "--attach-modern",
                "--duration-ms",
                "100",
                flag,
                "--layered-alpha",
                "255"
            ])
            .is_ok()
        );
        for args in [
            vec![flag],
            vec!["--inspect", flag],
            vec!["--attach-modern", flag],
            vec!["--attach-modern", "--duration-ms", flag],
            vec!["--attach-modern", "--duration-ms", "0", flag],
            vec!["--attach-modern", "--duration-ms", "10001", flag],
            vec!["--attach", "--duration-ms", "100", flag],
            vec!["--attach-modern", "--duration-ms", "100", flag, flag],
            vec![
                "--attach-modern",
                "--duration-ms",
                "100",
                flag,
                "--above-icon-view",
            ],
            vec![
                "--attach-modern",
                "--duration-ms",
                "100",
                flag,
                "--top-level-below-progman",
            ],
            vec![
                "--attach-modern",
                "--duration-ms",
                "100",
                flag,
                "--top-level-above-progman",
            ],
        ] {
            assert!(parse(&args).is_err(), "unexpectedly accepted {args:?}");
        }
    }
    #[test]
    fn workerw_must_match_parent_owner_visibility_geometry_and_order() {
        let worker = WorkerW {
            hwnd: 30,
            parent: 10,
            owner: 40,
            visible: true,
            below_defview: true,
            rect: Some([-200, 0, 100, 300]),
            progman_rect: Some([-200, 0, 500, 400]),
        };
        assert!(worker.is_usable(10, 40));
        assert!(!worker.is_usable(11, 40));
        assert!(!worker.is_usable(10, 41));
        assert!(!WorkerW { owner: 0, ..worker }.is_usable(10, 0));
        assert!(
            !WorkerW {
                visible: false,
                ..worker
            }
            .is_usable(10, 40)
        );
        assert!(
            !WorkerW {
                below_defview: false,
                ..worker
            }
            .is_usable(10, 40)
        );
        for rect in [None, Some([0, 0, 0, 300]), Some([500, 0, 600, 300])] {
            assert!(!WorkerW { rect, ..worker }.is_usable(10, 40));
        }
    }
    #[test]
    fn safe_default_and_duration_boundaries() {
        assert_eq!(
            parse(&[]),
            Ok(ProbeArgs {
                mode: Mode::Inspect,
                layer: ZLayer::BelowDefView,
                layered_alpha: None,
                require_existing_workerw: false,
                client_position: None,
            })
        );
        assert_eq!(
            parse(&["--inspect"]),
            Ok(ProbeArgs {
                mode: Mode::Inspect,
                layer: ZLayer::BelowDefView,
                layered_alpha: None,
                require_existing_workerw: false,
                client_position: None,
            })
        );
        assert_eq!(
            parse(&["--attach-modern"]),
            Ok(ProbeArgs {
                mode: Mode::AttachModern { duration_ms: 3000 },
                layer: ZLayer::BelowDefView,
                layered_alpha: None,
                require_existing_workerw: false,
                client_position: None,
            })
        );
        assert_eq!(
            parse(&[
                "--attach-modern",
                "--duration-ms",
                "5000",
                "--above-icon-view"
            ]),
            Ok(ProbeArgs {
                mode: Mode::AttachModern { duration_ms: 5000 },
                layer: ZLayer::AboveDefView,
                layered_alpha: None,
                require_existing_workerw: false,
                client_position: None,
            })
        );
        for alpha in ["0", "128", "255"] {
            assert_eq!(
                parse(&[
                    "--attach-modern",
                    "--duration-ms",
                    "100",
                    "--layered-alpha",
                    alpha
                ]),
                Ok(ProbeArgs {
                    mode: Mode::AttachModern { duration_ms: 100 },
                    layer: ZLayer::BelowDefView,
                    layered_alpha: Some(alpha.parse::<u8>().unwrap()),
                    require_existing_workerw: false,
                    client_position: None,
                })
            );
        }
        assert_eq!(
            parse(&[
                "--attach-modern",
                "--layered-alpha",
                "128",
                "--above-icon-view"
            ]),
            Ok(ProbeArgs {
                mode: Mode::AttachModern { duration_ms: 3000 },
                layer: ZLayer::AboveDefView,
                layered_alpha: Some(128),
                require_existing_workerw: false,
                client_position: None,
            })
        );
        for duration in ["1", "10000"] {
            assert!(parse(&["--attach-modern", "--duration-ms", duration]).is_ok());
        }
        for args in [
            vec!["--attach"],
            vec!["--inspect", "--attach-modern"],
            vec!["--duration-ms", "100"],
            vec!["--attach-modern", "--duration-ms"],
            vec!["--attach-modern", "--request-workerw"],
            vec!["--attach-modern", "--attach-modern"],
            vec!["--inspect", "--above-icon-view"],
            vec!["--inspect", "--layered-alpha", "255"],
            vec!["--layered-alpha", "255"],
            vec!["--attach-modern", "--layered-alpha", "1"],
            vec!["--attach-modern", "--layered-alpha", "127"],
            vec!["--attach-modern", "--layered-alpha", "256"],
            vec![
                "--attach-modern",
                "--layered-alpha",
                "255",
                "--layered-alpha",
                "255",
            ],
            vec!["--above-icon-view"],
            vec![
                "--attach-modern",
                "--above-icon-view",
                "--duration-ms",
                "100",
            ],
            vec!["--attach-modern", "--above-icon-view", "--above-icon-view"],
        ] {
            assert!(parse(&args).is_err(), "{args:?}");
        }
        for duration in ["0", "10001", "-1", "NaN", "1.5", "18446744073709551616"] {
            assert!(parse(&["--attach-modern", "--duration-ms", duration]).is_err());
        }
        assert!(parse(&["--attach-modern", "--duration-ms", "1", "extra"]).is_err());
    }
    #[test]
    fn top_level_modes_require_exclusive_explicit_bounded_opt_in() {
        let flags = ["--top-level-below-progman", "--top-level-above-progman"];
        for flag in flags {
            for args in [
                vec![flag],
                vec!["--inspect", flag],
                vec!["--attach", "--duration-ms", "100", flag],
                vec!["--attach-modern", flag],
                vec!["--attach-modern", "--duration-ms", flag],
                vec!["--attach-modern", "--duration-ms", "100", flag, flag],
                vec![
                    "--attach-modern",
                    "--duration-ms",
                    "100",
                    flag,
                    "--above-icon-view",
                ],
                vec![
                    "--attach-modern",
                    "--duration-ms",
                    "100",
                    "--above-icon-view",
                    flag,
                ],
            ] {
                assert!(parse(&args).is_err(), "{args:?}");
            }
            for duration in ["0", "10001", "-1", "NaN", "1.5", "18446744073709551616"] {
                assert!(parse(&["--attach-modern", "--duration-ms", duration, flag]).is_err());
            }
            for alpha in ["0", "128", "255"] {
                assert!(
                    parse(&[
                        "--attach-modern",
                        "--duration-ms",
                        "100",
                        flag,
                        "--layered-alpha",
                        alpha
                    ])
                    .is_err()
                );
                assert!(
                    parse(&[
                        "--attach-modern",
                        "--duration-ms",
                        "100",
                        "--layered-alpha",
                        alpha,
                        flag
                    ])
                    .is_err()
                );
            }
        }
        for order in [flags, [flags[1], flags[0]]] {
            assert!(
                parse(&[
                    "--attach-modern",
                    "--duration-ms",
                    "100",
                    order[0],
                    order[1]
                ])
                .is_err()
            );
        }
    }

    #[test]
    fn accepts_both_top_level_placements_at_duration_boundaries() {
        for (flag, layer) in [
            ("--top-level-below-progman", ZLayer::TopLevelBelowProgman),
            ("--top-level-above-progman", ZLayer::TopLevelAboveProgman),
        ] {
            for duration in ["1", "10000"] {
                let expected = Ok(ProbeArgs {
                    mode: Mode::AttachModern {
                        duration_ms: duration.parse().unwrap(),
                    },
                    layer,
                    layered_alpha: None,
                    require_existing_workerw: false,
                    client_position: None,
                });
                assert_eq!(
                    parse(&["--attach-modern", "--duration-ms", duration, flag]),
                    expected
                );
                assert_eq!(
                    parse(&["--attach-modern", flag, "--duration-ms", duration]),
                    expected
                );
            }
        }
    }

    #[test]
    fn refuses_unsafe_modes_and_topologies() {
        let mode = Mode::AttachModern { duration_ms: 10 };
        assert_eq!(require_modern(mode, eligible(), true), Ok(10));
        for invalid in [
            Mode::Inspect,
            Mode::Attach { duration_ms: 10 },
            Mode::AttachModern { duration_ms: 0 },
            Mode::AttachModern { duration_ms: 10001 },
        ] {
            assert!(require_modern(invalid, eligible(), true).is_err());
        }
        assert!(require_modern(mode, eligible(), false).is_err());
        for field in 0..4 {
            let mut topology = eligible();
            match field {
                0 => topology.has_progman = false,
                1 => topology.has_defview_child = false,
                2 => topology.raised_desktop = false,
                _ => topology.same_icon_owner = false,
            }
            assert!(require_modern(mode, topology, true).is_err());
        }
    }
}
