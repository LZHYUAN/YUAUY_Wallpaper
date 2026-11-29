//! Opt-in DirectComposition diagnostic. Defaults to read-only inspection.

fn main() -> std::process::ExitCode {
    yuauy_wallpaper::shell::desktop_host::dcomp_diagnostic::run_cli(std::env::args().skip(1))
}
