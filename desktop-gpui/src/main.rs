#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Clash Studio GPUI desktop host.
//!
//! Increment scope (see `docs/gpui-migration/progress-log.md`): the native
//! window shell, navigation, IME text input, theme/language switching and the
//! overview / proxy / connection / settings samples. Backend hosting, tray,
//! single-instance and system integration are not implemented yet, so every
//! internal host mode exits with an explicit error instead of falling through
//! to the GUI.

mod app;
mod components;
mod i18n;
mod pages;
mod theme;

const INTERNAL_MODES: &[&str] = &[
    "--native-backend",
    "--core-watchdog",
    "--core-helper",
    "--windows-helper",
    "--restore-proxy",
    "--wait-for",
    "--parent",
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    match args.first().map(String::as_str) {
        Some("--version") | Some("-V") => {
            println!("clash-studio-gpui {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Some("--help") | Some("-h") => {
            println!(
                "Clash Studio GPUI host {}\n\nUsage: clash-studio-gpui [internal-mode]\n\nInternal host modes are not implemented in this increment and exit with status 2.",
                env!("CARGO_PKG_VERSION")
            );
            return;
        }
        Some(flag) if INTERNAL_MODES.contains(&flag) => {
            eprintln!(
                "clash-studio-gpui: internal mode {flag} is not implemented by the GPUI host yet; \
                 no window or backend was started."
            );
            std::process::exit(2);
        }
        _ => {}
    }

    app::run();
}
