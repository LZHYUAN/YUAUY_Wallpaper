//! Immediate, verified control of the app-owned current-user Run value.
use crate::platform::is_local_windows_path;

const MAX_RUN_COMMAND_UNITS: usize = 260;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunValue {
    String(String),
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegistryError {
    AccessDenied,
    Windows(u32),
}

/// Implementations access exactly one value, YUAUY_Wallpaper under HKCU Run.
pub trait CurrentUserRunRegistry {
    fn read(&mut self) -> Result<Option<RunValue>, RegistryError>;
    fn write(&mut self, command: &str) -> Result<(), RegistryError>;
    fn delete(&mut self) -> Result<(), RegistryError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutostartError {
    InvalidExecutable,
    CommandTooLong,
    Read(RegistryError),
    Write(RegistryError),
    Delete(RegistryError),
    ReadbackMismatch,
    StaleRegistration,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AutostartStatus {
    pub checked: bool,
    pub verified: bool,
    pub error: Option<AutostartError>,
}

pub struct Autostart {
    command: String,
    status: AutostartStatus,
}

impl Autostart {
    pub fn new(executable: &str) -> Result<Self, AutostartError> {
        if !is_local_windows_path(executable)
            || !executable
                .get(executable.len().saturating_sub(4)..)
                .is_some_and(|suffix| suffix.eq_ignore_ascii_case(".exe"))
        {
            return Err(AutostartError::InvalidExecutable);
        }
        let command = format!("\"{executable}\"");
        if command.encode_utf16().count() > MAX_RUN_COMMAND_UNITS {
            return Err(AutostartError::CommandTooLong);
        }
        Ok(Self {
            command,
            status: AutostartStatus::default(),
        })
    }

    pub fn refresh(
        &mut self,
        registry: &mut (impl CurrentUserRunRegistry + ?Sized),
    ) -> AutostartStatus {
        self.apply_read(&registry.read());
        self.status
    }

    pub fn set_enabled(
        &mut self,
        registry: &mut (impl CurrentUserRunRegistry + ?Sized),
        enabled: bool,
    ) -> AutostartStatus {
        let last_displayed = self.status.checked;
        let current = registry.read();
        self.apply_read(&current);
        let Ok(value) = current else {
            return self.status;
        };
        if self.matches_request(value.as_ref(), enabled) {
            return self.status;
        }

        let operation = if enabled {
            registry.write(&self.command).map_err(AutostartError::Write)
        } else {
            registry.delete().map_err(AutostartError::Delete)
        };
        let readback = registry.read();
        self.apply_read(&readback);
        if readback.is_err() {
            self.status.checked = last_displayed;
        }
        if let Err(error) = operation {
            self.status.error = Some(error);
        } else if let Ok(value) = readback
            && !self.matches_request(value.as_ref(), enabled)
        {
            self.status.error = Some(AutostartError::ReadbackMismatch);
        }
        self.status
    }

    fn apply_read(&mut self, value: &Result<Option<RunValue>, RegistryError>) {
        match value {
            Ok(value) => {
                let checked = self.matches_request(value.as_ref(), true);
                self.status = AutostartStatus {
                    checked,
                    verified: true,
                    error: (value.is_some() && !checked)
                        .then_some(AutostartError::StaleRegistration),
                };
            }
            Err(error) => {
                self.status.verified = false;
                self.status.error = Some(AutostartError::Read(*error));
            }
        }
    }

    fn matches_request(&self, value: Option<&RunValue>, enabled: bool) -> bool {
        if enabled {
            matches!(value, Some(RunValue::String(command)) if command == &self.command)
        } else {
            value.is_none()
        }
    }
}

#[cfg(all(windows, feature = "developer-settings"))]
pub mod native;
