use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};
use yuauy_wallpaper::{
    error::AppError,
    pacing::{FramePacer, normalized_progress},
    settings::{SettingsRuntime, WallpaperSettings},
};

#[test]
fn invalid_or_missing_file_and_failed_source_build_preserve_active_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("settings.yml");
    let initial = WallpaperSettings::parse(r"image_folders: ['C:\舊相片']").unwrap();
    let original_source = vec![PathBuf::from(r"C:\舊相片\圖片.png")];
    let mut runtime = SettingsRuntime::new(initial.clone(), original_source.clone());
    let mut pacers = [FramePacer::new(144.0, 120).unwrap()];
    pacers[0].record_submit(Duration::from_secs(1));
    let deadline = pacers[0].next_deadline();

    assert_eq!(
        runtime.reload_file(&config, &mut pacers, |_| panic!("missing file scanned")),
        Err(AppError::Filesystem(io::ErrorKind::NotFound))
    );
    fs::write(&config, "image_folders: []\nmax_fps: 60\nautostart: false").unwrap();
    assert_eq!(
        runtime.reload_file(&config, &mut pacers, |_| panic!("invalid file scanned")),
        Err(AppError::InvalidYaml)
    );
    fs::write(&config, "image_folders: []\nmax_fps: 60").unwrap();
    assert_eq!(
        runtime.reload_file(&config, &mut pacers, |_| Err(AppError::Filesystem(
            io::ErrorKind::PermissionDenied
        ))),
        Err(AppError::Filesystem(io::ErrorKind::PermissionDenied))
    );
    assert_eq!(runtime.settings(), &initial);
    assert_eq!(runtime.source(), &original_source);
    assert_eq!(pacers[0].next_deadline(), deadline);
    assert_eq!(pacers[0].target_fps(), 120.0);
}

#[test]
fn reload_scans_unicode_path_once_and_recovers_even_with_unchanged_folders() {
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("設定.yaml");
    let yaml = r"image_folders: ['D:\新 相片']";
    fs::write(&config, yaml).unwrap();
    let initial = WallpaperSettings::parse("image_folders: []").unwrap();
    let mut runtime = SettingsRuntime::new(initial, Vec::new());
    let mut scans = 0;
    runtime
        .reload_file(&config, &mut [], |settings| {
            scans += 1;
            assert_eq!(settings.image_folders(), [Path::new(r"D:\新 相片")]);
            Ok(Vec::new())
        })
        .unwrap();
    assert_eq!(scans, 1);
    assert!(runtime.source().is_empty());
    assert_eq!(
        runtime.settings().image_folders(),
        [Path::new(r"D:\新 相片")]
    );

    let photo = PathBuf::from(r"D:\新 相片\貓.png");
    runtime
        .reload_file(&config, &mut [], |settings| {
            scans += 1;
            assert_eq!(settings.image_folders(), [Path::new(r"D:\新 相片")]);
            Ok(vec![photo.clone()])
        })
        .unwrap();
    assert_eq!(scans, 2);
    assert_eq!(runtime.source(), &[photo]);
}

#[test]
fn reload_updates_next_active_frame_without_resetting_last_submit() {
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("settings.yaml");
    let initial = WallpaperSettings::parse("image_folders: []").unwrap();
    let mut runtime = SettingsRuntime::new(initial, ());
    let mut pacers = [
        FramePacer::new(144.0, 120).unwrap(),
        FramePacer::new(60.0, 120).unwrap(),
    ];
    let last_submit = Duration::from_secs(1);
    pacers[0].record_submit(last_submit);
    pacers[1].record_submit(last_submit);
    assert!(pacers[0].ready(last_submit + Duration::from_millis(9)));

    fs::write(
        &config,
        "image_folders: []\nslideshow_interval_seconds: 45\nmax_fps: 60",
    )
    .unwrap();
    runtime
        .reload_file(&config, &mut pacers, |_| Ok(()))
        .unwrap();
    assert_eq!(
        runtime.settings().slideshow_interval(),
        Duration::from_secs(45)
    );
    assert!(!pacers[0].ready(last_submit + Duration::from_millis(9)));
    assert_eq!(pacers[0].next_deadline(), pacers[1].next_deadline());
    assert!(pacers[0].ready(last_submit + Duration::from_millis(17)));

    fs::write(&config, "image_folders: []\nmax_fps: 240").unwrap();
    runtime
        .reload_file(&config, &mut pacers, |_| Ok(()))
        .unwrap();
    assert_eq!(pacers[0].target_fps(), 144.0);
    assert_eq!(pacers[1].target_fps(), 60.0);
    assert_eq!(
        pacers[0].next_deadline(),
        Some(last_submit + pacers[0].minimum_interval())
    );
    assert_eq!(
        normalized_progress(Duration::from_secs(1), Duration::from_secs(2)),
        0.5
    );
}
