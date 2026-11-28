//! Opt-in DirectComposition counterpart to probe_desktop_d3d11. No product code.
//! Default inspection creates no HWND, COM device, log file or swapchain.
#[cfg(any(windows, test))]
use yuauy_wallpaper::workerw_probe_options::DesktopTopology;
use yuauy_wallpaper::workerw_probe_options::{Mode, parse_args};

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
struct ClientPosition {
    x: i32,
    y: i32,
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

fn options(args: impl IntoIterator<Item = String>) -> Result<ProbeArgs, &'static str> {
    let mut args: Vec<String> = args.into_iter().collect();
    let client_position = match args.as_slice() {
        [.., flag, x, y] if flag == "--client-position" => {
            let position = ClientPosition::parse(x, y)?;
            args.truncate(args.len() - 3);
            Some(position)
        }
        _ => None,
    };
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

fn main() -> std::process::ExitCode {
    let mode = match options(std::env::args().skip(1)) {
        Ok(mode) => mode,
        Err(message) => {
            eprintln!(
                "REFUSED {message}; use --inspect or --attach-modern [--duration-ms 1..10000] [--layered-alpha 0|128|255] [--above-icon-view] or --attach-modern --duration-ms 1..10000 (--require-existing-workerw [--client-position X Y] | --top-level-below-progman | --top-level-above-progman)"
            );
            return std::process::ExitCode::FAILURE;
        }
    };
    #[cfg(windows)]
    let (code, message) = match probe::run(mode) {
        Ok(message) => (0, message),
        Err(probe::Outcome::Skip(message)) => (2, format!("SKIPPED {message}")),
        Err(probe::Outcome::Fail(message)) => (1, format!("API_FAILED {message}")),
    };
    #[cfg(not(windows))]
    let (code, message) = {
        let _ = mode;
        (
            2,
            "SKIPPED Windows-only; visual_wallpaper=UNVERIFIED".to_owned(),
        )
    };
    println!("{message}");
    std::process::ExitCode::from(code)
}

#[cfg(windows)]
mod probe {
    use super::{
        ClientPosition, PROBE_HEIGHT, PROBE_WIDTH, ProbeArgs, WorkerW, ZLayer, contains,
        require_modern,
    };
    use std::{
        thread,
        time::{Duration, Instant},
    };
    use windows::{
        Win32::{
            Foundation::{COLORREF, ERROR_SUCCESS, HMODULE, HWND, POINT, RECT, SetLastError},
            Graphics::{
                Direct3D::{D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL},
                Direct3D11::{
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice,
                    ID3D11Device, ID3D11DeviceContext, ID3D11RenderTargetView, ID3D11Texture2D,
                },
                DirectComposition::{
                    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget,
                    IDCompositionVisual,
                },
                Dxgi::{
                    Common::{
                        DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
                    },
                    DXGI_ERROR_WAS_STILL_DRAWING, DXGI_PRESENT_DO_NOT_WAIT, DXGI_SCALING_STRETCH,
                    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIAdapter, IDXGIDevice, IDXGIFactory2,
                    IDXGIOutput,
                },
                Gdi::{
                    ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO,
                    MonitorFromRect,
                },
            },
            System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            UI::HiDpi::{
                DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
                SetThreadDpiAwarenessContext,
            },
            UI::WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, DispatchMessageW, FindWindowExW, FindWindowW,
                GA_PARENT, GW_HWNDNEXT, GW_HWNDPREV, GWL_EXSTYLE, GetAncestor, GetClientRect,
                GetLayeredWindowAttributes, GetParent, GetShellWindow, GetWindow, GetWindowLongW,
                GetWindowRect, GetWindowThreadProcessId, HWND_BOTTOM, HWND_TOP, IsWindow,
                IsWindowVisible, LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, MSG, PM_REMOVE,
                PeekMessageW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE,
                SWP_NOZORDER, SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowPos,
                TranslateMessage, WS_CHILD, WS_CLIPSIBLINGS, WS_DISABLED, WS_EX_LAYERED,
                WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
                WS_POPUP,
            },
        },
        core::{Interface, PCWSTR, w},
    };
    use yuauy_wallpaper::workerw_probe_options::{DesktopTopology, Mode};

