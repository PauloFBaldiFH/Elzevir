// SPDX-License-Identifier: GPL-3.0-or-later
//! Follows the server through `elzevir status --json` and says what the web
//! view should do when its addresses appear, change or go away.

use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use crate::sidecar::{self, Server};

/// Time between two status checks.
const INTERVAL: Duration = Duration::from_secs(2);

/// Checks in a row without an address before the web view gives up the
/// catalog. One failed check, such as a status report that timed out while
/// the server was busy, must not discard what the operator was editing.
const ABSENT_CHECKS: u8 = 2;

/// What the web view does after a check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// A server answers. `load` is set when its catalog moved, so the web
    /// view goes there; `show` brings the web view forward, only for the
    /// first server seen by a window that opened without one.
    Serve {
        /// The addresses reported by the server.
        server: Server,
        /// Whether the web view loads the catalog.
        load: bool,
        /// Whether the window switches to the web view.
        show: bool,
    },
    /// The server stopped: show the idle page.
    Idle,
}

/// The server the web view shows, and what counts as a change.
#[derive(Debug)]
pub(crate) struct Watch {
    server: Option<Server>,
    absent: u8,
    first_server: bool,
}

impl Watch {
    /// Starts from the server the window opened with.
    pub(crate) fn new(server: Option<Server>) -> Self {
        Self {
            first_server: server.is_none(),
            server,
            absent: 0,
        }
    }

    /// The step for the addresses of one check, if anything changed.
    pub(crate) fn observe(&mut self, current: Option<Server>) -> Option<Step> {
        let Some(server) = current else {
            self.server.as_ref()?;
            self.absent = self.absent.saturating_add(1);
            if self.absent < ABSENT_CHECKS {
                return None;
            }
            self.server = None;
            return Some(Step::Idle);
        };
        self.absent = 0;
        if self.server.as_ref() == Some(&server) {
            return None;
        }
        let load = self
            .server
            .as_ref()
            .is_none_or(|previous| previous.catalog != server.catalog);
        self.server = Some(server.clone());
        let show = std::mem::take(&mut self.first_server);
        Some(Step::Serve { server, load, show })
    }
}

/// Checks the server every [`INTERVAL`] on a thread of its own and hands each
/// step to `apply`. The thread lasts as long as the window.
pub(crate) fn spawn(
    program: PathBuf,
    server: Option<Server>,
    mut apply: impl FnMut(Step) + Send + 'static,
) -> std::io::Result<()> {
    let mut watch = Watch::new(server);
    thread::Builder::new()
        .name("elzevir-status".into())
        .spawn(move || {
            loop {
                thread::sleep(INTERVAL);
                if let Some(step) = watch.observe(sidecar::server(&program)) {
                    apply(step);
                }
            }
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::Url;

    fn server(catalog: &str) -> Server {
        Server {
            catalog: Url::parse(catalog).unwrap(),
            staff: None,
        }
    }

    fn serve(server: &Server, load: bool, show: bool) -> Step {
        Step::Serve {
            server: server.clone(),
            load,
            show,
        }
    }

    #[test]
    fn the_first_server_after_opening_without_one_brings_the_catalog_forward() {
        let mut watch = Watch::new(None);
        assert_eq!(watch.observe(None), None);
        let first = server("http://127.0.0.1:7390/");
        assert_eq!(
            watch.observe(Some(first.clone())),
            Some(serve(&first, true, true))
        );
        assert_eq!(watch.observe(Some(first.clone())), None);
        assert_eq!(watch.observe(None), None);
        assert_eq!(watch.observe(None), Some(Step::Idle));
        // A later start loads the catalog but leaves the view alone.
        assert_eq!(
            watch.observe(Some(first.clone())),
            Some(serve(&first, true, false))
        );
    }

    #[test]
    fn a_window_that_opened_on_the_catalog_never_switches_by_itself() {
        let opened = server("http://127.0.0.1:7390/");
        let mut watch = Watch::new(Some(opened.clone()));
        assert_eq!(watch.observe(Some(opened)), None);
        let moved = server("http://127.0.0.1:8080/");
        assert_eq!(
            watch.observe(Some(moved.clone())),
            Some(serve(&moved, true, false))
        );
    }

    #[test]
    fn a_new_staff_address_updates_the_rules_without_reloading() {
        let opened = server("http://127.0.0.1:7390/");
        let mut watch = Watch::new(Some(opened.clone()));
        let separate = Server {
            staff: Some(Url::parse("http://127.0.0.1:7391/equipe").unwrap()),
            ..opened
        };
        assert_eq!(
            watch.observe(Some(separate.clone())),
            Some(serve(&separate, false, false))
        );
    }

    #[test]
    fn one_failed_check_keeps_the_catalog() {
        let opened = server("http://127.0.0.1:7390/");
        let mut watch = Watch::new(Some(opened.clone()));
        assert_eq!(watch.observe(None), None);
        assert_eq!(watch.observe(Some(opened.clone())), None);
        assert_eq!(watch.observe(None), None);
        assert_eq!(watch.observe(Some(opened)), None);
    }

    #[test]
    fn a_stopped_server_shows_the_idle_page_once() {
        let mut watch = Watch::new(Some(server("http://[::1]:7390/")));
        assert_eq!(watch.observe(None), None);
        assert_eq!(watch.observe(None), Some(Step::Idle));
        for _ in 0..300 {
            assert_eq!(watch.observe(None), None);
        }
    }
}
