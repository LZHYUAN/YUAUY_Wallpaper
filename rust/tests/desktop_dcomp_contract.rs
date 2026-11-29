use std::process::Command;

#[test]
fn default_and_explicit_inspection_keep_the_read_only_cli_contract() {
    for args in [&[][..], &["--inspect"][..]] {
        let out = Command::new(env!("CARGO_BIN_EXE_probe_desktop_dcomp"))
            .args(args)
            .output()
            .expect("probe executable must launch");
        let stdout = String::from_utf8_lossy(&out.stdout);

        match out.status.code() {
            Some(0) if cfg!(windows) => {
                assert!(stdout.starts_with("INSPECT_ONLY "), "{stdout}");
                assert!(stdout.contains("composition=NOT_RUN"), "{stdout}");
            }
            Some(2) => assert!(stdout.starts_with("SKIPPED "), "{stdout}"),
            _ => panic!("unexpected inspection result for {args:?}: {out:?}"),
        }
        assert!(stdout.contains("visual_wallpaper=UNVERIFIED"), "{stdout}");
        assert!(out.stderr.is_empty(), "{out:?}");
    }
}

#[test]
fn legacy_attach_is_refused_before_desktop_access() {
    let out = Command::new(env!("CARGO_BIN_EXE_probe_desktop_dcomp"))
        .arg("--attach")
        .output()
        .expect("probe executable must launch");
    let stderr = String::from_utf8_lossy(&out.stderr);

    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    assert!(
        stderr.starts_with("REFUSED legacy --attach is forbidden"),
        "{stderr}"
    );
}
