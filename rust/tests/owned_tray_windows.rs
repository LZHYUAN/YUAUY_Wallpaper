#![cfg(all(windows, feature = "developer-settings"))]

use yuauy_wallpaper::single_instance::native::DeveloperInstance;

static INSTANCE_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn duplicate_native_instance_is_rejected_until_guard_drops() {
    let _test = INSTANCE_TEST.lock().unwrap();
    let first = DeveloperInstance::try_acquire().unwrap().unwrap();
    assert!(DeveloperInstance::try_acquire().unwrap().is_none());
    drop(first);
    assert!(DeveloperInstance::try_acquire().unwrap().is_some());
}

#[test]
#[ignore = "requires interactive Windows Explorer notification area and an owned WARP surface"]
fn owned_tray_smoke_cli() {
    let _test = INSTANCE_TEST.lock().unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_yuauy-wallpaper"))
        .arg("--owned-tray-smoke")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    println!("{stdout}{stderr}");
    assert!(output.status.success());
    assert!(stdout.contains("PASS owned_tray_smoke duplicate_rejected=true"));
}
