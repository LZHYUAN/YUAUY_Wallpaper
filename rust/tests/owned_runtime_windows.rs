#![cfg(windows)]

#[test]
#[ignore = "requires native Windows WIC, CPU sampling and WARP on a private hidden HWND"]
fn owned_smoke_cli() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_yuauy-wallpaper"))
        .arg("--owned-smoke")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    println!("{stdout}{stderr}");
    assert!(output.status.success());
    assert!(stdout.contains("opening_claims=11 startup_cpu_calls=0"));
    assert!(stdout.contains("PASS owned_smoke backend=WARP normal_claims=1"));
}
