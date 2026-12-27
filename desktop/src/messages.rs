// SPDX-License-Identifier: GPL-3.0-or-later
//! The window's own text in English or Brazilian Portuguese, chosen as the
//! panel chooses its language, so both speak the same one.

use std::collections::BTreeMap;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource};
use serde::Serialize;
use unic_langid::langid;

use crate::journal::JournalError;
use crate::journal::act::Fault;
use crate::panel::PanelError;
use crate::sending::SendError;

/// A language of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Language {
    /// English, the default.
    English,
    /// Brazilian Portuguese.
    Portuguese,
}

impl Language {
    /// Portuguese for any `pt` locale, English otherwise. `LC_ALL` wins over
    /// the system locale, as in `elzevir` itself.
    pub(crate) fn choose(lc_all: Option<&str>, system: Option<&str>) -> Self {
        let locale = lc_all.filter(|value| !value.is_empty()).or(system);
        let portuguese = locale.is_some_and(|value| {
            value
                .split(['-', '_', '.', '@'])
                .next()
                .is_some_and(|code| code.eq_ignore_ascii_case("pt"))
        });
        if portuguese {
            Self::Portuguese
        } else {
            Self::English
        }
    }

    /// The language of this session.
    pub(crate) fn current() -> Self {
        let lc_all = std::env::var("LC_ALL").ok();
        Self::choose(lc_all.as_deref(), sys_locale::get_locale().as_deref())
    }
}

/// Labels of the bar and of the separate windows' menu, already in the
/// window's language.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Labels {
    /// Name of the gear while the web view is shown.
    pub(crate) show_panel: String,
    /// Name of the gear while the panel is shown.
    pub(crate) show_catalog: String,
    /// Notice while no server answers.
    pub(crate) server_stopped: String,
    /// Opens a downloaded file.
    pub(crate) open: String,
    /// Opens the folder of a downloaded file.
    pub(crate) folder: String,
    /// Closes the download notice.
    pub(crate) dismiss: String,
    /// Menu of a separate window.
    pub(crate) page: String,
    /// Prints a separate window.
    pub(crate) print: String,
    /// Closes a separate window.
    pub(crate) close: String,
    /// Question when the window closes while a server answers.
    pub(crate) close_question: String,
    /// Closes and leaves the server running.
    pub(crate) close_keep: String,
    /// Stops the server, then closes.
    pub(crate) close_stop: String,
    /// Keeps the window open.
    pub(crate) close_cancel: String,
    /// Notice while the server stops.
    pub(crate) stopping: String,
    /// Installs a waiting update.
    pub(crate) update_install: String,
    /// Leaves the update for later.
    pub(crate) update_later: String,
}

/// Texts of the desk without a server, by the names its script uses.
const DESK: [&str; 42] = [
    "desk-open",
    "desk-open-kept",
    "desk-leave",
    "desk-title",
    "desk-hint",
    "desk-act",
    "desk-checkout",
    "desk-return",
    "desk-payment",
    "desk-card",
    "desk-barcode",
    "desk-amount",
    "desk-record",
    "desk-next-patron",
    "desk-recorded",
    "desk-already",
    "desk-undone",
    "desk-failed",
    "desk-count",
    "desk-none",
    "desk-when",
    "desk-what",
    "desk-undo",
    "desk-unread",
    "desk-send",
    "desk-send-hint",
    "desk-save",
    "desk-saved",
    "desk-erase",
    "desk-erase-question",
    "desk-erase-yes",
    "desk-erased",
    "desk-set-aside",
    "desk-send-now",
    "desk-send-again",
    "desk-branch",
    "desk-sign-in",
    "desk-confirm",
    "desk-received",
    "desk-wait",
    "desk-file",
    "desk-file-hint",
];

/// Formatted messages of one language.
pub(crate) struct Messages(FluentBundle<FluentResource>, Language);

impl Messages {
    /// Loads the embedded translation of `language`.
    pub(crate) fn new(language: Language) -> Result<Self, String> {
        let (id, source) = match language {
            Language::English => (langid!("en"), include_str!("../locales/en.ftl")),
            Language::Portuguese => (langid!("pt-BR"), include_str!("../locales/pt-BR.ftl")),
        };
        let resource = FluentResource::try_new(source.to_owned())
            .map_err(|(_, errors)| format!("{errors:?}"))?;
        let mut bundle = FluentBundle::new_concurrent(vec![id]);
        // The text goes into a terminal and into attributes, where the
        // invisible isolation marks would show or be read aloud.
        bundle.set_use_isolating(false);
        bundle
            .add_resource(resource)
            .map_err(|errors| format!("{errors:?}"))?;
        Ok(Self(bundle, language))
    }

