// SPDX-License-Identifier: GPL-3.0-or-later
//! The web side of the window: the rules every web view follows (links,
//! new windows, downloads), the separate windows for slips and receipts, and
//! the steps that follow the server (`docs/specs/operations/desktop-app.md`).

use std::sync::atomic::{AtomicU64, Ordering};

use tauri::menu::{Menu, MenuItem, Submenu};
use tauri::webview::{DownloadEvent, NewWindowFeatures, NewWindowResponse, WebviewWindowBuilder};
use tauri::{AppHandle, Manager, Url, Webview, WebviewUrl, Window};

use crate::layout::View;
use crate::navigation::{self, BLANK, Decision};
use crate::watch::Step;
use crate::{BAR, Event, MAIN, Shell, WEB, switch};

/// Label prefix of the separate windows.
const SEPARATE: &str = "separate-";
const PRINT: &str = "print";
const CLOSE: &str = "close";

/// Numbers the separate windows, whose labels must differ.
static OPENED: AtomicU64 = AtomicU64::new(0);

/// Opens `url` with the system's browser or mail program.
fn hand_over(url: &Url) {
    if let Err(error) = open::that_detached(url.as_str()) {
        eprintln!("elzevir-desktop: {url}: {error}");
    }
}

/// The navigation rule of every web view.
pub(crate) fn guard(app: AppHandle) -> impl Fn(&Url) -> bool + Send + 'static {
    move |url| match navigation::follow(url, app.state::<Shell>().server().as_ref()) {
        Decision::Stay => true,
        Decision::System => {
            hand_over(url);
            false
        }
        Decision::Refuse => false,
    }
}

/// Links that ask for a new window: a separate window for the server's pages,
/// the system for the rest.
pub(crate) fn new_window(
    app: AppHandle,
) -> impl Fn(Url, NewWindowFeatures) -> NewWindowResponse<tauri::Wry> + Send + 'static {
    move |url, features| match navigation::new_window(&url, app.state::<Shell>().server().as_ref())
    {
        Decision::Stay => match separate(&app, features) {
            Ok(window) => NewWindowResponse::Create { window },
            Err(error) => {
                eprintln!("elzevir-desktop: {error}");
                NewWindowResponse::Deny
            }
        },
        Decision::System => {
            hand_over(&url);
            NewWindowResponse::Deny
        }
        Decision::Refuse => NewWindowResponse::Deny,
    }
}

/// Downloads from the server go to the download folder; the bar names them.
pub(crate) fn download(
    app: AppHandle,
) -> impl Fn(Webview, DownloadEvent<'_>) -> bool + Send + Sync + 'static {
    move |webview, event| {
        let shell = app.state::<Shell>();
        match event {
            // WebKitGTK 2.52 saved `<a download>` files without this event,
            // choosing the folder and numbering itself; the finished event
            // still names the file, so the notice is the same.
            DownloadEvent::Requested { url, destination } => {
                let accepted = navigation::download(&url, shell.server().as_ref());
                if accepted {
                    shell.downloads().start(url, destination.clone());
                }
                accepted
            }
            DownloadEvent::Finished { url, path, success } => {
                let saved = if success {
                    shell.downloads().finish(&url, path)
                } else {
                    shell.downloads().fail(&url);
                    None
                };
                let event = match saved {
                    Some(saved) => Event::Saved {
                        id: saved.id,
                        text: shell.messages.saved(&saved.name),
                    },
                    None => Event::Failed {
                        text: shell.messages.failed(),
                    },
                };
                shell.tell(event);
                close_if_blank(&webview);
                true
            }
            _ => true,
        }
    }
}

/// A separate window that only existed for a download, such as a PDF that
/// `WebKitGTK` cannot show, has nothing left to show.
fn close_if_blank(webview: &Webview) {
    let blank = webview.url().is_ok_and(|url| url.as_str() == BLANK);
    if webview.label().starts_with(SEPARATE) && blank {
        // Best effort: the operator can still close it by hand.
        drop(webview.window().close());
    }
}

/// A window for a slip or receipt. It shares the session of the main web view
/// (the features carry the engine's context) and follows the same rules.
fn separate(app: &AppHandle, features: NewWindowFeatures) -> tauri::Result<tauri::WebviewWindow> {
    let number = OPENED.fetch_add(1, Ordering::Relaxed);
    let shell = app.state::<Shell>();
    let labels = shell.messages.labels();
    let print = MenuItem::with_id(app, PRINT, &labels.print, true, Some("CmdOrCtrl+P"))?;
    let close = MenuItem::with_id(app, CLOSE, &labels.close, true, Some("CmdOrCtrl+W"))?;
    let page = Submenu::with_items(app, &labels.page, true, &[&print, &close])?;
    let menu = Menu::with_items(app, &[&page])?;
    let blank = WebviewUrl::External(Url::parse(BLANK).map_err(tauri::Error::InvalidUrl)?);
    WebviewWindowBuilder::new(app, format!("{SEPARATE}{number}"), blank)
        .title("Elzevir")
        .window_features(features)
        .menu(menu)
        .on_menu_event(|window, event| menu_event(window, &event))
        .on_navigation(guard(app.clone()))
        .on_new_window(new_window(app.clone()))
        .on_download(download(app.clone()))
        .build()
}

fn menu_event(window: &Window, event: &tauri::menu::MenuEvent) {
    let result = match event.id().as_ref() {
        PRINT => window
            .get_webview(window.label())
            .map_or(Ok(()), |webview| webview.print()),
        CLOSE => window.close(),
        _ => Ok(()),
    };
    if let Err(error) = result {
        eprintln!("elzevir-desktop: {error}");
    }
}

/// Follows the server: loads its catalog when it appears or moves, and the
/// idle page when it stops.
pub(crate) fn apply(app: &AppHandle, step: Step) -> tauri::Result<()> {
    let Some(window) = app.get_window(MAIN) else {
        return Ok(());
    };
    let Some(web) = window.get_webview(WEB) else {
        return Ok(());
    };
    let shell = app.state::<Shell>();
    match step {
        Step::Serve { server, load, show } => {
            let catalog = server.catalog.clone();
            // The guard must accept the new origin before the web view goes there.
            shell.set_server(Some(server));
            shell.tell(Event::Server { running: true });
            if load {
                web.navigate(catalog)?;
            }
            // Whoever is serving people without the server goes on until they leave.
            if show && shell.view() != View::Desk {
                switch(&window, &shell, View::Web)?;
                shell.tell(Event::View { view: View::Web });
            }
        }
        Step::Idle => {
            shell.set_server(None);
            shell.tell(Event::Server { running: false });
            // The shell's own pages have a different origin on each system;
            // the bar's address gives it.
            let idle = window
                .get_webview(BAR)
                .and_then(|bar| bar.url().ok())
                .and_then(|bar| bar.join("idle.html").ok());
            if let Some(idle) = idle {
                web.navigate(idle)?;
            }
        }
    }
    Ok(())
}
