// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a link in the web view may go: the server's own pages stay in the
//! window, other web and mail addresses go to the system, anything else is
//! refused (`docs/specs/operations/desktop-app.md`, item 6).

use tauri::Url;

use crate::sidecar::Server;

/// What happens to a link followed in the web view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Decision {
    /// The web view goes there.
    Stay,
    /// The system's browser or mail program opens it.
    System,
    /// Nothing happens.
    Refuse,
}

/// The empty page of a window that has no content yet.
pub(crate) const BLANK: &str = "about:blank";

/// Content served by the shell itself, whose address differs by platform.
pub(crate) fn local(url: &Url) -> bool {
    url.scheme() == "tauri" || (url.scheme() == "http" && url.host_str() == Some("tauri.localhost"))
}

/// A link followed in the main web view or in a separate window.
pub(crate) fn follow(url: &Url, server: Option<&Server>) -> Decision {
    // A separate window starts empty before the engine loads its page.
    let blank = url.as_str() == BLANK;
    if blank || local(url) || server.is_some_and(|server| server.owns(url)) {
        Decision::Stay
    } else if matches!(url.scheme(), "http" | "https" | "mailto") {
        Decision::System
    } else {
        Decision::Refuse
    }
}

/// A link that asks for a new window. The shell's own pages never open in
/// one: they belong to the main window.
pub(crate) fn new_window(url: &Url, server: Option<&Server>) -> Decision {
    match follow(url, server) {
        Decision::Stay if local(url) || url.as_str() == BLANK => Decision::Refuse,
        decision => decision,
    }
}

/// A download, accepted only from the server.
pub(crate) fn download(url: &Url, server: Option<&Server>) -> bool {
    server.is_some_and(|server| server.owns(url))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    fn server() -> Server {
        Server {
            catalog: url("http://127.0.0.1:7390/"),
            staff: Some(url("http://127.0.0.1:7391/equipe")),
        }
    }

    #[test]
    fn the_server_and_the_shell_stay_and_the_rest_goes_to_the_system() {
        let server = server();
        let follow = |text| follow(&url(text), Some(&server));
        assert_eq!(follow("http://127.0.0.1:7390/busca?q=x"), Decision::Stay);
        assert_eq!(
            follow("http://127.0.0.1:7391/equipe/leitores"),
            Decision::Stay
        );
        assert_eq!(follow("tauri://localhost/idle.html"), Decision::Stay);
        assert_eq!(follow("http://tauri.localhost/idle.html"), Decision::Stay);
        assert_eq!(follow("https://www.loc.gov/bibframe/"), Decision::System);
        assert_eq!(follow("http://192.0.2.10:7390/"), Decision::System);
        assert_eq!(follow("mailto:biblioteca@example.org"), Decision::System);
        assert_eq!(follow("file:///etc/passwd"), Decision::Refuse);
        assert_eq!(follow("javascript:alert(1)"), Decision::Refuse);
        assert_eq!(follow("about:blank"), Decision::Stay);
    }

    #[test]
    fn without_a_server_only_the_shell_stays() {
        assert_eq!(
            follow(&url("http://127.0.0.1:7390/"), None),
            Decision::System
        );
        assert_eq!(
            follow(&url("tauri://localhost/idle.html"), None),
            Decision::Stay
        );
    }

    #[test]
    fn new_windows_open_the_server_only() {
        let server = server();
        let open = |text| new_window(&url(text), Some(&server));
        assert_eq!(
            open("http://127.0.0.1:7391/equipe/leitores/1/recibo"),
            Decision::Stay
        );
        assert_eq!(open("tauri://localhost/index.html"), Decision::Refuse);
        assert_eq!(open("https://example.org/"), Decision::System);
        assert_eq!(open("about:blank"), Decision::Refuse);
    }

    #[test]
    fn downloads_come_only_from_the_server() {
        let server = server();
        assert!(download(
            &url("http://127.0.0.1:7390/equipe/marc.mrc"),
            Some(&server)
        ));
        assert!(!download(
            &url("https://example.org/file.pdf"),
            Some(&server)
        ));
        assert!(!download(&url("data:text/plain,x"), Some(&server)));
        assert!(!download(&url("http://127.0.0.1:7390/x"), None));
    }
}