    fn format(&self, key: &str, arguments: &[(&str, String)]) -> String {
        let Some(pattern) = self.0.get_message(key).and_then(|message| message.value()) else {
            // Every key is checked in both languages by the tests below.
            return key.to_owned();
        };
        let mut args = FluentArgs::new();
        for (name, value) in arguments {
            args.set(*name, value.as_str());
        }
        let args = (!arguments.is_empty()).then_some(&args);
        self.0
            .format_pattern(pattern, args, &mut Vec::new())
            .into_owned()
    }

    /// The labels of the bar.
    pub(crate) fn labels(&self) -> Labels {
        Labels {
            show_panel: self.format("gear-show-panel", &[]),
            show_catalog: self.format("gear-show-catalog", &[]),
            server_stopped: self.format("server-stopped", &[]),
            open: self.format("download-open", &[]),
            folder: self.format("download-folder", &[]),
            dismiss: self.format("download-dismiss", &[]),
            page: self.format("menu-page", &[]),
            print: self.format("menu-print", &[]),
            close: self.format("menu-close", &[]),
            close_question: self.format("close-question", &[]),
            close_keep: self.format("close-keep", &[]),
            close_stop: self.format("close-stop", &[]),
            close_cancel: self.format("close-cancel", &[]),
            stopping: self.format("close-stopping", &[]),
            update_install: self.format("update-install", &[]),
            update_later: self.format("update-later", &[]),
        }
    }

