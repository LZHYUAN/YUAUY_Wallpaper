//! Existing-WorkerW DirectComposition adapter and one-shot probe driver.

use super::{
    ClientPosition, PROBE_HEIGHT, PROBE_WIDTH, ProbeArgs, WorkerW, ZLayer, contains,
    readiness::InvalidatedTopologies, require_modern,
};
use crate::{
    desktop_host_gate::HostTopology,
    shell::desktop_host::DesktopHostAdapter,
    workerw_probe_options::{DesktopTopology, Mode},
};
use std::{
    cell::Cell,
    marker::PhantomData,
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

mod lifecycle;
pub(super) use lifecycle::run_lifecycle;
use windows::{
    Win32::{
        Foundation::{
            COLORREF, ERROR_SUCCESS, GetLastError, HMODULE, HWND, POINT, RECT, SetLastError,
        },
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
                IDXGIOutput, IDXGISwapChain1,
            },
            Gdi::{
                ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO,
                MonitorFromRect,
            },
        },
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        System::Threading::GetCurrentThreadId,
        UI::HiDpi::{
            DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            SetThreadDpiAwarenessContext,
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, DispatchMessageW, FindWindowExW, FindWindowW,
            GA_PARENT, GW_HWNDNEXT, GW_HWNDPREV, GWL_EXSTYLE, GWLP_USERDATA, GetAncestor,
            GetClientRect, GetLayeredWindowAttributes, GetParent, GetShellWindow, GetWindow,
            GetWindowLongPtrW, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId,
            HWND_BOTTOM, HWND_TOP, IsWindowVisible, LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA,
            MSG, PM_REMOVE, PeekMessageW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER,
            SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetLayeredWindowAttributes,
            SetWindowLongPtrW, SetWindowPos, TranslateMessage, WS_CHILD, WS_CLIPSIBLINGS,
            WS_DISABLED, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
            WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
    core::{Interface, PCWSTR, w},
};

#[derive(Debug)]
pub enum Outcome {
    Skip(String),
    Fail(String),
}
fn failure(op: &str, error: windows::core::Error) -> Outcome {
    Outcome::Fail(format!(
        "stage={op} HRESULT=0x{:08x} visual_wallpaper=UNVERIFIED",
        error.code().0 as u32
    ))
}
struct Apartment(PhantomData<Rc<()>>);
impl Apartment {
    fn enter() -> Result<Self, Outcome> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .ok()
            .map_err(|e| failure("CoInitializeEx", e))?;
        Ok(Self(PhantomData))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: balanced only after successful CoInitializeEx on this thread.
        unsafe { CoUninitialize() };
    }
}
struct OwnedChild {
    hwnd: HWND,
    token: Box<u8>,
    layer: ZLayer,
    frames: Cell<u32>,
    last_hr: Cell<Option<u32>>,
}
impl OwnedChild {
    // The caller must pass the exact HWND just created on this thread.
    unsafe fn track(hwnd: HWND, layer: ZLayer) -> Result<Self, Outcome> {
        let mut child = Self {
            hwnd,
            token: Box::new(0),
            layer,
            frames: Cell::new(0),
            last_hr: Cell::new(None),
        };
        if !child.on_current_thread() {
            child.hwnd = HWND::default();
            return Err(Outcome::Skip(
                "owned_window_instance_absent visual_wallpaper=UNVERIFIED".to_owned(),
            ));
        }
        // GWLP_USERDATA starts at zero and is reserved for the window's creator.
        // Both calls are synchronous and installation precedes message dispatch.
        let installed = unsafe {
            SetLastError(ERROR_SUCCESS);
            let empty =
                GetWindowLongPtrW(hwnd, GWLP_USERDATA) == 0 && GetLastError() == ERROR_SUCCESS;
            if empty {
                SetLastError(ERROR_SUCCESS);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, child.cookie()) == 0
                    && GetLastError() == ERROR_SUCCESS
                    && child.is_current()
            } else {
                false
            }
        };
        if !installed {
            // The creation path still owns this HWND before the first dispatch.
            let can_destroy = child.on_current_thread();
            child.hwnd = HWND::default();
            if can_destroy {
                unsafe { DestroyWindow(hwnd) }.map_err(|e| failure("DestroyWindow", e))?;
            }
            return Err(Outcome::Fail(
                "owned_window_identity_install_failed visual_wallpaper=UNVERIFIED".to_owned(),
            ));
        }
        Ok(child)
    }

    fn cookie(&self) -> isize {
        // The allocation gives every live guard a distinct, nonzero value.
        std::ptr::from_ref(self.token.as_ref()).addr() as isize
    }

    fn on_current_thread(&self) -> bool {
        unsafe { GetWindowThreadProcessId(self.hwnd, None) == GetCurrentThreadId() }
    }

    fn is_current(&self) -> bool {
        self.on_current_thread()
            && unsafe { GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) } == self.cookie()
    }

    fn live_hwnd(&self) -> Result<HWND, Outcome> {
        self.is_current().then_some(self.hwnd).ok_or_else(|| {
            Outcome::Skip("owned_window_instance_absent visual_wallpaper=UNVERIFIED".to_owned())
        })
    }

    fn destroy(&mut self) -> Result<(), Outcome> {
        if self.hwnd.is_invalid() {
            return Ok(());
        }
        if self.is_current() {
            // If destruction reenters the window procedure, verify the instance
            // again before deciding whether it still needs cleanup.
            let result = unsafe { DestroyWindow(self.hwnd) };
            if self.is_current() {
                result.map_err(|e| failure("DestroyWindow", e))?;
                return Err(Outcome::Fail("child_cleanup_not_verified".to_owned()));
            }
        }
        self.hwnd = HWND::default();
        println!(
            "CLEANUP path=dcomp_composition_flip_sequential placement={} frames={} last_present_hresult={} {}=true visual_wallpaper=UNVERIFIED requires_live_screenshot=true",
            self.layer.name(),
            self.frames.get(),
            self.last_hr
                .get()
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
#[derive(Clone, Copy)]
struct Host {
    progman: HWND,
    defview: HWND,
    shell: HWND,
    owner: u32,
    topology: DesktopTopology,
    matches_shell: bool,
    required_workerw: Option<WorkerW<HWND>>,
}

impl Host {
    fn existing_topology(&self) -> Option<HostTopology> {
        Some(HostTopology {
            explorer_pid: self.owner,
            shell: self.shell.0.addr(),
            progman: self.progman.0.addr(),
            defview: self.defview.0.addr(),
            workerw: self.required_workerw?.hwnd.0.addr(),
        })
    }

    fn observe_existing_workerw(&mut self) -> Result<WorkerW<HWND>, &'static str> {
        let observation = observe_workerw(self);
        self.required_workerw = observation.ok().filter(|worker| {
            require_modern(
                Mode::AttachModern { duration_ms: 1 },
                self.topology,
                self.matches_shell,
            )
            .is_ok()
                && worker.is_usable(self.progman, self.owner)
        });
        observation
    }

    fn workerw_report(&self, observation: Result<WorkerW<HWND>, &'static str>) -> String {
        format!(
            "has_workerw_child={} workerw={observation:?} workerw_eligible={}",
            self.topology.has_workerw_child,
            self.required_workerw.is_some(),
        )
    }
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

impl PhysicalDpi {
    fn enter(position: Option<ClientPosition>) -> Result<Option<Self>, Outcome> {
        if position.is_none() {
            return Ok(None);
        }
        let previous =
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        if previous.0.is_null() {
            return Err(Outcome::Skip("physical_DPI_context_unavailable".to_owned()));
        }
        Ok(Some(Self(previous)))
    }
}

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
    let hwnd = unique_direct_child(host.progman, w!("WorkerW"))?.ok_or("direct_WorkerW_absent")?;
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

/// A diagnostic adapter for an already-existing raised desktop. Discovery pins
/// the validated shell HWNDs and WorkerW geometry for the next attachment.
/// The caller drives the lifecycle on one Win32 thread.
pub struct ExistingWorkerW {
    args: ProbeArgs,
    observed: Option<Host>,
    lifecycle: Option<LifecycleBounds>,
}

struct LifecycleBounds {
    deadline: Instant,
    invalidated: InvalidatedTopologies,
}

impl ExistingWorkerW {
    pub fn new(
        duration_ms: u64,
        position: Option<ClientPosition>,
        layered_alpha: Option<u8>,
    ) -> Result<Self, Outcome> {
        if !(1..=10_000).contains(&duration_ms) {
            return Err(Outcome::Skip(
                "explicit bounded modern opt-in required".to_owned(),
            ));
        }
        Ok(Self {
            args: ProbeArgs {
                mode: Mode::AttachModern { duration_ms },
                layer: ZLayer::BelowDefView,
                layered_alpha,
                require_existing_workerw: true,
                client_position: position,
            },
            observed: None,
            lifecycle: None,
        })
    }

    fn discover(&mut self, report: bool) -> Result<HostTopology, Outcome> {
        self.observed = None;
        let _dpi = PhysicalDpi::enter(self.args.client_position)?;
        let mut host = inspect()?;
        let workerw = host.observe_existing_workerw();
        if report {
            println!(
                "READ_ONLY_WORKERW {} visual_wallpaper=UNVERIFIED",
                host.workerw_report(workerw)
            );
        }
        let topology = host.existing_topology().ok_or_else(|| {
            Outcome::Skip("required_WorkerW_unavailable visual_wallpaper=UNVERIFIED".to_owned())
        })?;
        self.observed = Some(host);
        Ok(topology)
    }
}

impl DesktopHostAdapter for ExistingWorkerW {
    type Surface = DiagnosticSurface;
    type Error = Outcome;

    fn discover_existing(&mut self) -> Result<Option<HostTopology>, Outcome> {
        let previous = self.observed.and_then(|host| host.existing_topology());
        if self
            .lifecycle
            .as_ref()
            .is_some_and(|run| Instant::now() >= run.deadline)
        {
            return Ok(None);
        }
        let mut eligible = match self.discover(false) {
            Ok(topology) => Some(topology),
            Err(Outcome::Skip(_)) => None,
            Err(error) => return Err(error),
        };
        if let Some(run) = &mut self.lifecycle {
            // A notification alone can leave the same topology eligible.
            // Retire the old identity only when discovery observes a change.
            if let Some(previous) = previous
                && eligible != Some(previous)
            {
                run.invalidated.record(previous);
            }
            eligible = eligible.filter(|&topology| run.invalidated.allows(topology));
            if eligible.is_none() {
                self.observed = None;
            }
            println!("HOST_DISCOVERY eligible_topology={eligible:?}");
        }
        Ok(eligible)
    }

    fn attach_owned(&mut self, topology: HostTopology) -> Result<DiagnosticSurface, Outcome> {
        let deadline = self.lifecycle.as_ref().map(|run| run.deadline);
        check_attach_deadline(deadline)?;
        let _dpi = PhysicalDpi::enter(self.args.client_position)?;
        let host = self
            .observed
            .filter(|host| host.existing_topology() == Some(topology))
            .ok_or_else(|| {
                Outcome::Skip(
                    "required_WorkerW_topology_changed visual_wallpaper=UNVERIFIED".to_owned(),
                )
            })?;
        attach(host, self.args, deadline)
    }

    fn validate_owned(
        &mut self,
        surface: &DiagnosticSurface,
        topology: HostTopology,
    ) -> Result<bool, Outcome> {
        let _dpi = PhysicalDpi::enter(surface.position)?;
        if surface.host.existing_topology() == Some(topology) {
            match surface.validate(true) {
                Ok(()) => return Ok(true),
                Err(Outcome::Skip(_)) => {}
                Err(error) => return Err(error),
            }
        }
        if let Some(run) = &mut self.lifecycle {
            run.invalidated.record(topology);
        }
        Ok(false)
    }

    fn release_owned(&mut self, surface: &mut DiagnosticSurface) -> Result<(), Outcome> {
        surface.release()
    }
}

struct Composition {
    view: ID3D11RenderTargetView,
    _texture: ID3D11Texture2D,
    tree: Tree,
    chain: IDXGISwapChain1,
    _factory: IDXGIFactory2,
    _adapter: IDXGIAdapter,
    _dxgi: IDXGIDevice,
    context: ID3D11DeviceContext,
    _device: ID3D11Device,
    level: D3D_FEATURE_LEVEL,
}

impl Composition {
    fn new(child: &OwnedChild, host: &Host, mode: Mode) -> Result<Self, Outcome> {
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
        if host.required_workerw.is_some() {
            validate(host, mode)?;
        }
        let target = unsafe { comp.CreateTargetForHwnd(child.live_hwnd()?, false) }
            .map_err(|e| failure("CreateTargetForHwnd", e))?;
        let visual = unsafe { comp.CreateVisual() }.map_err(|e| failure("CreateVisual", e))?;
        let tree = Tree {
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
        Ok(Self {
            view,
            _texture: texture,
            tree,
            chain,
            _factory: factory,
            _adapter: adapter,
            _dxgi: dxgi,
            context,
            _device: device,
            level,
        })
    }
}

/// Owns the graphics resources, HWND and STA reference on the creating thread.
pub struct DiagnosticSurface {
    // Drop all COM interfaces and the HWND before balancing CoInitializeEx.
    composition: Option<Composition>,
    child: OwnedChild,
    _apartment: Apartment,
    host: Host,
    mode: Mode,
    position: Option<ClientPosition>,
    expected_bounds: Option<[i32; 4]>,
    layered_readback: String,
}

impl DiagnosticSurface {
    fn validate(&self, visible: bool) -> Result<(), Outcome> {
        validate(&self.host, self.mode)?;
        let hwnd = self.child.live_hwnd()?;
        validate_owned(hwnd, &self.host, self.child.layer, visible)?;
        validate_geometry(hwnd, &self.host, self.position, self.expected_bounds)
    }

    fn present(&self) -> Result<(HWND, windows::core::HRESULT), Outcome> {
        self.validate(true)?;
        self.clear_marker();
        self.present_marker()
    }

    fn clear_marker(&self) {
        let composition = self.composition.as_ref().expect("surface is attached");
        // Opaque saturated magenta, distinct from the legacy lime marker.
        unsafe {
            composition
                .context
                .ClearRenderTargetView(&composition.view, &[0.95, 0.03, 0.75, 1.0])
        };
    }

    fn present_marker(&self) -> Result<(HWND, windows::core::HRESULT), Outcome> {
        let composition = self.composition.as_ref().expect("surface is attached");
        let hwnd = self.child.live_hwnd()?;
        // No blocking vblank wait in this bounded diagnostic.
        let hr = unsafe { composition.chain.Present(0, DXGI_PRESENT_DO_NOT_WAIT) };
        Ok((hwnd, hr))
    }

    fn record_present(&self, hr: windows::core::HRESULT) -> Result<bool, Outcome> {
        self.child.last_hr.set(Some(hr.0 as u32));
        if hr == DXGI_ERROR_WAS_STILL_DRAWING {
            return Ok(false);
        }
        hr.ok().map_err(|e| failure("Present", e))?;
        if hr.0 == 0 {
            self.child.frames.set(self.child.frames.get() + 1);
        }
        Ok(hr.0 == 0)
    }

    fn detach_composition(&mut self) -> Result<(), Outcome> {
        if let Some(composition) = &mut self.composition {
            composition
                .tree
                .detach()
                .map_err(|e| failure("DetachCommit", e))?;
            self.composition = None;
        }
        Ok(())
    }

    fn release(&mut self) -> Result<(), Outcome> {
        // The child still needs cleanup if a lost host makes DComp detach fail.
        let already_absent = !self.child.is_current();
        let detached = self.detach_composition();
        if detached.is_err() {
            self.composition = None;
        }
        self.child.destroy()?;
        if already_absent { Ok(()) } else { detached }
    }
}

fn validate_geometry(
    hwnd: HWND,
    host: &Host,
    position: Option<ClientPosition>,
    expected_bounds: Option<[i32; 4]>,
) -> Result<(), Outcome> {
    let mapped_bounds = position
        .map(|position| position_bounds(host, position))
        .transpose()?;
    if (position.is_some() && mapped_bounds != expected_bounds)
        || (expected_bounds.is_some() && bounds(hwnd) != expected_bounds)
    {
        return Err(Outcome::Fail(
            "owned_window_physical_bounds_mismatch".to_owned(),
        ));
    }
    Ok(())
}

fn check_attach_deadline(deadline: Option<Instant>) -> Result<(), Outcome> {
    if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
        return Err(Outcome::Skip(
            "host_lifecycle_deadline_during_attach".to_owned(),
        ));
    }
    Ok(())
}

fn attach(
    host: Host,
    args: ProbeArgs,
    deadline: Option<Instant>,
) -> Result<DiagnosticSurface, Outcome> {
    let mode = args.mode;
    let layer = args.layer;
    let layered_alpha = args.layered_alpha;
    let mut rect = Default::default();
    unsafe { GetWindowRect(host.progman, &mut rect) }.map_err(|e| failure("GetWindowRect", e))?;
    if args.client_position.is_none()
        && (rect.right - rect.left < 240 || rect.bottom - rect.top < 220)
    {
        return Err(Outcome::Skip("desktop_too_small".to_owned()));
    }
    let apartment = Apartment::enter()?;
    validate(&host, mode)?;
    let expected_bounds = args
        .client_position
        .map(|position| position_bounds(&host, position))
        .transpose()?;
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
    if host.required_workerw.is_some() {
        validate(&host, mode)?;
    }
    check_attach_deadline(deadline)?;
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
    // SAFETY: CreateWindowExW returned this thread's newly created STATIC HWND.
    let child = unsafe { OwnedChild::track(hwnd, layer) }?;
    let hwnd = child.live_hwnd()?;
    let expected_parent = if top_level { None } else { Some(host.progman) };
    if unsafe { GetParent(hwnd) }.ok() != expected_parent {
        return Err(Outcome::Fail(
            "owned_window_initial_parent_mismatch".to_owned(),
        ));
    }
    validate_geometry(hwnd, &host, args.client_position, expected_bounds)?;
    let mut layered_readback = "none".to_owned();
    if let Some(alpha) = layered_alpha {
        // Only configure OUR own HWND. Layered children require an explicit
        // opacity/update call before being made visible.
        unsafe { SetLayeredWindowAttributes(child.live_hwnd()?, COLORREF(0), alpha, LWA_ALPHA) }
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
    let composition = Composition::new(&child, &host, mode)?;
    validate(&host, mode)?;
    let hwnd = child.live_hwnd()?;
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
    let expected_bounds = if host.required_workerw.is_some() && args.client_position.is_none() {
        Some(
            bounds(child.live_hwnd()?)
                .ok_or_else(|| Outcome::Fail("owned_window_physical_bounds_mismatch".to_owned()))?,
        )
    } else {
        expected_bounds
    };
    let surface = DiagnosticSurface {
        composition: Some(composition),
        child,
        _apartment: apartment,
        host,
        mode,
        position: args.client_position,
        expected_bounds,
        layered_readback,
    };
    if surface.host.required_workerw.is_some() {
        surface.validate(false)?;
        let hwnd = surface.child.live_hwnd()?;
        check_attach_deadline(deadline)?;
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
    }
    surface.validate(true)?;
    Ok(surface)
}

fn render_bounded(
    mut surface: DiagnosticSurface,
    duration_ms: u64,
    release: impl FnOnce(&mut DiagnosticSurface) -> Result<(), Outcome>,
) -> Result<String, Outcome> {
    let layer = surface.child.layer;
    let top_level = layer.is_top_level();
    let level = surface.composition.as_ref().unwrap().level;
    let started = Instant::now();
    let mut busy = 0u32;
    let mut last_hr = 0u32;
    while started.elapsed() < Duration::from_millis(duration_ms) {
        let (hwnd, hr) = surface.present()?;
        last_hr = hr.0 as u32;
        surface.record_present(hr)?;
        if hr == DXGI_ERROR_WAS_STILL_DRAWING {
            busy += 1;
        }
        let mut msg = MSG::default();
        while surface.child.is_current()
            && unsafe { PeekMessageW(&mut msg, Some(hwnd), 0, 0, PM_REMOVE).as_bool() }
            && surface.child.is_current()
        {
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

    surface.validate(true)?;
    surface.detach_composition()?;
    validate(&surface.host, surface.mode)?;
    release(&mut surface)?;
    let frames = surface.child.frames.get();
    let cleanup = if top_level {
        "owned_window_destroyed"
    } else {
        "child_destroyed"
    };
    if frames == 0 {
        return Err(Outcome::Fail(format!(
            "no_S_OK_present busy={busy} last_present_hresult=0x{last_hr:08x} {cleanup}=true visual_wallpaper=UNVERIFIED"
        )));
    }
    Ok(format!(
        "API_SUBMISSIONS_ONLY path=dcomp_composition_flip_sequential placement={} layered={} driver=warp feature_level=0x{:x} present_s_ok={frames} busy={busy} last_present_hresult=0x{last_hr:08x} duration_ms={duration_ms} sibling_order_verified=true require_existing_workerw={} parent={} {cleanup}=true visual_wallpaper=UNVERIFIED requires_live_screenshot=true",
        layer.name(),
        surface.layered_readback,
        level.0,
        surface.host.required_workerw.is_some(),
        if top_level { "NONE" } else { "Progman" }
    ))
}

pub(super) fn run(args: ProbeArgs) -> Result<String, Outcome> {
    if args.require_existing_workerw {
        let Mode::AttachModern { duration_ms } = args.mode else {
            return Err(Outcome::Skip(
                "explicit bounded modern opt-in required".to_owned(),
            ));
        };
        // Preserve the physical DPI context through the entire bounded run,
        // including message dispatch and any early-exit cleanup.
        let _dpi = PhysicalDpi::enter(args.client_position)?;
        let mut adapter =
            ExistingWorkerW::new(duration_ms, args.client_position, args.layered_alpha)?;
        let topology = adapter.discover(true)?;
        let surface = adapter.attach_owned(topology)?;
        return render_bounded(surface, duration_ms, |surface| {
            adapter.release_owned(surface)
        });
    }

    let mut host = inspect()?;
    if args.mode == Mode::Inspect {
        let attach_eligible = require_modern(
            Mode::AttachModern { duration_ms: 1 },
            host.topology,
            host.matches_shell,
        )
        .is_ok();
        let workerw = host.observe_existing_workerw();
        let workerw_observations = host.workerw_report(workerw);
        return Ok(format!(
            "INSPECT_ONLY raised={} same_icon_owner={} matches_Explorer={} attach_eligible={attach_eligible} {workerw_observations} composition=NOT_RUN visual_wallpaper=UNVERIFIED",
            host.topology.raised_desktop, host.topology.same_icon_owner, host.matches_shell,
        ));
    }
    let duration_ms = require_modern(args.mode, host.topology, host.matches_shell)
        .map_err(|e| Outcome::Skip(e.to_owned()))?;
    let surface = attach(host, args, None)?;
    render_bounded(surface, duration_ms, DiagnosticSurface::release)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hidden_window(parent: Option<HWND>) -> OwnedChild {
        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("YUAUY window ownership test"),
                if parent.is_some() { WS_CHILD } else { WS_POPUP },
                0,
                0,
                8,
                8,
                parent,
                None,
                None,
                None,
            )
        }
        .unwrap();
        unsafe { OwnedChild::track(hwnd, ZLayer::BelowDefView) }.unwrap()
    }

    #[test]
    fn parent_teardown_counts_as_owned_child_absence() {
        let mut parent = hidden_window(None);
        let mut child = hidden_window(Some(parent.live_hwnd().unwrap()));
        assert!(child.is_current());

        parent.destroy().unwrap();

        assert!(matches!(child.live_hwnd(), Err(Outcome::Skip(_))));
        child.destroy().unwrap();
        child.destroy().unwrap();
        assert!(child.hwnd.is_invalid());
    }

    #[test]
    fn stale_guard_leaves_a_different_instance_on_the_same_thread_alone() {
        let mut stale = hidden_window(None);
        unsafe { DestroyWindow(stale.live_hwnd().unwrap()) }.unwrap();
        let replacement = hidden_window(None);
        assert_ne!(stale.cookie(), replacement.cookie());
        // Model handle recycling without depending on the allocator's HWND reuse order.
        stale.hwnd = replacement.live_hwnd().unwrap();
        assert!(matches!(stale.live_hwnd(), Err(Outcome::Skip(_))));

        stale.destroy().unwrap();
        drop(stale);

        assert!(replacement.is_current());
    }

    #[test]
    fn same_thread_window_without_its_cookie_is_left_alone() {
        let mut window = hidden_window(None);
        let hwnd = window.live_hwnd().unwrap();
        assert_ne!(window.cookie(), 0);
        let previous = unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
        assert_eq!(previous, window.cookie());

        assert!(matches!(window.live_hwnd(), Err(Outcome::Skip(_))));
        window.destroy().unwrap();
        assert!(window.hwnd.is_invalid());
        unsafe { DestroyWindow(hwnd) }.unwrap();
    }
}
