// SPDX-License-Identifier: GPL-3.0-or-later
//! Durable stop requests shared by console signals, systemd and the Windows SCM.

use std::io;
use tokio::sync::watch;

#[derive(Clone)]
pub(crate) struct Control {
    sender: watch::Sender<bool>,
    #[cfg(windows)]
    native: bool,
}

impl Default for Control {
    fn default() -> Self {
        Self {
            sender: watch::channel(false).0,
            #[cfg(windows)]
            native: false,
        }
    }
}

impl Control {
    #[cfg(windows)]
    pub(crate) fn native() -> Self {
        Self {
            native: true,
            ..Self::default()
        }
    }

    pub(crate) fn request(&self) {
        self.sender.send_replace(true);
    }
    pub(crate) fn requested(&self) -> bool {
        *self.sender.borrow()
    }
    pub(crate) fn receiver(&self) -> watch::Receiver<bool> {
        self.sender.subscribe()
    }
}

pub(crate) async fn wait(mut receiver: watch::Receiver<bool>) {
    // A request is durable even if it arrived before subscription or readiness.
    drop(receiver.wait_for(|stopping| *stopping).await);
}

pub(crate) struct Signals {
    #[cfg(unix)]
    interrupt: tokio::signal::unix::Signal,
    #[cfg(unix)]
    terminate: tokio::signal::unix::Signal,
    #[cfg(windows)]
    console: Option<(
        tokio::signal::windows::CtrlC,
        tokio::signal::windows::CtrlBreak,
    )>,
}

impl Signals {
    pub(crate) fn register(
        #[cfg(windows)] control: &Control,
        #[cfg(not(windows))] _: &Control,
    ) -> io::Result<Self> {
        #[cfg(unix)]
        {
            use tokio::signal::unix::{SignalKind, signal};
            Ok(Self {
                interrupt: signal(SignalKind::interrupt())?,
                terminate: signal(SignalKind::terminate())?,
            })
        }
        #[cfg(windows)]
        {
            Ok(Self {
                console: if control.native {
                    None
                } else {
                    Some((
                        tokio::signal::windows::ctrl_c()?,
                        tokio::signal::windows::ctrl_break()?,
                    ))
                },
            })
        }
        #[cfg(not(any(unix, windows)))]
        {
            Ok(Self {})
        }
    }

    pub(crate) async fn wait(&mut self, control: &Control) {
        #[cfg(unix)]
        tokio::select! { _ = self.interrupt.recv() => {}, _ = self.terminate.recv() => {}, () = wait(control.receiver()) => {} }
        #[cfg(windows)]
        if let Some((interrupt, cancel)) = &mut self.console {
            tokio::select! { _ = interrupt.recv() => {}, _ = cancel.recv() => {}, () = wait(control.receiver()) => {} }
        } else {
            wait(control.receiver()).await;
        }
        #[cfg(not(any(unix, windows)))]
        wait(control.receiver()).await;
        control.request();
    }
}

/// Lets the work of this command go to its end when the terminal window closes
/// (docs/specs/operations/distribution.md, "Personal installation update").
///
/// Listening to the signal once replaces what it does by default for the rest of the process.
#[cfg(unix)]
pub(crate) fn outlive_the_terminal() -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "cannot prepare the update")?;
    let _entered = runtime.enter();
    tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup())
        .map(drop)
        .map_err(|_| "cannot prepare the update".to_owned())
}

/// On Windows the update runs in a process of its own.
#[cfg(not(unix))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the same signature on every system"
)]
pub(crate) fn outlive_the_terminal() -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn stop_is_not_lost_before_a_receiver_subscribes() {
        let control = Control::default();
        control.request();
        assert!(control.requested());
        tokio::time::timeout(
            std::time::Duration::from_millis(100),
            wait(control.receiver()),
        )
        .await
        .unwrap();
    }

    /// The signal a terminal sends as its window closes, sent to the whole test program:
    /// without the listener it would end here.
    #[cfg(unix)]
    #[test]
    fn work_goes_on_when_the_terminal_closes() {
        outlive_the_terminal().unwrap();
        let sent = std::process::Command::new("kill")
            .args(["-HUP", &std::process::id().to_string()])
            .status()
            .unwrap();
        assert!(sent.success());
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}
