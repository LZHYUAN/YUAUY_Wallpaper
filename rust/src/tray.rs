//! Traditional Chinese tray status and command model.
use crate::{
    app_state::AppCommand,
    autostart::{
        Autostart, AutostartError, AutostartStatus, CurrentUserRunRegistry, RegistryError,
    },
    error::AppError,
};

#[cfg(all(windows, feature = "developer-settings"))]
mod developer_smoke;
#[cfg(all(windows, feature = "developer-settings"))]
pub mod native;
#[cfg(all(windows, feature = "developer-settings"))]
pub use developer_smoke::run as run_developer_smoke;

#[cfg(any(test, all(windows, feature = "developer-settings")))]
mod loop_plan;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SettingsNotice {
    #[default]
    None,
    Reloaded,
    Invalid,
    Unreadable,
}

impl From<Result<(), AppError>> for SettingsNotice {
    fn from(result: Result<(), AppError>) -> Self {
        match result {
            Ok(()) => Self::Reloaded,
            Err(AppError::InvalidYaml) => Self::Invalid,
            Err(_) => Self::Unreadable,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    OpenSettings,
    Reload,
    Pause,
    Resume,
    SetAutostart(bool),
    Quit,
}

impl TrayAction {
    pub fn app_command(self) -> Option<AppCommand> {
        match self {
            Self::OpenSettings | Self::SetAutostart(_) => None,
            Self::Reload => Some(AppCommand::Reload),
            Self::Pause => Some(AppCommand::Pause),
            Self::Resume => Some(AppCommand::Resume),
            Self::Quit => Some(AppCommand::Quit),
        }
    }
}

/// Apply menu-only transactions and forward the other selections to the host.
/// The default controller has no registry capability.
#[derive(Default)]
pub struct MenuController<'a> {
    autostart: Option<(&'a mut Autostart, &'a mut dyn CurrentUserRunRegistry)>,
    status: AutostartStatus,
}

impl<'a> MenuController<'a> {
    pub fn with_registry(
        autostart: &'a mut Autostart,
        registry: &'a mut dyn CurrentUserRunRegistry,
    ) -> Self {
        Self {
            autostart: Some((autostart, registry)),
            ..Self::default()
        }
    }

    pub fn model(&self, mut runtime: TrayModel) -> TrayModel {
        runtime.autostart = self.status;
        runtime
    }

    pub fn refresh(&mut self, runtime: TrayModel) -> TrayModel {
        if let Some((autostart, registry)) = &mut self.autostart {
            self.status = autostart.refresh(*registry);
        }
        self.model(runtime)
    }

    pub fn select(&mut self, action: TrayAction) -> Option<TrayAction> {
        if let TrayAction::SetAutostart(enabled) = action {
            if self.status.verified
                && let Some((autostart, registry)) = &mut self.autostart
            {
                self.status = autostart.set_enabled(*registry, enabled);
            }
            None
        } else {
            Some(action)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuItem {
    pub label: &'static str,
    pub checked: bool,
    action: Option<TrayAction>,
}

impl MenuItem {
    pub fn command(&self) -> Option<TrayAction> {
        self.action
    }

    fn action(label: &'static str, action: TrayAction) -> Self {
        Self {
            label,
            checked: false,
            action: Some(action),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrayModel {
    pub has_images: bool,
    pub paused: bool,
    pub load_unknown: bool,
    pub settings_notice: SettingsNotice,
    pub autostart: AutostartStatus,
}

impl TrayModel {
    pub fn tooltip(&self) -> String {
        format!("YUAUY Wallpaper — {}", self.status_lines().join("・"))
    }

    pub fn menu(&self) -> Vec<MenuItem> {
        use TrayAction as Action;
        let mut items = self
            .status_lines()
            .into_iter()
            .map(|label| MenuItem {
                label,
                checked: label == "已暫停",
                action: None,
            })
            .collect::<Vec<_>>();
        items.extend([
            MenuItem::action("開啟設定檔", Action::OpenSettings),
            MenuItem::action("重新載入設定", Action::Reload),
            if self.paused {
                MenuItem::action("繼續輪播", Action::Resume)
            } else {
                MenuItem::action("暫停輪播", Action::Pause)
            },
            MenuItem {
                label: "登入 Windows 後自動啟動",
                checked: self.autostart.checked,
                action: self
                    .autostart
                    .verified
                    .then_some(Action::SetAutostart(!self.autostart.checked)),
            },
            MenuItem::action("結束", Action::Quit),
        ]);
        items
    }

    fn status_lines(&self) -> Vec<&'static str> {
        let mut lines = Vec::new();
        if self.paused {
            lines.push("已暫停");
        } else if self.has_images {
            lines.push("執行中");
        }
        if !self.has_images {
            lines.push("沒有圖片");
        }
        if self.load_unknown {
            lines.push("負載資訊無法取得");
        }
        match self.settings_notice {
            SettingsNotice::None => {}
            SettingsNotice::Reloaded => lines.push("已重新載入設定"),
            SettingsNotice::Invalid => lines.push("設定格式或數值無效"),
            SettingsNotice::Unreadable => lines.push("無法讀取設定或圖片來源"),
        }
        if let Some(error) = self.autostart.error {
            lines.push(autostart_notice(error));
        }
        lines
    }
}

fn autostart_notice(error: AutostartError) -> &'static str {
    use AutostartError as Error;
    use RegistryError::AccessDenied;
    match error {
        Error::InvalidExecutable => "自動啟動程式路徑無效",
        Error::CommandTooLong => "自動啟動程式路徑過長",
        Error::Read(AccessDenied) => "無法讀取自動啟動設定（存取遭拒）",
        Error::Write(AccessDenied) => "無法啟用自動啟動（存取遭拒）",
        Error::Delete(AccessDenied) => "無法取消自動啟動（存取遭拒）",
        Error::Read(_) => "無法讀取自動啟動設定",
        Error::Write(_) => "無法啟用自動啟動",
        Error::Delete(_) => "無法取消自動啟動",
        Error::ReadbackMismatch => "自動啟動設定與登錄結果不符",
        Error::StaleRegistration => "自動啟動登錄指向其他命令",
    }
}
