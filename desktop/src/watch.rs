// SPDX-License-Identifier: GPL-3.0-or-later
//! Follows the server through `elzevir status --json` and says what the web
//! view should do when its catalog address appears, changes or goes away.

use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use tauri::Url;

use crate::sidecar;

/// Time between two status checks.
const INTERVAL: Duration = Duration::from_secs(2);

/// Checks in a row without an address before the web view gives up the
/// catalog. One failed check, such as a status report that timed out while
/// the server was busy, must not discard what the operator was editing.
const ABSENT_CHECKS: u8 = 2;

/// What the web view does after a check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// Load the catalog. `show` brings the web view forward, only for the
    /// first server seen by a window that opened without one.
    Load {
        /// The catalog address reported by the server.
        url: Url,
        /// Whether the window switches to the web view.
        show: bool,
    },
    /// The server stopped: show the idle page.
    Idle,
}

/// The catalog the web view shows, and what counts as a change.
#[derive(Debug)]
pub(crate) struct Watch {
    catalog: Option<Url>,
    absent: u8,
    first_server: bool,
}

impl Watch {
    /// Starts from the address the window opened with.
    pub(crate) fn new(catalog: Option<Url>) -> Self {
        Self {
            first_server: catalog.is_none(),
            catalog,
            absent: 0,
        }
    }

    /// The step for the address of one check, if anything changed.
    pub(crate) fn observe(&mut self, current: Option<Url>) -> Option<Step> {
        let Some(url) = current else {
            self.catalog.as_ref()?;
            self.absent = self.absent.saturating_add(1);
            if self.absent < ABSENT_CHECKS {
                return None;
            }
            self.catalog = None;
            return Some(Step::Idle);
        };
        self.absent = 0;
        if self.catalog.as_ref() == Some(&url) {
            return None;
        }
        self.catalog = Some(url.clone());
        let show = std::mem::take(&mut self.first_server);
        Some(Step::Load { url, show })
    }
}

/// Checks the server every [`INTERVAL`] on a thread of its own and hands each
/// step to `apply`. The thread lasts as long as the window.
pub(crate) fn spawn(
    program: PathBuf,
    catalog: Option<Url>,
    mut apply: impl FnMut(Step) + Send + 'static,
) -> std::io::Result<()> {
    let mut watch = Watch::new(catalog);
    thread::Builder::new()
        .name("elzevir-status".into())
        .spawn(move || {
            loop {
                thread::sleep(INTERVAL);
                if let Some(step) = watch.observe(sidecar::catalog(&program)) {
                    apply(step);
                }
            }
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn the_first_server_after_opening_without_one_brings_the_catalog_forward() {
        let mut watch = Watch::new(None);
        assert_eq!(watch.observe(None), None);
        let first = url("http://127.0.0.1:7390/");
        assert_eq!(
            watch.observe(Some(first.clone())),
            Some(Step::Load {
                url: first.clone(),
                show: true
            })
        );
        assert_eq!(watch.observe(Some(first.clone())), None);
        assert_eq!(watch.observe(None), None);
        assert_eq!(watch.observe(None), Some(Step::Idle));
        // A later start loads the catalog but leaves the view alone.
        assert_eq!(
            watch.observe(Some(first.clone())),
            Some(Step::Load {
                url: first,
                show: false
            })
        );
    }

    #[test]
    fn a_window_that_opened_on_the_catalog_never_switches_by_itself() {
        let opened = url("http://127.0.0.1:7390/");
        let mut watch = Watch::new(Some(opened.clone()));
        assert_eq!(watch.observe(Some(opened)), None);
        let moved = url("http://127.0.0.1:8080/");
        assert_eq!(
            watch.observe(Some(moved.clone())),
            Some(Step::Load {
                url: moved,
                show: false
            })
        );
    }

    #[test]
    fn one_failed_check_keeps_the_catalog() {
        let opened = url("http://127.0.0.1:7390/");
        let mut watch = Watch::new(Some(opened.clone()));
        assert_eq!(watch.observe(None), None);
        assert_eq!(watch.observe(Some(opened.clone())), None);
        assert_eq!(watch.observe(None), None);
        assert_eq!(watch.observe(Some(opened)), None);
    }

    #[test]
    fn a_stopped_server_shows_the_idle_page_once() {
        let mut watch = Watch::new(Some(url("http://[::1]:7390/")));
        assert_eq!(watch.observe(None), None);
        assert_eq!(watch.observe(None), Some(Step::Idle));
        for _ in 0..300 {
            assert_eq!(watch.observe(None), None);
        }
    }
}
