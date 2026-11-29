use std::{path::Path, time::Duration};
use yuauy_wallpaper::{platform::UsageMetric, settings::WallpaperSettings};

#[test]
fn required_paths_and_approved_defaults() {
    let yaml = r"image_folders: ['D:\相片\桌布']";
    let settings = WallpaperSettings::parse(yaml).unwrap();
    assert_eq!(settings.image_folders(), [Path::new(r"D:\相片\桌布")]);
    assert_eq!(settings.slideshow_interval(), Duration::from_secs(30));
    assert_eq!(settings.max_fps().get(), 120);
    assert!(settings.load_guard().enabled);
    assert_eq!(settings.load_guard().metric, UsageMetric::GpuTotal);
    assert_eq!(settings.load_guard().threshold_percent, 60.0);
    assert!(
        WallpaperSettings::parse(include_str!(
            "../../specs/001-rust-wallpaper-app/contracts/config.example.yaml"
        ))
        .is_ok()
    );
    assert!(WallpaperSettings::parse("{}").is_err());
}

#[test]
fn explicit_settings_and_threshold_endpoints() {
    for threshold in [0.0, 59.9, 100.0] {
        let settings = WallpaperSettings::parse(&format!(
            "image_folders: []\nslideshow_interval_seconds: 45\nmax_fps: 240\n\
             load_guard: {{enabled: false, metric: cpu_total, threshold_percent: {threshold}}}"
        ))
        .unwrap();
        assert!(settings.image_folders().is_empty());
        assert_eq!(settings.slideshow_interval(), Duration::from_secs(45));
        assert_eq!(settings.max_fps().get(), 240);
        assert!(!settings.load_guard().enabled);
        assert_eq!(settings.load_guard().metric, UsageMetric::CpuTotal);
        assert_eq!(settings.load_guard().threshold_percent, threshold);
    }
}

#[test]
fn schema_rejects_unknown_duplicate_tagged_and_mistyped_values() {
    for line in [
        "max_fps: 0",
        "max_fps: -1",
        "max_fps: 1.5",
        "max_fps: '120'",
        "max_fps: 4294967296",
        "max_fps: null",
        "max_fps: !custom 120",
        "slideshow_interval_seconds: 0",
        "slideshow_interval_seconds: -1",
        "slideshow_interval_seconds: 30.0",
        "slideshow_interval_seconds: 18446744073709551616",
        "max_fps: 60\nmax_fps: 120",
        "image_folders: []",
        "autostart: true",
        "load_guard: {pause_at_percent: 70}",
        "load_guard: {resume_at_percent: 50}",
        "load_guard: {extra: true}",
        "load_guard: {threshold_percent: 60, threshold_percent: 50}",
        "load_guard: {threshold_percent: -0.1}",
        "load_guard: {threshold_percent: 100.1}",
        "load_guard: {threshold_percent: .nan}",
        "load_guard: {threshold_percent: .inf}",
        "load_guard: {threshold_percent: '60'}",
        "load_guard: {metric: gpu_engine}",
        "load_guard: {enabled: 'true'}",
        "load_guard: {metric: !cpu_total}",
        "load_guard: [true, gpu_total, 60]",
        "load_guard: null",
        "---\nimage_folders: []",
    ] {
        let input = format!("image_folders: []\n{line}");
        assert!(WallpaperSettings::parse(&input).is_err(), "{line}");
    }
    assert!(WallpaperSettings::parse("[[], 30, 120, {}]").is_err());
    assert!(WallpaperSettings::parse("!custom {image_folders: []}").is_err());
    assert!(WallpaperSettings::parse("").is_err());
}

#[test]
fn paths_are_unique_local_windows_directories() {
    for value in [
        r"'C:\相片'",
        r"[true]",
        r"['relative']",
        r"['C:相片']",
        r"['\\server\share']",
        r"['\\.\C:\Pictures']",
        r"['C:\Pictures\..\Private']",
        r"['C:\Pictures', 'c:/pictures/']",
        r"['C:\Pictures*']",
        r"['C:\NUL.txt']",
        r"['C:\Pictures.']",
        r"['']",
        r"[] trailing",
    ] {
        assert!(
            WallpaperSettings::parse(&format!("image_folders: {value}")).is_err(),
            "{value}"
        );
    }
    assert!(WallpaperSettings::parse(r"image_folders: ['C:\', 'D:/相片/']").is_ok());
}

#[test]
fn diagnostic_does_not_expose_yaml_or_private_paths() {
    let error = WallpaperSettings::parse(r"image_folders: ['private-photo-path']").unwrap_err();
    assert!(!error.to_string().contains("private-photo-path"));
    assert!(!format!("{error:?}").contains("private-photo-path"));
}
