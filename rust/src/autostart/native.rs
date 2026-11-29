//! Opt-in Win32 adapter for the single app-owned value in the current user's Run key.
use std::path::{Path, PathBuf};

use windows::{
    Win32::{
        Foundation::{
            ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_INVALID_PARAMETER, ERROR_MORE_DATA,
            ERROR_PATH_NOT_FOUND, ERROR_SUCCESS, ERROR_UNSUPPORTED_TYPE, WIN32_ERROR,
        },
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_NOEXPAND,
            RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegGetValueW,
            RegOpenKeyExW, RegSetValueExW,
        },
    },
    core::{PCWSTR, w},
};

use super::{
    Autostart, AutostartError, CurrentUserRunRegistry, MAX_RUN_COMMAND_UNITS, RegistryError,
    RunValue,
};

const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const APP_VALUE: PCWSTR = w!("YUAUY_Wallpaper");

pub struct WindowsCurrentUserRun {
    executable: PathBuf,
    verified_command: String,
}

impl WindowsCurrentUserRun {
    /// An explicit developer entry must supply the installed app executable.
    /// Construction validates the path and does not open the registry.
    pub fn for_developer_executable(
        executable: &Path,
    ) -> Result<(Autostart, Self), AutostartError> {
        let path = executable
            .to_str()
            .ok_or(AutostartError::InvalidExecutable)?;
        let control = Autostart::new(path)?;
        if !executable.is_file() {
            return Err(AutostartError::InvalidExecutable);
        }
        let registry = Self {
            executable: executable.to_owned(),
            verified_command: control.command.clone(),
        };
        Ok((control, registry))
    }
}

impl CurrentUserRunRegistry for WindowsCurrentUserRun {
    fn read(&mut self) -> Result<Option<RunValue>, RegistryError> {
        let mut buffer = [0u16; MAX_RUN_COMMAND_UNITS + 1];
        let mut size = size_of_val(&buffer) as u32;
        // SAFETY: the output buffer is sized in bytes, and both names are
        // static NUL-terminated strings. The call only queries HKCU.
        let result = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                APP_VALUE,
                RRF_RT_REG_SZ | RRF_NOEXPAND,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        match result {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
            ERROR_MORE_DATA | ERROR_UNSUPPORTED_TYPE => Ok(Some(RunValue::Other)),
            ERROR_SUCCESS => {
                let units = size as usize / size_of::<u16>();
                let value = buffer.get(..units).and_then(|text| text.strip_suffix(&[0]));
                let value = value
                    .filter(|_| size.is_multiple_of(size_of::<u16>() as u32))
                    .and_then(|text| String::from_utf16(text).ok());
                Ok(Some(value.map_or(RunValue::Other, RunValue::String)))
            }
            error => Err(registry_error(error)),
        }
    }

    fn write(&mut self, command: &str) -> Result<(), RegistryError> {
        if command != self.verified_command || !self.executable.is_file() {
            return Err(registry_error(ERROR_INVALID_PARAMETER));
        }
        let data: Vec<u8> = command
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        let mut handle = HKEY::default();
        // SAFETY: the fixed, current-user key path is NUL-terminated and
        // handle is a valid output pointer. The opened key gets set-value access.
        let result = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut handle,
                None,
            )
        };
        check(result)?;
        let key = Key(handle);
        // SAFETY: key is live and owned, and data is a terminated UTF-16
        // string in little-endian byte order. Only the app-owned value is set.
        check(unsafe { RegSetValueExW(key.0, APP_VALUE, None, REG_SZ, Some(&data)) })
    }

    fn delete(&mut self) -> Result<(), RegistryError> {
        let mut handle = HKEY::default();
        // SAFETY: the fixed key path and output pointer are valid. Opening an
        // existing key avoids creating the Run key on an idempotent delete.
        let result =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, KEY_SET_VALUE, &mut handle) };
        if matches!(result, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
            return Ok(());
        }
        check(result)?;
        let key = Key(handle);
        // SAFETY: key is live and owned. Delete only our NUL-terminated value name.
        match unsafe { RegDeleteValueW(key.0, APP_VALUE) } {
            ERROR_FILE_NOT_FOUND => Ok(()),
            result => check(result),
        }
    }
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: this is the owned handle opened by RegOpen/CreateKeyExW.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

fn check(result: WIN32_ERROR) -> Result<(), RegistryError> {
    match result {
        ERROR_SUCCESS => Ok(()),
        error => Err(registry_error(error)),
    }
}

fn registry_error(error: WIN32_ERROR) -> RegistryError {
    match error {
        ERROR_ACCESS_DENIED => RegistryError::AccessDenied,
        _ => RegistryError::Windows(error.0),
    }
}
