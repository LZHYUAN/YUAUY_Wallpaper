//! Notification icon and popup menu for an explicit Windows developer caller.
//! The caller runs a message loop and handles returned actions on that thread.
use std::sync::OnceLock;

use windows::{
    Win32::{
        Foundation::{E_FAIL, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
                NIM_SETFOCUS, NIM_SETVERSION, NIN_SELECT, NOTIFY_ICON_MESSAGE,
                NOTIFYICON_VERSION_4, NOTIFYICONDATAW, NOTIFYICONIDENTIFIER,
                Shell_NotifyIconGetRect, Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
                GetCursorPos, HMENU, IDI_APPLICATION, LoadIconW, MF_CHECKED, MF_GRAYED, MF_STRING,
                MSG, PostMessageW, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow,
                TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, UnregisterClassW,
                WINDOW_EX_STYLE, WM_APP, WM_CONTEXTMENU, WM_NULL, WNDCLASSW, WS_POPUP,
            },
        },
    },
    core::{Error, PCWSTR, Result, w},
};

use super::{TrayAction, TrayModel};
use crate::render::native::OwnedWin32Window;

const CLASS_NAME: PCWSTR = w!("YUAUY_Wallpaper_DeveloperTray");
const ICON_ID: u32 = 1;
// shellapi.h defines NIN_KEYSELECT as NIN_SELECT | NINF_KEY (0x1).
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
const ICON_CALLBACK: u32 = WM_APP + 1;
const SHOW_MENU: u32 = WM_APP + 2;
const RESTORE_ICON: u32 = WM_APP + 3;
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();

/// Owns the notification icon, its hidden top-level message window and class.
/// Thread affinity is inherited from the owned window.
pub struct NotificationArea {
    data: NOTIFYICONDATAW,
    window: OwnedWin32Window,
    _class: WindowClass,
}

impl NotificationArea {
    /// Explicitly create a developer tray icon on the calling UI thread.
    pub fn new(model: &TrayModel) -> Result<Self> {
        // SAFETY: use the current module and the documented taskbar broadcast name.
        let instance = HINSTANCE(unsafe { GetModuleHandleW(None)? }.0);
        if *TASKBAR_CREATED.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
            == 0
        {
            return Err(Error::from_thread());
        }

        let class = WindowClass::register(instance)?;
        // SAFETY: the registered class belongs to this module. A hidden,
        // unparented top-level window receives the TaskbarCreated broadcast.
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                CLASS_NAME,
                w!("YUAUY Wallpaper"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )?
        };
        // SAFETY: the window was just created and is owned by this thread.
        let window = unsafe { OwnedWin32Window::from_new_owned_hwnd(hwnd) }
            .map_err(|_| Error::from_thread())?;
        // SAFETY: IDI_APPLICATION is a shared system resource.
        let icon = unsafe { LoadIconW(None, IDI_APPLICATION)? };
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: ICON_ID,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: ICON_CALLBACK,
            hIcon: icon,
            ..Default::default()
        };
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        data.szTip = tooltip(model);

        notify(NIM_ADD, &data)?;
        let tray = Self {
            data,
            window,
            _class: class,
        };
        notify(NIM_SETVERSION, &tray.data)?;
        Ok(tray)
    }

    pub fn update(&mut self, model: &TrayModel) -> Result<()> {
        self.data.szTip = tooltip(model);
        notify(NIM_MODIFY, &self.data)
    }

    /// Call for each message before the usual TranslateMessage/DispatchMessageW.
    /// Refresh the model (including any registry status) only when a popup opens.
    /// Returned commands run after the native menu closes on the owning thread.
    pub fn handle_message(
        &mut self,
        message: &MSG,
        refresh_menu: impl FnOnce() -> TrayModel,
    ) -> Result<Option<TrayAction>> {
        if message.hwnd != self.window.hwnd() {
            return Ok(None);
        }
        match message.message {
            RESTORE_ICON => {
                if notify(NIM_ADD, &self.data).is_err() {
                    // A DPI-change broadcast can arrive while the icon still exists.
                    notify(NIM_MODIFY, &self.data)?;
                }
                notify(NIM_SETVERSION, &self.data)?;
                Ok(None)
            }
            SHOW_MENU => {
                let model = refresh_menu();
                self.update(&model)?;
                self.popup(&model)
            }
            _ => Ok(None),
        }
    }

    fn popup(&self, model: &TrayModel) -> Result<Option<TrayAction>> {
        // SAFETY: the returned owned menu is destroyed by PopupMenu.
        let menu = PopupMenu(unsafe { CreatePopupMenu()? });
        let items = model.menu();
        for (index, item) in items.iter().enumerate() {
            let label: Vec<u16> = item.label.encode_utf16().chain([0]).collect();
            let mut flags = MF_STRING;
            if item.checked {
                flags |= MF_CHECKED;
            }
            if item.command().is_none() {
                flags |= MF_GRAYED;
            }
            // SAFETY: AppendMenuW copies the NUL-terminated label for this menu.
            unsafe { AppendMenuW(menu.0, flags, index + 1, PCWSTR(label.as_ptr()))? };
        }
        let hwnd = self.window.hwnd();
        let icon = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: hwnd,
            uID: ICON_ID,
            ..Default::default()
        };
        // SAFETY: both APIs receive valid structs. Using the icon bounds also
        // positions the popup for a keyboard-invoked context menu.
        let anchor = match unsafe { Shell_NotifyIconGetRect(&icon) } {
            Ok(rect) => POINT {
                x: rect.left,
                y: rect.bottom,
            },
            Err(_) => {
                let mut cursor = POINT::default();
                unsafe { GetCursorPos(&mut cursor)? };
                cursor
            }
        };

        // SAFETY: the popup and window are live on this thread. RETURNCMD
        // yields the chosen ID directly without a reentrant WM_COMMAND.
        let choice = unsafe {
            let _ = SetForegroundWindow(hwnd);
            let id = TrackPopupMenu(
                menu.0,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                anchor.x,
                anchor.y,
                None,
                hwnd,
                None,
            );
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            id.0 as usize
        };
        let _ = notify(NIM_SETFOCUS, &self.data);
        Ok(choice
            .checked_sub(1)
            .and_then(|index| items.get(index))
            .and_then(|item| item.command()))
    }
}

