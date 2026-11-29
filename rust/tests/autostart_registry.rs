use yuauy_wallpaper::autostart::{
    Autostart, AutostartError, CurrentUserRunRegistry, RegistryError, RunValue,
};

const EXE: &str = r"C:\Program Files\YUAUY\桌布.exe";
const COMMAND: &str = r#""C:\Program Files\YUAUY\桌布.exe""#;

#[derive(Debug, Default)]
struct MockRegistry {
    own_value: Option<RunValue>,
    unrelated_value: Option<String>,
    calls: Vec<&'static str>,
    deny_mutation: bool,
    fail_readback: bool,
    ignore_mutation: bool,
    deny_next_read: bool,
}

impl CurrentUserRunRegistry for MockRegistry {
    fn read(&mut self) -> Result<Option<RunValue>, RegistryError> {
        self.calls.push("read");
        if std::mem::take(&mut self.deny_next_read) {
            return Err(RegistryError::AccessDenied);
        }
        Ok(self.own_value.clone())
    }

    fn write(&mut self, command: &str) -> Result<(), RegistryError> {
        self.calls.push("write");
        self.deny_next_read = self.fail_readback;
        if self.deny_mutation {
            return Err(RegistryError::AccessDenied);
        }
        if !self.ignore_mutation {
            self.own_value = Some(RunValue::String(command.into()));
        }
        Ok(())
    }

    fn delete(&mut self) -> Result<(), RegistryError> {
        self.calls.push("delete");
        self.deny_next_read = self.fail_readback;
        if self.deny_mutation {
            return Err(RegistryError::AccessDenied);
        }
        if !self.ignore_mutation {
            self.own_value = None;
        }
        Ok(())
    }
}

#[test]
fn toggle_is_immediate_verified_idempotent_and_only_touches_owned_value() {
    let mut registry = MockRegistry {
        unrelated_value: Some("other program".into()),
        ..Default::default()
    };
    let mut autostart = Autostart::new(EXE).unwrap();
    assert!(!autostart.refresh(&mut registry).checked);
    registry.calls.clear();
    let enabled = autostart.set_enabled(&mut registry, true);
    assert!(enabled.checked);
    assert_eq!(enabled.error, None);
    assert_eq!(registry.calls, ["read", "write", "read"]);
    assert_eq!(registry.own_value, Some(RunValue::String(COMMAND.into())));

    registry.calls.clear();
    assert!(autostart.set_enabled(&mut registry, true).checked);
    assert_eq!(registry.calls, ["read"]);

    registry.calls.clear();
    let disabled = autostart.set_enabled(&mut registry, false);
    assert!(!disabled.checked);
    assert_eq!(disabled.error, None);
    assert_eq!(registry.calls, ["read", "delete", "read"]);
    assert_eq!(registry.own_value, None);

    registry.calls.clear();
    assert!(!autostart.set_enabled(&mut registry, false).checked);
    assert_eq!(registry.calls, ["read"]);
    assert_eq!(registry.unrelated_value.as_deref(), Some("other program"));
}

#[test]
fn refresh_tracks_external_changes_and_repairs_moved_paths_on_explicit_enable() {
    let mut registry = MockRegistry {
        own_value: Some(RunValue::String(r#""C:\Old\桌布.exe""#.into())),
        ..Default::default()
    };
    let mut autostart = Autostart::new(EXE).unwrap();
    let moved = autostart.refresh(&mut registry);
    assert!(!moved.checked);
    assert!(moved.verified);
    assert!(moved.error.is_some(), "stale registration must be visible");
    assert_eq!(registry.calls, ["read"]);
    assert!(autostart.set_enabled(&mut registry, true).checked);
    assert_eq!(registry.own_value, Some(RunValue::String(COMMAND.into())));
    registry.own_value = Some(RunValue::Other);
    assert!(!autostart.refresh(&mut registry).checked);
    assert!(!autostart.set_enabled(&mut registry, false).checked);
    assert_eq!(registry.own_value, None);
}

#[test]
fn access_denied_and_mismatched_readback_surface_actual_state() {
    let mut autostart = Autostart::new(EXE).unwrap();
    let mut registry = MockRegistry {
        own_value: Some(RunValue::String(COMMAND.into())),
        deny_mutation: true,
        ..Default::default()
    };
    let denied = autostart.set_enabled(&mut registry, false);
    assert!(denied.checked);
    assert_eq!(
        denied.error,
        Some(AutostartError::Delete(RegistryError::AccessDenied))
    );
    assert_eq!(registry.calls, ["read", "delete", "read"]);

    registry.own_value = None;
    let denied = autostart.set_enabled(&mut registry, true);
    assert!(!denied.checked);
    assert_eq!(
        denied.error,
        Some(AutostartError::Write(RegistryError::AccessDenied))
    );

    registry.deny_mutation = false;
    registry.ignore_mutation = true;
    let mismatch = autostart.set_enabled(&mut registry, true);
    assert!(!mismatch.checked);
    assert_eq!(mismatch.error, Some(AutostartError::ReadbackMismatch));
}

#[test]
fn failed_reads_keep_last_known_checkmark_and_surface_error() {
    let mut autostart = Autostart::new(EXE).unwrap();
    let mut registry = MockRegistry {
        own_value: Some(RunValue::String(COMMAND.into())),
        fail_readback: true,
        ..Default::default()
    };
    assert!(autostart.refresh(&mut registry).checked);
    let uncertain = autostart.set_enabled(&mut registry, false);
    assert!(uncertain.checked);
    assert_eq!(
        uncertain.error,
        Some(AutostartError::Read(RegistryError::AccessDenied))
    );
    assert_eq!(registry.own_value, None);
    let refreshed = autostart.refresh(&mut registry);
    assert!(!refreshed.checked);
    assert_eq!(refreshed.error, None);

    registry.calls.clear();
    registry.deny_next_read = true;
    assert!(autostart.set_enabled(&mut registry, true).error.is_some());
    assert_eq!(registry.calls, ["read"]);
}

#[test]
fn validates_executable_and_run_command_length() {
    for path in [
        "relative.exe",
        r"C:\Foo.exe\",
        r"C:\path\something.bat",
        r#"C:\path\bad".exe"#,
        "C:\\path\\bad\0.exe",
        r"\\server\path\test.exe",
    ] {
        assert!(matches!(
            Autostart::new(path),
            Err(AutostartError::InvalidExecutable)
        ));
    }
    assert!(Autostart::new(&format!("C:\\{}.exe", "a".repeat(251))).is_ok());
    assert!(matches!(
        Autostart::new(&format!("C:\\{}.exe", "😀".repeat(126))),
        Err(AutostartError::CommandTooLong)
    ));
}
