use yuauy_wallpaper::{
    app_state::AppCommand,
    autostart::{
        Autostart, AutostartError, AutostartStatus, CurrentUserRunRegistry, RegistryError, RunValue,
    },
    tray::{MenuController, SettingsNotice, TrayAction, TrayModel},
};

#[test]
fn no_images_keeps_settings_pause_and_quit_available() {
    let tray = TrayModel::default();
    assert_eq!(tray.tooltip(), "YUAUY Wallpaper — 沒有圖片");
    let menu = tray.menu();
    for (text, action) in [
        ("開啟設定檔", TrayAction::OpenSettings),
        ("重新載入設定", TrayAction::Reload),
        ("暫停輪播", TrayAction::Pause),
        ("結束", TrayAction::Quit),
    ] {
        let item = menu.iter().find(|item| item.label == text).unwrap();
        assert_eq!(item.command(), Some(action));
    }
}

#[test]
fn pause_resume_and_recovery_preserve_independent_statuses() {
    let mut tray = TrayModel {
        paused: true,
        load_unknown: true,
        settings_notice: SettingsNotice::Invalid,
        ..TrayModel::default()
    };
    let tooltip = tray.tooltip();
    for text in [
        "已暫停",
        "沒有圖片",
        "負載資訊無法取得",
        "設定格式或數值無效",
    ] {
        assert!(tooltip.contains(text), "{text}");
        assert_eq!(tray.tooltip(), tooltip);
    }
    let menu = tray.menu();
    let pause_status = menu.iter().find(|item| item.label == "已暫停").unwrap();
    assert!(pause_status.checked);
    let resume = menu.iter().find(|item| item.label == "繼續輪播").unwrap();
    assert_eq!(resume.command(), Some(TrayAction::Resume));

    tray.has_images = true;
    tray.paused = false;
    tray.load_unknown = false;
    tray.settings_notice = SettingsNotice::Reloaded;
    assert!(tray.tooltip().contains("執行中"));
    assert!(tray.tooltip().contains("已重新載入設定"));
    assert!(!tray.tooltip().contains("沒有圖片"));
    tray.settings_notice = SettingsNotice::Unreadable;
    assert!(tray.tooltip().contains("無法讀取設定或圖片來源"));
}

#[test]
fn registry_failure_is_visible_and_unknown_state_cannot_toggle() {
    let mut tray = TrayModel {
        autostart: AutostartStatus {
            checked: true,
            verified: false,
            error: Some(AutostartError::Read(RegistryError::AccessDenied)),
        },
        ..TrayModel::default()
    };
    assert!(tray.tooltip().contains("無法讀取自動啟動設定（存取遭拒）"));
    let menu = tray.menu();
    let item = menu
        .iter()
        .find(|item| item.label == "登入 Windows 後自動啟動")
        .unwrap();
    assert!(item.checked);
    assert_eq!(item.command(), None);

    tray.autostart.verified = true;
    tray.autostart.error = Some(AutostartError::Delete(RegistryError::AccessDenied));
    assert!(tray.tooltip().contains("無法取消自動啟動（存取遭拒）"));
    let menu = tray.menu();
    let item = menu
        .iter()
        .find(|item| item.label == "登入 Windows 後自動啟動")
        .unwrap();
    assert_eq!(item.command(), Some(TrayAction::SetAutostart(false)));
}

#[test]
fn tray_actions_emit_existing_commands_and_adapter_intents() {
    for (action, command) in [
        (TrayAction::Reload, Some(AppCommand::Reload)),
        (TrayAction::Pause, Some(AppCommand::Pause)),
        (TrayAction::Resume, Some(AppCommand::Resume)),
        (TrayAction::Quit, Some(AppCommand::Quit)),
        (TrayAction::OpenSettings, None),
        (TrayAction::SetAutostart(true), None),
    ] {
        assert_eq!(action.app_command(), command);
    }
}

#[test]
fn unavailable_registry_disables_toggle_and_menu_forwards_runtime_actions() {
    let mut menu = MenuController::default();
    let runtime = TrayModel {
        paused: true,
        ..TrayModel::default()
    };
    assert_eq!(menu.refresh(runtime), runtime);
    assert!(
        !menu
            .model(runtime)
            .menu()
            .iter()
            .any(|item| matches!(item.command(), Some(TrayAction::SetAutostart(_))))
    );
    assert_eq!(menu.select(TrayAction::SetAutostart(true)), None);
    for action in [
        TrayAction::OpenSettings,
        TrayAction::Reload,
        TrayAction::Pause,
        TrayAction::Resume,
        TrayAction::Quit,
    ] {
        assert_eq!(menu.select(action), Some(action));
    }
}

#[derive(Default)]
struct MenuRegistry {
    value: Option<RunValue>,
    calls: Vec<&'static str>,
    deny_delete: bool,
}

impl CurrentUserRunRegistry for MenuRegistry {
    fn read(&mut self) -> Result<Option<RunValue>, RegistryError> {
        self.calls.push("read");
        Ok(self.value.clone())
    }

    fn write(&mut self, command: &str) -> Result<(), RegistryError> {
        self.calls.push("write");
        assert_eq!(command, r#""C:\Program Files\YUAUY.exe""#);
        self.value = Some(RunValue::String(command.into()));
        Ok(())
    }

    fn delete(&mut self) -> Result<(), RegistryError> {
        self.calls.push("delete");
        if self.deny_delete {
            return Err(RegistryError::AccessDenied);
        }
        self.value = None;
        Ok(())
    }
}

#[test]
fn menu_toggle_immediately_uses_readback_and_preserves_runtime_status() {
    let mut registry = MenuRegistry {
        deny_delete: true,
        ..MenuRegistry::default()
    };
    let mut autostart = Autostart::new(r"C:\Program Files\YUAUY.exe").unwrap();
    let mut menu = MenuController::with_registry(&mut autostart, &mut registry);
    let runtime = TrayModel {
        settings_notice: SettingsNotice::Invalid,
        ..TrayModel::default()
    };
    assert_eq!(menu.select(TrayAction::SetAutostart(true)), None);
    assert!(!menu.refresh(runtime).autostart.checked);
    assert_eq!(menu.select(TrayAction::SetAutostart(true)), None);
    assert!(menu.model(runtime).autostart.checked);
    assert_eq!(menu.select(TrayAction::SetAutostart(false)), None);
    let model = menu.model(runtime);
    assert!(model.autostart.checked);
    assert_eq!(
        model.autostart.error,
        Some(AutostartError::Delete(RegistryError::AccessDenied))
    );
    assert_eq!(model.settings_notice, SettingsNotice::Invalid);
    assert_eq!(
        registry.calls,
        ["read", "read", "write", "read", "read", "delete", "read"]
    );
}
