//! Read-only inventory of the documented desktop wallpaper interface.

use std::{ffi::OsString, process::ExitCode};

fn inspect_requested(mut args: impl Iterator<Item = OsString>) -> bool {
    match args.next() {
        None => true,
        Some(arg) => arg == "--inspect" && args.next().is_none(),
    }
}

fn main() -> ExitCode {
    if !inspect_requested(std::env::args_os().skip(1)) {
        eprintln!("Usage: probe_wallpaper [--inspect]");
        return ExitCode::FAILURE;
    }
    #[cfg(windows)]
    match win::inspect() {
        Ok(completed) => ExitCode::from(if completed { 0 } else { 2 }),
        Err(error) => {
            eprintln!("API_FAILED {error}");
            ExitCode::FAILURE
        }
    }
    #[cfg(not(windows))]
    {
        eprintln!("SKIPPED Windows-only diagnostic");
        ExitCode::from(2)
    }
}

#[cfg(windows)]
mod win {
    use std::{
        ffi::OsString,
        fs::{File, symlink_metadata},
        io::{self, Read},
        os::windows::{ffi::OsStringExt, fs::MetadataExt},
        path::{Component, Path, PathBuf, Prefix},
    };
    use windows::{
        Win32::{
            Foundation::{RECT, S_FALSE, S_OK},
            Storage::FileSystem::{
                FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
                FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW,
            },
            System::{
                Com::{
                    CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED,
                    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
                },
                WindowsProgramming::DRIVE_FIXED,
            },
            UI::Shell::{
                DSS_DISABLED_BY_REMOTE_SESSION, DSS_ENABLED, DSS_SLIDESHOW, DesktopWallpaper,
                IDesktopWallpaper,
            },
        },
        core::{HRESULT, Interface, PCWSTR, PWSTR},
    };

