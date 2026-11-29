//! Explicit Windows tray host with a synthetic source and an owned WARP sink.
use std::{
    error::Error,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use windows::{
    Win32::{
        Foundation::{HANDLE, WAIT_FAILED},
        Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_SHARE_READ, FILE_SHARE_WRITE, GetDriveTypeW, GetFileInformationByHandle,
        },
        System::SystemInformation::GetSystemDirectoryW,
        UI::WindowsAndMessaging::{
            DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
            PeekMessageW, QS_ALLINPUT, TranslateMessage, WM_QUIT,
        },
    },
    core::PCWSTR,
};

use crate::{
    app_state::{AppCommand, AppRuntime, AppServices, Displays},
    error::AppError,
    monitor::{MonitorBounds, MonitorId, MonitorRecord},
    platform::{FileCatalog, MonotonicClock, SystemMonotonicClock, is_local_windows_path},
    render::{
        RenderBackend,
        d3d11::OwnedSceneSink,
        image_decode::{DecodedImage, ImageFormat},
    },
    settings::WallpaperSettings,
    single_instance::native::DeveloperInstance,
    usage::{UsageMetric, UsageSample, UtilizationSampler},
};

use super::{
    MenuController, SettingsNotice, TrayAction, TrayModel,
    loop_plan::{Step, next_step},
    native::NotificationArea,
};

const RUN_BUDGET: Duration = Duration::from_secs(45);

struct SyntheticSource(PathBuf);

impl FileCatalog for SyntheticSource {
    fn list_paths(&mut self, folders: &[PathBuf]) -> Result<Vec<PathBuf>, &'static str> {
        // Settings may be edited during the smoke. No configured image
        // directory is accessed, even when a reload supplies another path.
        Ok(if folders.contains(&self.0) {
            vec![self.0.join("synthetic.png")]
        } else {
            Vec::new()
        })
    }
}

struct UnknownLoad;

impl UtilizationSampler for UnknownLoad {
    fn sample(&mut self, _: UsageMetric, _: Duration) -> UsageSample {
        UsageSample::Unknown
    }
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let Some(_instance) = DeveloperInstance::try_acquire()? else {
        println!("SKIPPED owned_tray_smoke: developer tray already running");
        return Ok(());
    };
    if DeveloperInstance::try_acquire()?.is_some() {
        return Err("duplicate developer instance acquired the guard".into());
    }