    /// The texts of the desk without a server. What the script puts in them later, such as a
    /// count, stays between braces.
    pub(crate) fn desk_labels(&self) -> BTreeMap<&'static str, String> {
        let later = [
            ("count", "{count}".to_owned()),
            ("what", "{what}".to_owned()),
        ];
        DESK.into_iter()
            .map(|key| (key, self.format(key, &later)))
            .collect()
    }

    /// The language, as a page and its scripts name it.
    pub(crate) fn language(&self) -> &'static str {
        match self.1 {
            Language::English => "en",
            Language::Portuguese => "pt-BR",
        }
    }

    /// The server did not stop.
    pub(crate) fn stop_error(&self, error: &crate::sidecar::SidecarError) -> String {
        match error {
            crate::sidecar::SidecarError::Timeout(_) => self.format("error-stop-timeout", &[]),
            other => self.format("error-stop", &[("reason", other.to_string())]),
        }
    }

    /// The notice of a newer version.
    pub(crate) fn update_available(&self, version: &str) -> String {
        self.format("update-available", &[("version", version.to_owned())])
    }

    /// The notice while an update installs.
    pub(crate) fn updating(&self, version: &str) -> String {
        self.format("update-running", &[("version", version.to_owned())])
    }

    /// Why an update did not install.
    pub(crate) fn update_error(&self, error: &crate::updates::UpdateError) -> String {
        use crate::updates::UpdateError;
        match error {
            UpdateError::Install {
                stopped: true,
                error,
            } => self.format("error-update-stopped", &[("reason", error.to_string())]),
            other => self.format("error-update", &[("reason", other.to_string())]),
        }
    }

    /// The clipboard could not be used.
    pub(crate) fn clipboard_error(&self, error: &crate::clipboard::ClipboardError) -> String {
        match error {
            crate::clipboard::ClipboardError::TooLarge(bytes) => {
                self.format("error-input-too-large", &[("bytes", bytes.to_string())])
            }
            crate::clipboard::ClipboardError::System(reason) => {
                self.format("error-clipboard", &[("reason", reason.clone())])
            }
        }
    }

    /// The notice for a finished download.
    pub(crate) fn saved(&self, name: &str) -> String {
        self.format("download-saved", &[("name", name.to_owned())])
    }

    /// The notice for a failed download.
    pub(crate) fn failed(&self) -> String {
        self.format("download-failed", &[])
    }

    /// A file or folder the system could not open.
    pub(crate) fn open_error(&self, error: &std::io::Error) -> String {
        self.format("error-open", &[("reason", error.to_string())])
    }

    /// A download the bar no longer keeps.
    pub(crate) fn forgotten(&self) -> String {
        self.format("error-forgotten", &[])
    }

    /// A panel error in words for the operator.
    pub(crate) fn panel_error(&self, error: &PanelError) -> String {
        match error {
            PanelError::MissingProgram => self.format("error-missing-program", &[]),
            PanelError::AlreadyOpen => self.format("error-already-open", &[]),
            PanelError::NotOpen => self.format("error-not-open", &[]),
            PanelError::Size { columns, rows } => self.format(
                "error-size",
                &[("columns", columns.to_string()), ("rows", rows.to_string())],
            ),
            PanelError::InputTooLarge(bytes) => {
                self.format("error-input-too-large", &[("bytes", bytes.to_string())])
            }
            PanelError::Terminal(reason) => {
                self.format("error-terminal", &[("reason", reason.clone())])
            }
            PanelError::Io(error) => self.format("error-io", &[("reason", error.to_string())]),
        }
    }

    /// Why the journal of the desk did not do what was asked.
    pub(crate) fn journal_error(&self, error: &JournalError) -> String {
        let because = |key, reason: &dyn std::fmt::Display| {
            self.format(key, &[("reason", reason.to_string())])
        };
        match error {
            JournalError::Keychain(reason) => because("offline-error-keychain", reason),
            JournalError::Unreadable => self.format("offline-error-unreadable", &[]),
            JournalError::InUse => self.format("offline-error-in-use", &[]),
            JournalError::Full => self.format("offline-error-full", &[]),
            JournalError::Disk(reason) => because("offline-error-disk", reason),
            JournalError::Seal(reason) => because("offline-error-disk", reason),
        }
    }

    /// Why the journal was not sent.
    pub(crate) fn send_error(&self, error: &SendError) -> String {
        let because = |reason: String| self.format("send-error", &[("reason", reason)]);
        match error {
            SendError::Stopped | SendError::SignIn => self.format("send-error-stopped", &[]),
            SendError::Denied => self.format("send-error-denied", &[]),
            SendError::ModuleOff => self.format("send-error-module", &[]),
            SendError::NoBranch => self.format("send-error-branch", &[]),
            SendError::Answer(_) | SendError::Connection(_) | SendError::Address => {
                because(error.to_string())
            }
        }
    }

    /// The notice after the server received what was sent.
    pub(crate) fn received(&self) -> String {
        self.format("desk-received", &[])
    }

    /// The field that keeps an act from being recorded.
    pub(crate) fn fault(&self, fault: Fault) -> String {
        let key = match fault {
            Fault::Card => "offline-fault-card",
            Fault::Barcode => "offline-fault-barcode",
            Fault::Amount => "offline-fault-amount",
        };
        self.format(key, &[])
    }

    /// A failure of the window itself, such as placing a webview.
    pub(crate) fn window_error(&self, error: &tauri::Error) -> String {
        self.format("error-window", &[("reason", error.to_string())])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEYS: [&str; 48] = [
        "send-error",
        "send-error-stopped",
        "send-error-denied",
        "send-error-module",
        "send-error-branch",
        "offline-error-keychain",
        "offline-error-unreadable",
        "offline-error-in-use",
        "offline-error-full",
        "offline-error-disk",
        "offline-fault-card",
        "offline-fault-barcode",
        "offline-fault-amount",
        "update-available",
        "update-install",
        "update-later",
        "update-running",
        "error-update",
        "error-update-stopped",
        "error-stop-timeout",
        "close-question",
        "close-keep",
        "close-stop",
        "close-cancel",
        "close-stopping",
        "error-stop",
        "error-clipboard",
        "gear-show-panel",
        "gear-show-catalog",
        "server-stopped",
        "download-saved",
        "download-failed",
        "download-open",
        "download-folder",
        "download-dismiss",
        "menu-page",
        "menu-print",
        "menu-close",
        "error-open",
        "error-forgotten",
        "error-missing-program",
        "error-already-open",
        "error-not-open",
        "error-size",
        "error-input-too-large",
        "error-terminal",
        "error-io",
        "error-window",
    ];

    #[test]
    fn the_download_notice_names_the_file() {
        let messages = Messages::new(Language::Portuguese).unwrap();
        assert_eq!(
            messages.saved("carteirinhas.pdf"),
            "Arquivo salvo: carteirinhas.pdf"
        );
    }

    #[test]
    fn portuguese_locales_choose_portuguese_and_lc_all_wins() {
        let choose = Language::choose;
        assert_eq!(choose(None, Some("pt-BR")), Language::Portuguese);
        assert_eq!(choose(None, Some("pt_PT.UTF-8")), Language::Portuguese);
        assert_eq!(choose(None, Some("en-US")), Language::English);
        assert_eq!(choose(None, None), Language::English);
        assert_eq!(choose(Some("C"), Some("pt-BR")), Language::English);
        assert_eq!(
            choose(Some("pt_BR.UTF-8"), Some("en-US")),
            Language::Portuguese
        );
        assert_eq!(choose(Some(""), Some("pt-BR")), Language::Portuguese);
    }

    #[test]
    fn every_message_exists_in_both_languages() {
        for language in [Language::English, Language::Portuguese] {
            let messages = Messages::new(language).unwrap();
            for key in KEYS.into_iter().chain(DESK) {
                assert!(
                    messages.0.get_message(key).is_some(),
                    "{key} missing in {language:?}"
                );
            }
        }
    }

    #[test]
    fn errors_carry_their_values_without_isolation_marks() {
        let messages = Messages::new(Language::Portuguese).unwrap();
        let text = messages.panel_error(&PanelError::Size {
            columns: 1001,
            rows: 24,
        });
        assert_eq!(text, "O tamanho do terminal 1001x24 está fora do limite.");
        let labels = Messages::new(Language::English).unwrap().labels();
        assert_eq!(labels.show_panel, "Show the panel");
        assert_eq!(labels.show_catalog, "Show the catalog (F12)");
    }
}