    struct Apartment;

    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: this thread successfully initialized COM.
            unsafe { CoUninitialize() };
        }
    }

    #[derive(Default)]
    struct ShellString(PWSTR);

    impl ShellString {
        fn wide(&self) -> &[u16] {
            if self.0.is_null() {
                return &[];
            }
            // SAFETY: the successful COM getter returned a NUL-terminated string.
            unsafe { self.0.as_wide() }
        }
    }

    impl Drop for ShellString {
        fn drop(&mut self) {
            // SAFETY: these getters return COM task allocator strings.
            unsafe { CoTaskMemFree(Some(self.0.0.cast())) };
        }
    }

    fn require_ok(method: &str, status: HRESULT) -> Result<(), String> {
        if status == S_OK {
            Ok(())
        } else {
            Err(format!("{method} hresult=0x{:08X}", status.0))
        }
    }

    fn check_file(path: &Path) -> io::Result<()> {
        let unsupported = || io::Error::other("expected a regular file on a local fixed drive");
        let mut components = path.components();
        let (Some(Component::Prefix(prefix)), Some(Component::RootDir)) =
            (components.next(), components.next())
        else {
            return Err(unsupported());
        };
        let Prefix::Disk(drive) = prefix.kind() else {
            return Err(unsupported());
        };
        let root = [u16::from(drive), u16::from(b':'), u16::from(b'\\'), 0];
        // SAFETY: root is a NUL-terminated drive root that lives through the call.
        if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } != DRIVE_FIXED {
            return Err(unsupported());
        }
        let mut local_path = PathBuf::from(format!("{}:\\", char::from(drive)));
        let blocked = FILE_ATTRIBUTE_REPARSE_POINT
            | FILE_ATTRIBUTE_OFFLINE
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
        let mut metadata = None;
        for component in components {
            let Component::Normal(name) = component else {
                return Err(unsupported());
            };
            let name_text = name.to_string_lossy();
            if name_text.contains(':') || name_text.ends_with(['.', ' ']) {
                return Err(unsupported());
            }
            local_path.push(name);
            let entry = symlink_metadata(&local_path)?;
            if entry.file_attributes() & blocked.0 != 0 {
                return Err(unsupported());
            }
            metadata = Some(entry);
        }
        if !metadata.is_some_and(|entry| entry.is_file()) {
            return Err(unsupported());
        }
        File::open(local_path)?.read_exact(&mut [0])
    }

    pub(super) fn inspect() -> Result<bool, String> {
        println!("INSPECT_ONLY picture_mode=UNVERIFIED refresh_eligibility=UNVERIFIED");
        // SAFETY: initialize COM on this thread and release it after the interface.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .ok()
            .map_err(|error| format!("CoInitializeEx {error}"))?;
        let _apartment = Apartment;
        // SAFETY: request the documented interface from the local COM class.
        let wallpaper: IDesktopWallpaper = unsafe {
            CoCreateInstance(
                &DesktopWallpaper,
                None,
                CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER,
            )
        }
        .map_err(|error| format!("CoCreateInstance DesktopWallpaper {error}"))?;
        println!("CAPABILITY IDesktopWallpaper=available");

        // Use the generated COM vtable to retain S_FALSE and other HRESULTs.
        let methods = wallpaper.vtable();
        let raw = wallpaper.as_raw();
        let mut status = Default::default();
        let mut count = 0;
        // SAFETY: the interface and all output buffers live through each call.
        require_ok("GetStatus", unsafe {
            (methods.GetStatus)(raw, &mut status)
        })?;
        println!(
            "STATUS flags=0x{:08X} dss_enabled={} slideshow_configured={} slideshow_disabled_by_remote_session={}",
            status.0,
            status.0 & DSS_ENABLED.0 != 0,
            status.0 & DSS_SLIDESHOW.0 != 0,
            status.0 & DSS_DISABLED_BY_REMOTE_SESSION.0 != 0,
        );
        require_ok("GetMonitorDevicePathCount", unsafe {
            (methods.GetMonitorDevicePathCount)(raw, &mut count)
        })?;
        println!("MONITORS registered={count}");
        if count != 1 {
            println!("SKIPPED expected one registered monitor");
            return Ok(false);
        }
        let mut monitor = ShellString::default();
        require_ok("GetMonitorDevicePathAt", unsafe {
            (methods.GetMonitorDevicePathAt)(raw, 0, &mut monitor.0)
        })?;
        if monitor.wide().is_empty() {
            println!("SKIPPED missing monitor ID");
            return Ok(false);
        }
        let mut rect = RECT::default();
        let result = unsafe { (methods.GetMonitorRECT)(raw, PCWSTR(monitor.0.0), &mut rect) };
        if result == S_FALSE {
            println!("SKIPPED monitor detached");
            return Ok(false);
        }
        require_ok("GetMonitorRECT", result)?;
        if rect.left >= rect.right || rect.top >= rect.bottom {
            println!("SKIPPED empty monitor rectangle");
            return Ok(false);
        }

        let mut image = ShellString::default();
        let result = unsafe { (methods.GetWallpaper)(raw, PCWSTR::null(), &mut image.0) };
        if result == S_FALSE {
            println!("SKIPPED GetWallpaper returned S_FALSE");
            return Ok(false);
        }
        require_ok("GetWallpaper", result)?;
        if image.wide().is_empty() {
            println!("SKIPPED GetWallpaper returned no displayed image");
            return Ok(false);
        }
        let path = PathBuf::from(OsString::from_wide(image.wide()));
        println!("WALLPAPER path={path:?}");
        if let Err(error) = check_file(&path) {
            println!("SKIPPED local image file read unverified ({error})");
            return Ok(false);
        }
        println!("WALLPAPER local_file_readable=true");
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_read_only_invocations() {
        let parse = |args: &[&str]| inspect_requested(args.iter().map(OsString::from));
        assert!(parse(&[]));
        assert!(parse(&["--inspect"]));
        assert!(!parse(&["--reapply-same-image"]));
        assert!(!parse(&["--inspect", "--attach-modern"]));
        assert!(!parse(&["--inspect", "--inspect"]));
    }
}