    let temp = std::env::temp_dir().canonicalize()?;
    let folder = temp
        .to_str()
        .and_then(|path| path.strip_prefix(r"\\?\"))
        .filter(|path| is_local_windows_path(path))
        .ok_or("smoke requires a local temporary directory")?;
    let drive = [
        u16::from(folder.as_bytes()[0]),
        b':' as u16,
        b'\\' as u16,
        0,
    ];
    // SAFETY: the drive root is local drive syntax and NUL terminated.
    const DRIVE_FIXED: u32 = 3;
    if unsafe { GetDriveTypeW(PCWSTR(drive.as_ptr())) } != DRIVE_FIXED {
        return Err("smoke requires a fixed local drive".into());
    }
    let files = tempfile::Builder::new()
        .prefix("yuauy-owned-tray-")
        .tempdir_in(folder)?;
    let config = files.path().join("settings.yaml");
    let image_folder = files.path().join("synthetic");
    let yaml = format!(
        "image_folders: ['{}']\nslideshow_interval_seconds: 3\nmax_fps: 30\n",
        image_folder
            .to_str()
            .ok_or("non-Unicode fixture path")?
            .replace('\'', "''"),
    );
    fs::write(&config, &yaml)?;
    let settings = WallpaperSettings::parse(&yaml)?;
    let displays = Displays::new(vec![(
        MonitorRecord::new(
            MonitorId::new("owned-tray-smoke").unwrap(),
            MonitorBounds {
                left: 0,
                top: 0,
                width: 320,
                height: 180,
            },
        ),
        60.0,
    )])?;
    let clock = SystemMonotonicClock::default();
    let mut app = AppRuntime::new(
        settings,
        config.clone(),
        displays,
        AppServices {
            catalog: SyntheticSource(image_folder),
            decoder: |_: &Path| {
                Ok(DecodedImage {
                    format: ImageFormat::Png,
                    width: 16,
                    height: 16,
                    stride: 64,
                    rgba: [36, 134, 171, 255].repeat(16 * 16),
                })
            },
            clock: clock.clone(),
            sampler: UnknownLoad,
            scene_sink: OwnedSceneSink::new(RenderBackend::Warp),
        },
        0,
    );

    let result = (|| -> Result<(), Box<dyn Error>> {
        app.dispatch(AppCommand::Start)?;
        let mut menu = MenuController::default();
        let mut settings_unreadable = false;
        let mut last_model = menu.model(app.tray());
        let mut tray = NotificationArea::new(&last_model)?;
        println!(
            "owned_tray_smoke ready budget_seconds={} duplicate_rejected=true",
            RUN_BUDGET.as_secs()
        );

        let mut message = MSG::default();
        let with_path_notice = |mut model: TrayModel, unreadable| {
            if unreadable {
                model.settings_notice = SettingsNotice::Unreadable;
            }
            model
        };
        loop {
            // SAFETY: read the current thread's queue and dispatch its messages.
            let received = unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() };
            if received && message.message == WM_QUIT {
                return Ok(());
            }
            if clock.elapsed() >= RUN_BUDGET {
                return Ok(());
            }
            if received {
                unsafe {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }

            let remaining = RUN_BUDGET.saturating_sub(clock.elapsed());
            let selection = tray.handle_events(remaining, || {
                menu.refresh(with_path_notice(app.tray(), settings_unreadable))
            })?;
            // Check for shutdown before applying a selection from the modal popup.
            let quit_after_menu = selection.is_some()
                && unsafe {
                    PeekMessageW(&mut message, None, WM_QUIT, WM_QUIT, PM_REMOVE).as_bool()
                };
            if quit_after_menu || clock.elapsed() >= RUN_BUDGET {
                return Ok(());
            }
            if let Some(action) = selection.and_then(|action| menu.select(action)) {
                match action {
                    TrayAction::OpenSettings => {
                        if let Err(error) = app.dispatch_tray(action, |path| {
                            open_settings(&config, path)
                                .map_err(|error| AppError::Filesystem(error.kind()))
                        }) {
                            eprintln!("無法開啟設定檔 ({error})");
                        }
                    }
                    TrayAction::Reload => match validated_config(&config, &config) {
                        Ok(_file) => {
                            app.dispatch_tray(action, |_| Ok(()))?;
                            settings_unreadable = false;
                        }
                        Err(_) => settings_unreadable = true,
                    },
                    TrayAction::Quit => return Ok(()),
                    _ => app.dispatch_tray(action, |_| Ok(()))?,
                }
            }

            let model = menu.model(with_path_notice(app.tray(), settings_unreadable));
            if model != last_model {
                if let Err(error) = tray.update(&model) {
                    eprintln!("無法更新通知區域圖示 ({error})");
                }
                last_model = model;
            }
            let deadline = app.next_deadline();
            match next_step(clock.elapsed(), deadline, RUN_BUDGET) {
                Step::Quit => return Ok(()),
                Step::Tick => app.dispatch(AppCommand::Tick)?,
                Step::Wait(ms) if !received && !tray.has_pending_events() => {
                    // SAFETY: zero handles, waiting only on this UI queue or
                    // the computed timeout. Already queued input also wakes it.
                    if unsafe {
                        MsgWaitForMultipleObjectsEx(None, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
                    } == WAIT_FAILED
                    {
                        return Err(windows::core::Error::from_thread().into());
                    }
                }
                Step::Wait(_) => {}
            }
        }
    })();
    app.dispatch(AppCommand::Quit)?;
    result?;
    files.close()?;
    println!("PASS owned_tray_smoke duplicate_rejected=true");
    Ok(())
}

fn validated_config(owned: &Path, requested: &Path) -> std::io::Result<File> {
    let denied = || std::io::Error::from(std::io::ErrorKind::PermissionDenied);
    if requested != owned {
        return Err(denied());
    }
    // Inspect the file itself without following a reparse point and hold it
    // without delete sharing while the caller reads it or initiates the open.
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(owned)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the file owns a live handle and info is valid output storage.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }
        .map_err(|_| std::io::Error::last_os_error())?;
    let expected = PathBuf::from(format!(r"\\?\{}", owned.display()));
    if !file.metadata()?.is_file()
        || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
        || info.nNumberOfLinks != 1
        || owned.canonicalize()? != expected
    {
        return Err(denied());
    }
    Ok(file)
}

fn open_settings(owned: &Path, requested: &Path) -> std::io::Result<()> {
    let _file = validated_config(owned, requested)?;
    let mut buffer = [0; 260];
    // SAFETY: the API writes only into the supplied UTF-16 buffer.
    let len = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if len == 0 || len >= buffer.len() {
        return Err(std::io::Error::other("system editor directory unavailable"));
    }
    let editor = PathBuf::from(OsString::from_wide(&buffer[..len])).join("notepad.exe");
    Command::new(editor)
        .arg(owned)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}