    pub(super) enum Outcome {
        Skip(String),
        Fail(String),
    }
    fn failure(op: &str, error: windows::core::Error) -> Outcome {
        Outcome::Fail(format!(
            "stage={op} HRESULT=0x{:08x} visual_wallpaper=UNVERIFIED",
            error.code().0 as u32
        ))
    }
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: balanced only after successful CoInitializeEx on this thread.
            unsafe { CoUninitialize() };
        }
    }
    struct OwnedChild {
        hwnd: HWND,
        layer: ZLayer,
        frames: u32,
        last_hr: Option<u32>,
    }
    impl OwnedChild {
        fn destroy(&mut self) -> Result<(), Outcome> {
            if self.hwnd.is_invalid() {
                return Ok(());
            }
            let hwnd = self.hwnd;
            // SAFETY: this guard exclusively owns this thread's test HWND.
            unsafe { DestroyWindow(hwnd) }.map_err(|e| failure("DestroyWindow", e))?;
            if unsafe { IsWindow(Some(hwnd)).as_bool() } {
                return Err(Outcome::Fail("child_cleanup_not_verified".to_owned()));
            }
            self.hwnd = HWND::default();
            println!(
                "CLEANUP path=dcomp_composition_flip_sequential placement={} frames={} last_present_hresult={} {}=true visual_wallpaper=UNVERIFIED requires_live_screenshot=true",
                self.layer.name(),
                self.frames,
                self.last_hr
                    .map_or_else(|| "NOT_RUN".to_owned(), |hr| format!("0x{hr:08x}")),
                if self.layer.is_top_level() {
                    "owned_window_destroyed"
                } else {
                    "child_destroyed"
                }
            );
            Ok(())
        }
    }
    impl Drop for OwnedChild {
        fn drop(&mut self) {
            if let Err(Outcome::Fail(message)) = self.destroy() {
                eprintln!("CLEANUP_FAILED {message}");
            }
        }
    }
    // Interface wrappers Release on every return path. Drop disconnects the tree
    // before its interfaces and the child are released; no unbounded completion wait.
    struct Tree {
        visual: IDCompositionVisual,
        target: IDCompositionTarget,
        device: IDCompositionDevice,
        detached: bool,
    }
    impl Tree {
        fn detach(&mut self) -> windows::core::Result<()> {
            if self.detached {
                return Ok(());
            }
            unsafe {
                self.target.SetRoot(None::<&IDCompositionVisual>)?;
                self.visual.SetContent(None::<&windows::core::IUnknown>)?;
                self.device.Commit()?;
            }
            self.detached = true;
            Ok(())
        }
    }
    impl Drop for Tree {
        fn drop(&mut self) {
            if let Err(error) = self.detach() {
                eprintln!(
                    "CLEANUP_FAILED detach HRESULT=0x{:08x}",
                    error.code().0 as u32
                );
            }
        }
    }
    fn pid(hwnd: HWND) -> u32 {
        let mut result = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut result)) };
        result
    }
    struct Host {
        progman: HWND,
        defview: HWND,
        shell: HWND,
        owner: u32,
        topology: DesktopTopology,
        matches_shell: bool,
        required_workerw: Option<WorkerW<HWND>>,
    }
    fn inspect() -> Result<Host, Outcome> {
        // SAFETY: these queries only read the current desktop; no shell messages.
        let progman = unsafe { FindWindowW(w!("Progman"), None) }
            .map_err(|_| Outcome::Skip("Progman_absent".to_owned()))?;
        let defview = unsafe { FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None) }
            .map_err(|_| Outcome::Skip("direct_DefView_absent".to_owned()))?;
        let owner = pid(progman);
        let shell = unsafe { GetShellWindow() };
        let matches_shell = !shell.is_invalid()
            && owner != 0
            && pid(shell) == owner
            && unsafe { GetParent(progman) }.is_err();
        let topology = DesktopTopology {
            has_progman: true,
            has_defview_child: true,
            has_workerw_child: unsafe { FindWindowExW(Some(progman), None, w!("WorkerW"), None) }
                .is_ok(),
            raised_desktop: unsafe { GetWindowLongW(progman, GWL_EXSTYLE) } as u32
                & WS_EX_NOREDIRECTIONBITMAP.0
                != 0,
            same_icon_owner: owner != 0
                && pid(defview) == owner
                && unsafe { GetParent(defview) }.ok() == Some(progman),
        };
        Ok(Host {
            progman,
            defview,
            shell,
            owner,
            topology,
            matches_shell,
            required_workerw: None,
        })
    }

    fn unique_direct_child(parent: HWND, class: PCWSTR) -> Result<Option<HWND>, &'static str> {
        // A null title restricts this to class lookup without querying window text.
        let find = |after| unsafe {
            SetLastError(ERROR_SUCCESS);
            match FindWindowExW(Some(parent), after, class, None) {
                Ok(hwnd) => Ok(Some(hwnd)),
                Err(error) if error.code().0 == 0 => Ok(None),
                Err(_) => Err("direct_child_query_failed"),
            }
        };
        let first = find(None)?;
        if let Some(hwnd) = first
            && find(Some(hwnd))?.is_some()
        {
            return Err("multiple_direct_children_of_class");
        }
        Ok(first)
    }

    fn bounds(hwnd: HWND) -> Option<[i32; 4]> {
        let mut rect = Default::default();
        unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
        Some([rect.left, rect.top, rect.right, rect.bottom])
    }

    struct PhysicalDpi(DPI_AWARENESS_CONTEXT);

    impl Drop for PhysicalDpi {
        fn drop(&mut self) {
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }

    fn client_bounds(hwnd: HWND) -> Result<[i32; 4], Outcome> {
        let mut rect = RECT::default();
        unsafe { GetClientRect(hwnd, &mut rect) }.map_err(|e| failure("GetClientRect", e))?;
        Ok([rect.left, rect.top, rect.right, rect.bottom])
    }

    fn to_screen(hwnd: HWND, [left, top, right, bottom]: [i32; 4]) -> Result<[i32; 4], Outcome> {
        let mut start = POINT { x: left, y: top };
        let mut end = POINT {
            x: right,
            y: bottom,
        };
        if !unsafe { ClientToScreen(hwnd, &mut start) }.as_bool()
            || !unsafe { ClientToScreen(hwnd, &mut end) }.as_bool()
        {
            return Err(Outcome::Skip("client_to_screen_mapping_failed".to_owned()));
        }
        Ok([start.x, start.y, end.x, end.y])
    }

    fn position_bounds(host: &Host, position: ClientPosition) -> Result<[i32; 4], Outcome> {
        let worker = host
            .required_workerw
            .ok_or_else(|| Outcome::Skip("client_position_requires_verified_WorkerW".to_owned()))?;
        if !position.fits(client_bounds(host.progman)?) {
            return Err(Outcome::Skip(
                "client_position_outside_Progman_client".to_owned(),
            ));
        }
        let client = position
            .rect()
            .ok_or_else(|| Outcome::Skip("invalid_client_position".to_owned()))?;
        let rect = to_screen(host.progman, client)?;
        let [left, top, right, bottom] = rect;
        if right.checked_sub(left) != Some(PROBE_WIDTH)
            || bottom.checked_sub(top) != Some(PROBE_HEIGHT)
            || !worker.rect.is_some_and(|bounds| contains(bounds, rect))
            || !contains(to_screen(worker.hwnd, client_bounds(worker.hwnd)?)?, rect)
        {
            return Err(Outcome::Skip(
                "client_position_size_or_WorkerW_bounds_mismatch".to_owned(),
            ));
        }
        let monitor = unsafe {
            MonitorFromRect(
                &RECT {
                    left,
                    top,
                    right,
                    bottom,
                },
                MONITOR_DEFAULTTONULL,
            )
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if monitor.0.is_null() || !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            return Err(Outcome::Skip(
                "client_position_monitor_unavailable".to_owned(),
            ));
        }
        let bounds = info.rcMonitor;
        if !contains([bounds.left, bounds.top, bounds.right, bounds.bottom], rect) {
            return Err(Outcome::Skip(
                "client_position_crosses_monitor_bounds".to_owned(),
            ));
        }
        Ok(rect)
    }

    fn observe_workerw(host: &Host) -> Result<WorkerW<HWND>, &'static str> {
        if unique_direct_child(host.progman, w!("SHELLDLL_DefView"))? != Some(host.defview) {
            return Err("direct_DefView_changed");
        }
        let hwnd =
            unique_direct_child(host.progman, w!("WorkerW"))?.ok_or("direct_WorkerW_absent")?;
        if !host.topology.has_workerw_child {
            return Err("direct_WorkerW_changed");
        }
        Ok(WorkerW {
            hwnd,
            parent: unsafe { GetAncestor(hwnd, GA_PARENT) },
            owner: pid(hwnd),
            visible: unsafe { IsWindowVisible(hwnd).as_bool() },
            below_defview: is_below(hwnd, host.defview),
            rect: bounds(hwnd),
            progman_rect: bounds(host.progman),
        })
    }

    fn validate(host: &Host, mode: Mode) -> Result<(), Outcome> {
        let now = inspect()?;
        require_modern(mode, now.topology, now.matches_shell)
            .map_err(|e| Outcome::Skip(e.to_owned()))?;
        if now.progman != host.progman || now.defview != host.defview || now.owner != host.owner {
            return Err(Outcome::Skip("Explorer_topology_changed".to_owned()));
        }
        if let Some(workerw) = host.required_workerw
            && (now.shell != host.shell || observe_workerw(&now) != Ok(workerw))
        {
            return Err(Outcome::Skip(
                "required_WorkerW_topology_changed visual_wallpaper=UNVERIFIED".to_owned(),
            ));
        }
        Ok(())
    }

    /// Read sibling order without changing any Explorer-owned HWND.
    fn expected_relative_order(hwnd: HWND, defview: HWND, layer: ZLayer) -> bool {
        let (start, target) = match layer {
            ZLayer::BelowDefView => (defview, hwnd),
            ZLayer::AboveDefView => (hwnd, defview),
            ZLayer::TopLevelBelowProgman => (defview, hwnd),
            ZLayer::TopLevelAboveProgman => (hwnd, defview),
        };
        is_below(target, start)
    }

    fn is_below(hwnd: HWND, anchor: HWND) -> bool {
        let mut current = anchor;
        for _ in 0..128 {
            let Some(next) = (unsafe { GetWindow(current, GW_HWNDNEXT) }).ok() else {
                break;
            };
            if next == anchor {
                break;
            }
            if next == hwnd {
                return true;
            }
            current = next;
        }
        false
    }

    fn validate_owned(
        hwnd: HWND,
        host: &Host,
        layer: ZLayer,
        expected_visible: bool,
    ) -> Result<(), Outcome> {
        let top_level = layer.is_top_level();
        let expected_parent = if top_level { None } else { Some(host.progman) };
        let actual_parent = unsafe { GetParent(hwnd) }.ok();
        let anchor = if top_level {
            host.progman
        } else {
            host.defview
        };
        let parent_ok = actual_parent == expected_parent;
        let order_ok = expected_relative_order(hwnd, anchor, layer)
            && host
                .required_workerw
                .is_none_or(|workerw| is_below(workerw.hwnd, hwnd));
        let visible = unsafe { IsWindowVisible(hwnd).as_bool() };
        if !parent_ok || !order_ok || visible != expected_visible {
            return Err(Outcome::Fail(format!(
                "owned_window_parent_zorder_or_visibility_changed placement={} parent_ok={parent_ok} order_ok={order_ok} visible={visible} expected_visible={expected_visible} actual_parent={actual_parent:?} expected_parent={expected_parent:?} own_prev={:?} own_next={:?} anchor_prev={:?} anchor_next={:?}",
                layer.name(),
                unsafe { GetWindow(hwnd, GW_HWNDPREV) }.ok(),
                unsafe { GetWindow(hwnd, GW_HWNDNEXT) }.ok(),
                unsafe { GetWindow(anchor, GW_HWNDPREV) }.ok(),
                unsafe { GetWindow(anchor, GW_HWNDNEXT) }.ok()
            )));
        }
        Ok(())
    }

    pub(super) fn run(args: ProbeArgs) -> Result<String, Outcome> {
        let _dpi = if args.client_position.is_some() {
            let previous =
                unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
            if previous.0.is_null() {
                return Err(Outcome::Skip("physical_DPI_context_unavailable".to_owned()));
            }
            Some(PhysicalDpi(previous))
        } else {
            None
        };
        let mode = args.mode;
        let layer = args.layer;
        let layered_alpha = args.layered_alpha;
        let mut host = inspect()?;
        let attach_eligible = require_modern(
            Mode::AttachModern { duration_ms: 1 },
            host.topology,
            host.matches_shell,
        )
        .is_ok();
        let workerw_observations = if mode == Mode::Inspect || args.require_existing_workerw {
            let workerw = observe_workerw(&host);
            let verified = workerw
                .ok()
                .filter(|workerw| attach_eligible && workerw.is_usable(host.progman, host.owner));
            let report = format!(
                "has_workerw_child={} workerw={workerw:?} workerw_eligible={}",
                host.topology.has_workerw_child,
                verified.is_some(),
            );
            if args.require_existing_workerw {
                println!("READ_ONLY_WORKERW {report} visual_wallpaper=UNVERIFIED");
                host.required_workerw = Some(verified.ok_or_else(|| {
                    Outcome::Skip(
                        "required_WorkerW_unavailable visual_wallpaper=UNVERIFIED".to_owned(),
                    )
                })?);
            }
            report
        } else {
            String::new()
        };
        if mode == Mode::Inspect {
            return Ok(format!(
                "INSPECT_ONLY raised={} same_icon_owner={} matches_Explorer={} attach_eligible={attach_eligible} {workerw_observations} composition=NOT_RUN visual_wallpaper=UNVERIFIED",
                host.topology.raised_desktop, host.topology.same_icon_owner, host.matches_shell,
            ));
        }
        let duration_ms = require_modern(mode, host.topology, host.matches_shell)
            .map_err(|e| Outcome::Skip(e.to_owned()))?;
        let mut rect = Default::default();
        unsafe { GetWindowRect(host.progman, &mut rect) }
            .map_err(|e| failure("GetWindowRect", e))?;
        if args.client_position.is_none()
            && (rect.right - rect.left < 240 || rect.bottom - rect.top < 220)
        {
            return Err(Outcome::Skip("desktop_too_small".to_owned()));
        }
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .ok()
            .map_err(|e| failure("CoInitializeEx", e))?;
        let _apartment = Apartment;
        validate(&host, mode)?;
        let expected_bounds = args
            .client_position
            .map(|position| position_bounds(&host, position))
            .transpose()?;
        let validate_geometry = |hwnd| -> Result<(), Outcome> {
            if let Some(position) = args.client_position
                && (Some(position_bounds(&host, position)?) != expected_bounds
                    || bounds(hwnd) != expected_bounds)
            {
                return Err(Outcome::Fail(
                    "owned_window_physical_bounds_mismatch".to_owned(),
                ));
            }
            Ok(())
        };
        // Hidden until the composition tree is ready. Layered mode intentionally
        // omits NOREDIRECTIONBITMAP and retains the same DComp WARP visual.
        let top_level = layer.is_top_level();
        let (x, y) = if top_level {
            (rect.left + 12, rect.top + 12)
        } else if let Some(position) = args.client_position {
            (position.x, position.y)
        } else {
            (12, 12)
        };
        let exstyle = WS_EX_NOACTIVATE
            | WS_EX_TRANSPARENT
            | if layered_alpha.is_some() {
                WS_EX_LAYERED
            } else {
                WS_EX_NOREDIRECTIONBITMAP
            };
        let exstyle = if top_level {
            exstyle | WS_EX_TOOLWINDOW
        } else {
            exstyle
        };
        let hwnd = unsafe {
            CreateWindowExW(
                exstyle,
                w!("STATIC"),
                w!("YUAUY DComp WARP diagnostic"),
                if top_level {
                    WS_POPUP | WS_DISABLED
                } else {
                    WS_CHILD | WS_CLIPSIBLINGS | WS_DISABLED
                },
                x,
                y,
                PROBE_WIDTH,
                PROBE_HEIGHT,
                if top_level { None } else { Some(host.progman) },
                None,
                None,
                None,
            )
        }
        .map_err(|e| failure("CreateWindowExW", e))?;
        let mut child = OwnedChild {
            hwnd,
            layer,
            frames: 0,
            last_hr: None,
        };
        let expected_parent = if top_level { None } else { Some(host.progman) };
        if unsafe { GetParent(hwnd) }.ok() != expected_parent {
            return Err(Outcome::Fail(
                "owned_window_initial_parent_mismatch".to_owned(),
            ));
        }
        validate_geometry(hwnd)?;
        let mut layered_readback = "none".to_owned();
        if let Some(alpha) = layered_alpha {
            // Only configure OUR own HWND. Layered children require an explicit
            // opacity/update call before being made visible.
            unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA) }
                .map_err(|e| failure("SetLayeredWindowAttributes_owned_child", e))?;
            let mut read_alpha = 0u8;
            let mut read_flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS::default();
            unsafe {
                GetLayeredWindowAttributes(hwnd, None, Some(&mut read_alpha), Some(&mut read_flags))
            }
            .map_err(|e| failure("GetLayeredWindowAttributes_owned_child", e))?;
            if read_alpha != alpha || read_flags != LWA_ALPHA {
                return Err(Outcome::Fail(format!(
                    "owned_layered_readback_mismatch requested={alpha} read={read_alpha} flags=0x{:x}",
                    read_flags.0
                )));
            }
            layered_readback = format!("alpha={alpha} flags=0x{:x}", read_flags.0);
        }
        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        let mut level = D3D_FEATURE_LEVEL::default();
        unsafe {
            D3D11CreateDevice(
                None::<&IDXGIAdapter>,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                Some(&mut level),
                Some(&mut context),
            )
        }
        .map_err(|e| failure("D3D11CreateDevice_WARP", e))?;
        let device = device.ok_or_else(|| Outcome::Fail("no_D3D_device".to_owned()))?;
        let context = context.ok_or_else(|| Outcome::Fail("no_D3D_context".to_owned()))?;
        let dxgi: IDXGIDevice = device.cast().map_err(|e| failure("IDXGIDevice", e))?;
        let adapter = unsafe { dxgi.GetAdapter() }.map_err(|e| failure("GetAdapter", e))?;
        let factory: IDXGIFactory2 =
            unsafe { adapter.GetParent() }.map_err(|e| failure("IDXGIFactory2", e))?;
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: PROBE_WIDTH as u32,
            Height: PROBE_HEIGHT as u32,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        // No fallback to hardware or HWND blt: failure is evidence about this path.
        let chain =
            unsafe { factory.CreateSwapChainForComposition(&device, &desc, None::<&IDXGIOutput>) }
                .map_err(|e| failure("CreateSwapChainForComposition_WARP", e))?;
        let comp: IDCompositionDevice = unsafe { DCompositionCreateDevice(&dxgi) }
            .map_err(|e| failure("DCompositionCreateDevice", e))?;
        let target = unsafe { comp.CreateTargetForHwnd(hwnd, false) }
            .map_err(|e| failure("CreateTargetForHwnd", e))?;
        let visual = unsafe { comp.CreateVisual() }.map_err(|e| failure("CreateVisual", e))?;
        let mut tree = Tree {
            visual,
            target,
            device: comp,
            detached: false,
        };
        unsafe {
            tree.visual
                .SetContent(&chain)
                .map_err(|e| failure("SetContent", e))?;
            tree.target
                .SetRoot(&tree.visual)
                .map_err(|e| failure("SetRoot", e))?;
            tree.device.Commit().map_err(|e| failure("Commit", e))?;
        }
        let texture: ID3D11Texture2D =
            unsafe { chain.GetBuffer(0) }.map_err(|e| failure("GetBuffer", e))?;
        let mut view: Option<ID3D11RenderTargetView> = None;
        unsafe { device.CreateRenderTargetView(&texture, None, Some(&mut view)) }
            .map_err(|e| failure("CreateRenderTargetView", e))?;
        let view = view.ok_or_else(|| Outcome::Fail("no_render_target".to_owned()))?;
        validate(&host, mode)?;
        // Insertion anchors are read only. SetWindowPos always targets our HWND.
        let insert_after = match layer {
            ZLayer::BelowDefView => host.defview,
            ZLayer::AboveDefView => HWND_TOP,
            // Use the documented global bottom anchor rather than relying on
            // shell HWND-relative insertion, which WindowsEnv normalized above Progman.
            ZLayer::TopLevelBelowProgman => HWND_BOTTOM,
            ZLayer::TopLevelAboveProgman => {
                unsafe { GetWindow(host.progman, GW_HWNDPREV) }.unwrap_or(HWND_TOP)
            }
        };
        let show_now = if host.required_workerw.is_some() {
            SWP_NOACTIVATE | SWP_NOOWNERZORDER
        } else {
            SWP_NOACTIVATE | SWP_SHOWWINDOW
        };
        unsafe {
            SetWindowPos(
                hwnd,
                Some(insert_after),
                x,
                y,
                PROBE_WIDTH,
                PROBE_HEIGHT,
                show_now,
            )
        }
        .map_err(|e| failure("SetWindowPos_owned_window", e))?;
        validate(&host, mode)?;
        if host.required_workerw.is_some() {
            validate_owned(hwnd, &host, layer, false)?;
            validate_geometry(hwnd)?;
            unsafe {
                SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE
                        | SWP_NOSIZE
                        | SWP_NOZORDER
                        | SWP_NOOWNERZORDER
                        | SWP_NOACTIVATE
                        | SWP_SHOWWINDOW,
                )
            }
            .map_err(|e| failure("show_owned_window", e))?;
            validate(&host, mode)?;
        }
        validate_owned(hwnd, &host, layer, true)?;
        validate_geometry(hwnd)?;
        let started = Instant::now();
        let mut frames = 0u32;
        let mut busy = 0u32;
        let mut last_hr = 0u32;
        while started.elapsed() < Duration::from_millis(duration_ms) {
            validate(&host, mode)?;
            validate_owned(hwnd, &host, layer, true)?;
            validate_geometry(hwnd)?;
            // Opaque saturated magenta, distinct from the legacy lime marker.
            unsafe { context.ClearRenderTargetView(&view, &[0.95, 0.03, 0.75, 1.0]) };
            // No blocking vblank wait in this bounded diagnostic; not an FPS test.
            let hr = unsafe { chain.Present(0, DXGI_PRESENT_DO_NOT_WAIT) };
            last_hr = hr.0 as u32;
            child.last_hr = Some(last_hr);
            if hr == DXGI_ERROR_WAS_STILL_DRAWING {
                busy += 1;
            } else {
                hr.ok().map_err(|e| failure("Present", e))?;
                if hr.0 == 0 {
                    frames += 1;
                    child.frames = frames;
                }
            }
            let mut msg = MSG::default();
            while unsafe { PeekMessageW(&mut msg, Some(hwnd), 0, 0, PM_REMOVE).as_bool() } {
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if started.elapsed() >= Duration::from_millis(duration_ms) {
                    break;
                }
            }
            thread::sleep(
                Duration::from_millis(duration_ms)
                    .saturating_sub(started.elapsed())
                    .min(Duration::from_millis(16)),
            );
        }
        validate(&host, mode)?;
        validate_owned(hwnd, &host, layer, true)?;
        validate_geometry(hwnd)?;
        tree.detach().map_err(|e| failure("DetachCommit", e))?;
        drop(view);
        drop(texture);
        drop(tree);
        drop(chain);
        drop(factory);
        drop(adapter);
        drop(dxgi);
        drop(context);
        drop(device);
        validate(&host, mode)?;
        let cleanup = if top_level {
            "owned_window_destroyed"
        } else {
            "child_destroyed"
        };
        child.destroy()?;
        if frames == 0 {
            return Err(Outcome::Fail(format!(
                "no_S_OK_present busy={busy} last_present_hresult=0x{last_hr:08x} {cleanup}=true visual_wallpaper=UNVERIFIED"
            )));
        }
        Ok(format!(
            "API_SUBMISSIONS_ONLY path=dcomp_composition_flip_sequential placement={} layered={} driver=warp feature_level=0x{:x} present_s_ok={frames} busy={busy} last_present_hresult=0x{last_hr:08x} duration_ms={duration_ms} sibling_order_verified=true require_existing_workerw={} parent={} {cleanup}=true visual_wallpaper=UNVERIFIED requires_live_screenshot=true",
            layer.name(),
            layered_readback,
            level.0,
            args.require_existing_workerw,
            if top_level { "NONE" } else { "Progman" }
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(args: &[&str]) -> Result<ProbeArgs, &'static str> {
        options(args.iter().map(|s| (*s).to_owned()))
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
