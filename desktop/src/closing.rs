// SPDX-License-Identifier: GPL-3.0-or-later
//! Closing the window while a server answers: the bar asks whether to keep it
//! running or stop it (`docs/specs/operations/desktop-app.md`, item 8).

use std::sync::atomic::Ordering;
use std::thread;

use tauri::{AppHandle, Manager};

use crate::{Event, Shell, sidecar};

/// What a request to close the main window does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Close {
    /// No server answers: close at once.
    Now,
    /// Ask in the bar whether to keep the server or stop it.
    Ask,
    /// The server is already stopping; the window closes when it has.
    Wait,
}

/// The decision for a close request.
pub(crate) fn decide(running: bool, stopping: bool) -> Close {
    if stopping {
        Close::Wait
    } else if running {
        Close::Ask
    } else {
        Close::Now
    }
}

/// The operator asked to close the main window.
pub(crate) fn requested(app: &AppHandle) {
    let shell = app.state::<Shell>();
    let stopping = shell.stopping.load(Ordering::SeqCst);
    match decide(shell.server().is_some(), stopping) {
        Close::Now => app.exit(0),
        Close::Ask => shell.tell(Event::Closing),
        Close::Wait => {}
    }
}

/// Stops the server, then closes. A failure keeps the window open and says
/// why in the bar.
pub(crate) fn stop_and_close(app: &AppHandle) {
    let shell = app.state::<Shell>();
    if shell.stopping.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(program) = shell.program.clone() else {
        app.exit(0);
        return;
    };
    shell.tell(Event::Stopping);
    let handle = app.clone();
    let started = thread::Builder::new()
        .name("elzevir-close".into())
        .spawn(move || {
            let shell = handle.state::<Shell>();
            match sidecar::stop(&program) {
                Ok(()) => handle.exit(0),
                Err(error) => {
                    shell.stopping.store(false, Ordering::SeqCst);
                    shell.tell(Event::StopFailed {
                        text: shell.messages.stop_error(&error),
                    });
                }
            }
        });
    if let Err(error) = started {
        shell.stopping.store(false, Ordering::SeqCst);
        shell.tell(Event::StopFailed {
            text: shell
                .messages
                .stop_error(&sidecar::SidecarError::Start(error)),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_running_server_makes_the_window_ask() {
        assert_eq!(decide(false, false), Close::Now);
        assert_eq!(decide(true, false), Close::Ask);
        assert_eq!(decide(true, true), Close::Wait);
        assert_eq!(decide(false, true), Close::Wait);
    }
}
