// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(any(windows, target_os = "linux"))]
mod launch;
#[cfg(any(windows, target_os = "linux"))]
mod media;
#[cfg(any(windows, target_os = "linux"))]
mod native;
#[cfg(any(windows, target_os = "linux"))]
mod startup;
#[cfg(any(windows, target_os = "linux"))]
mod ui;

#[cfg(any(windows, target_os = "linux"))]
fn main() {
    let directory = std::env::current_dir().unwrap_or_default();
    let request = match launch::parse(std::env::args_os().skip(1), &directory) {
        launch::Arguments::Run(request) => request,
        launch::Arguments::Help => return println!("{}", launch::USAGE),
        launch::Arguments::Version => return println!("Mixdio {}", env!("CARGO_PKG_VERSION")),
        launch::Arguments::Unknown(option) => {
            eprintln!("Unknown option: {option}\n\n{}", launch::USAGE);
            std::process::exit(2);
        }
    };
    // A copy that only passes on its request leaves no trace in the log.
    let mut problem = None;
    let requests = match mixdio_core::settings::AppPaths::discover() {
        Ok(paths) => match launch::start(request, &paths.data) {
            launch::Start::First(requests, error) => {
                problem = error;
                Some(requests)
            }
            launch::Start::Handed => return,
            launch::Start::NotRunning => {
                eprintln!("Mixdio is not running.");
                std::process::exit(1);
            }
        },
        // Starting reports this problem properly.
        Err(_) => None,
    };
    let log_path = startup::init();
    if let Some(error) = problem {
        log::warn!("Other copies of Mixdio cannot reach this one: {error}");
    }
    let run = std::panic::AssertUnwindSafe(|| ui::run(requests));
    match std::panic::catch_unwind(run) {
        Ok(Ok(())) => log::info!("Application closed normally"),
        Ok(Err(error)) => {
            startup::show_error(&format!("{error:#}"), log_path.as_deref());
            std::process::exit(1);
        }
        Err(_) => {
            // The panic hook records the original failure and displays it.
            std::process::exit(1);
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn main() {
    eprintln!(
        "Mixdio currently targets Windows 10/11 and Linux. Run core tests with cargo test -p mixdio-core."
    );
    std::process::exit(1);
}
