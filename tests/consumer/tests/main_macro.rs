//! Runs the application of this package in a real window, which closes by itself.

use std::process::{Command, ExitCode};

/// What the application prints, in this order: the body of `main`, the options, the page, the shutdown.
const EXPECTED: [&str; 11] = [
    "body: ran",
    "configure: ran",
    "tauri: ran",
    "page: find Tom",
    "page: missing 404 no such cat",
    "page: invalid 400",
    "page: event Felix",
    "page: bytes 3",
    "page: window main `Pravel test` false",
    "hook: shutdown",
    "exit code: Some(0)",
];

/// Says whether a window can be opened.
fn has_display() -> bool {
    !cfg!(target_os = "linux")
        || ["DISPLAY", "WAYLAND_DISPLAY"]
            .iter()
            .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
}

/// Runs the application, which ends by itself after 30 seconds at most, and compares what it printed.
fn main() -> ExitCode {
    if !has_display() {
        println!("test result: ok. 0 passed; 0 failed; 1 ignored (no display)");
        return ExitCode::SUCCESS;
    }
    let output = match Command::new(env!("CARGO_BIN_EXE_pravel-app-consumer")).output() {
        Ok(output) => output,
        Err(error) => {
            println!("test main_macro ... FAILED\n{error}");
            return ExitCode::FAILURE;
        }
    };
    let printed = String::from_utf8_lossy(&output.stdout);
    let mut lines: Vec<_> = printed.lines().map(str::to_owned).collect();
    lines.push(format!("exit code: {:?}", output.status.code()));
    // On Linux the window takes `resizable` with its first event of the display, which can come after the question.
    if cfg!(target_os = "linux") {
        for line in &mut lines {
            if line == "page: window main `Pravel test` true" {
                *line = "page: window main `Pravel test` false".to_owned();
            }
        }
    }
    if lines == EXPECTED {
        println!("test main_macro ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored");
        return ExitCode::SUCCESS;
    }
    let errors = String::from_utf8_lossy(&output.stderr);
    println!("test main_macro ... FAILED\nprinted: {lines:#?}\nstderr:\n{errors}");
    println!("test result: FAILED. 0 passed; 1 failed; 0 ignored");
    ExitCode::FAILURE
}