impl Drop for NotificationArea {
    fn drop(&mut self) {
        let _ = notify(NIM_DELETE, &self.data);
    }
}

struct WindowClass(HINSTANCE);

impl WindowClass {
    fn register(instance: HINSTANCE) -> Result<Self> {
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        // SAFETY: the class descriptor and static class name live through registration.
        if unsafe { RegisterClassW(&class) } == 0 {
            return Err(Error::from_thread());
        }
        Ok(Self(instance))
    }
}

impl Drop for WindowClass {
    fn drop(&mut self) {
        // SAFETY: this owned class has no windows left when its field drops.
        let _ = unsafe { UnregisterClassW(CLASS_NAME, Some(self.0)) };
    }
}

struct PopupMenu(HMENU);

impl Drop for PopupMenu {
    fn drop(&mut self) {
        // SAFETY: this is the live menu allocated for one popup.
        let _ = unsafe { DestroyMenu(self.0) };
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let event = if TASKBAR_CREATED.get() == Some(&message) {
        RESTORE_ICON
    } else if message == ICON_CALLBACK
        && (lparam.0 as u32 >> 16) & 0xffff == ICON_ID
        && matches!(lparam.0 as u32 & 0xffff, WM_CONTEXTMENU | NIN_KEYSELECT)
    {
        SHOW_MENU
    } else {
        // SAFETY: these are the current Win32 window procedure's parameters.
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    };
    // SAFETY: post only to this owned HWND. Defer popup handling and model
    // callbacks to the outer message loop so the WndProc is reentrancy-safe.
    let _ = unsafe { PostMessageW(Some(hwnd), event, WPARAM(0), LPARAM(0)) };
    LRESULT(0)
}

fn notify(message: NOTIFY_ICON_MESSAGE, data: &NOTIFYICONDATAW) -> Result<()> {
    // SAFETY: the fully initialized descriptor refers to our owned HWND only.
    if unsafe { Shell_NotifyIconW(message, data).as_bool() } {
        Ok(())
    } else {
        Err(Error::new(
            E_FAIL,
            "The Windows notification icon operation failed",
        ))
    }
}

fn tooltip(model: &TrayModel) -> [u16; 128] {
    let mut text = [0; 128];
    for (slot, unit) in text[..127].iter_mut().zip(model.tooltip().encode_utf16()) {
        *slot = unit;
    }
    text
}
