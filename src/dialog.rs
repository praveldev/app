//! The native dialog that says the application could not start (AP-R36 to R38).
//!
//! On Linux, `rfd` runs GTK on a thread of its own and waits for it, also when GTK cannot open the display and
//! that thread is gone. So the display is tried first, and the dialog is opened only when it answers.
//!
//! That thread can also never run once Tauri has started GTK: the main loop of GTK then belongs to the main thread,
//! which waits for the dialog. So on Linux a failure of `build` shows none.

use std::thread;

use super::Signals;

/// Whether the window system of this platform keeps a dialog from opening once Tauri has started it.
const STARTED_BLOCKS: bool = cfg!(all(unix, not(target_os = "macos")));

/// Says whether the dialog is shown: only when it is wanted and nobody reads stderr in a terminal (AP-R37), and,
/// where [`STARTED_BLOCKS`], only before Tauri has started the window system, since it would never open.
fn wanted(enabled: bool, is_terminal: bool, started: bool) -> bool {
    enabled && !is_terminal && !(started && STARTED_BLOCKS)
}

/// Returns the text of the dialog. It names no reason, which may hold a password or an address (AP-R36).
fn text(title: &str) -> String {
    format!("{title} could not start.")
}

/// Tells the user that the application with the window title `title` could not start, and waits until the dialog
/// is closed. SIGINT and SIGTERM end the process with exit code 1 meanwhile. `started` says that Tauri has started
/// the window system. Does nothing when the dialog is not [`wanted`], when there is no display, or when the signals
/// cannot be heard.
pub(super) fn tell(enabled: bool, is_terminal: bool, started: bool, title: &str) {
    if !wanted(enabled, is_terminal, started) {
        return;
    }
    if !display_answers() {
        tracing::debug!("no display: the failed start is not shown in a dialog");
        return;
    }
    if let Err(error) = end_on_signal() {
        tracing::warn!("no dialog, because signals could not end it: {error}");
        return;
    }
    // A NUL byte would make `rfd` panic.
    let title = title.replace('\0', "");
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_description(text(&title))
        .set_title(title)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

/// Ends the process on SIGINT or SIGTERM from a thread with a runtime of its own, so that it is heard also when
/// every worker of the application is blocked. Fails when the runtime, the handlers or the thread cannot be made.
fn end_on_signal() -> std::io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    // Registered here, before the dialog can be seen.
    let mut signals = runtime.block_on(async { Signals::new() })?;
    thread::Builder::new()
        .name("pravel-app-dialog".to_owned())
        .spawn(move || {
            runtime.block_on(signals.next());
            std::process::exit(1);
        })?;
    Ok(())
}

/// Says whether the display server of this session takes connections. A server that then refuses this user is not
/// noticed.
#[cfg(all(unix, not(target_os = "macos")))]
fn display_answers() -> bool {
    let set = |name| std::env::var(name).ok().filter(|value| !value.is_empty());
    let runtime_dir = set("XDG_RUNTIME_DIR");
    set("WAYLAND_DISPLAY").is_some_and(|name| wayland_answers(&name, runtime_dir.as_deref()))
        || set("DISPLAY").is_some_and(|display| x11_answers(&display))
}

/// Windows and macOS always have a way to show a dialog, or fail to without waiting.
#[cfg(not(all(unix, not(target_os = "macos"))))]
fn display_answers() -> bool {
    true
}

/// Connects to the socket of a Wayland compositor: a path, or a name in the runtime directory.
#[cfg(all(unix, not(target_os = "macos")))]
fn wayland_answers(name: &str, runtime_dir: Option<&str>) -> bool {
    let path = std::path::Path::new(runtime_dir.unwrap_or_default()).join(name);
    path.is_absolute() && std::os::unix::net::UnixStream::connect(path).is_ok()
}

/// Connects to the X server that `display`, as `[host]:number[.screen]`, names.
#[cfg(all(unix, not(target_os = "macos")))]
fn x11_answers(display: &str) -> bool {
    use std::net::{TcpStream, ToSocketAddrs};

    let Some((host, rest)) = display.rsplit_once(':') else {
        return false;
    };
    let number = rest.split('.').next().unwrap_or_default();
    let Ok(number) = number.parse::<u16>() else {
        return false;
    };
    if host.is_empty() || host == "unix" {
        let socket = format!("/tmp/.X11-unix/X{number}");
        return std::os::unix::net::UnixStream::connect(socket).is_ok();
    }
    let Some(port) = number.checked_add(6000) else {
        return false;
    };
    let limit = std::time::Duration::from_secs(2);
    (host, port).to_socket_addrs().is_ok_and(|mut addresses| {
        addresses.any(|address| TcpStream::connect_timeout(&address, limit).is_ok())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AP-R37: a terminal and `error_dialog(false)` each keep the dialog away.
    #[test]
    fn shown_only_when_wanted_and_without_a_terminal() {
        assert!(wanted(true, false, false));
        assert!(!wanted(true, true, false));
        assert!(!wanted(false, false, false));
        assert!(!wanted(false, true, false));
    }

    /// A dialog that would never open is not tried.
    #[test]
    fn not_shown_where_it_could_not_open() {
        assert_eq!(wanted(true, false, true), !STARTED_BLOCKS);
    }

    /// AP-R36: the text holds the title and nothing else of the failure.
    #[test]
    fn the_text_names_the_window_only() {
        assert_eq!(text("Cats"), "Cats could not start.");
    }

    /// AP-R37: a display that nobody serves is no display.
    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn a_dead_display_does_not_answer() {
        for display in ["", "nonsense", ":x", ":64000", "localhost:64000"] {
            assert!(!x11_answers(display), "{display}");
        }
        assert!(!wayland_answers("no-such-compositor", Some("/tmp")));
        assert!(!wayland_answers("wayland-0", None));
    }
}
