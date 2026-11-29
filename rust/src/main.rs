//! Native entry point. The desktop gate leaves only explicit smoke paths enabled.
use std::process::ExitCode;

#[cfg(windows)]
mod owned_smoke;

#[cfg(windows)]
fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mode = args.next();
    if args.next().is_none() {
        match mode.as_deref() {
            Some("--owned-smoke") => {
                return match owned_smoke::run() {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(error) => {
                        eprintln!("FAIL owned_smoke: {error}");
                        ExitCode::FAILURE
                    }
                };
            }
            Some("--shell-smoke") => {
                return match yuauy_wallpaper::shell::native::run_smoke(400) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(error) => {
                        eprintln!("FAIL shell_smoke: {error}");
                        ExitCode::FAILURE
                    }
                };
            }
            _ => {}
        }
    }
    eprintln!(
        "YUAUY Wallpaper: developer commands are --owned-smoke and --shell-smoke. Desktop startup remains gated."
    );
    ExitCode::FAILURE
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("SKIPPED: --owned-smoke and --shell-smoke require Windows.");
    ExitCode::FAILURE
}
