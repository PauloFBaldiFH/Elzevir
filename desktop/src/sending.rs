// SPDX-License-Identifier: GPL-3.0-or-later
//! Hands the journal to the server of this window, with the session of the person signed in
//! to its staff interface (`docs/specs/circulation/offline.md`, items 55 to 60).

use std::time::Duration;

use reqwest::header::{COOKIE, LOCATION};
use reqwest::multipart::{Form, Part};
use reqwest::redirect::Policy;
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use serde::{Deserialize, Serialize};
use tauri::Url;

/// The cookie of the staff session (`SESSION_COOKIE` of `elzevir-web`).
pub(crate) const SESSION: &str = "elzevir_session";

const PAGE: &str = "/equipe/circulacao/offline";
const WINDOW: &str = "/equipe/circulacao/offline/janela";
const PREVIEW: &str = "/equipe/circulacao/offline/conferir";
const FILES: &str = "/equipe/circulacao/offline/arquivos/";
const TIMEOUT: Duration = Duration::from_secs(20);

/// Why the journal was not sent. It stays on this computer in every case.
#[derive(Debug, thiserror::Error)]
pub(crate) enum SendError {
    /// No server answers.
    #[error("no server answers")]
    Stopped,
    /// Nobody is signed in to the staff interface of this window.
    #[error("nobody is signed in")]
    SignIn,
    /// The account may not send offline operations.
    #[error("the account may not send offline operations")]
    Denied,
    /// The library has the module of offline circulation off.
    #[error("the module is off")]
    ModuleOff,
    /// The account works at no branch.
    #[error("the account works at no branch")]
    NoBranch,
    /// The server refused the file, or gave an answer that is none of the known ones.
    #[error("the server answered {0}")]
    Answer(StatusCode),
    /// The connection failed.
    #[error("{0}")]
    Connection(#[from] reqwest::Error),
    /// An address could not be built.
    #[error("the address of the server cannot be used")]
    Address,
}

/// A branch where the desk may have been.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Branch {
    pub(crate) id: i64,
    name: String,
    /// Whether the session is at it.
    selected: bool,
}

/// What the server answers before a file is sent.
#[derive(Debug, Deserialize)]
pub(crate) struct Ready {
    /// What the form asks for.
    pub(crate) csrf: String,
    /// Where the desk may have been.
    pub(crate) branches: Vec<Branch>,
    /// Whether it has the file asked about.
    pub(crate) received: bool,
}

/// The page of the offline operations, which asks to sign in first.
pub(crate) fn page(base: &Url) -> Result<Url, SendError> {
    base.join(PAGE).map_err(|_| SendError::Address)
}

/// Whether `url` is the page of a file that the server received.
pub(crate) fn is_received_file(url: &Url) -> bool {
    url.path().starts_with(FILES)
}

/// Where the server says that the file read waits for its confirmation: only that page, and
/// only on the same server.
fn preview(base: &Url, location: Option<&str>) -> Option<Url> {
    base.join(location?)
        .ok()
        .filter(|url| url.origin() == base.origin() && url.path() == PREVIEW)
}

/// `reqwest` builds no client without a provider, not even one that only speaks plain HTTP.
#[expect(
    deprecated,
    reason = "the updater installs this same provider, and the other one needs a C toolchain"
)]
fn have_cryptography() {
    // Fails when the updater installed it first, which serves as well.
    drop(rustls::crypto::ring::default_provider().install_default());
}

/// A person signed in to the server.
pub(crate) struct Sender {
    client: Client,
    base: Url,
    session: String,
}

impl Sender {
    /// Speaks to the server at `base` as the person of `session`.
    pub(crate) fn new(base: Url, session: String) -> Result<Self, SendError> {
        have_cryptography();
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .timeout(TIMEOUT)
            .build()?;
        Ok(Self {
            client,
            base,
            session,
        })
    }

    fn address(&self, path: &str) -> Result<Url, SendError> {
        self.base.join(path).map_err(|_| SendError::Address)
    }

    async fn asked(&self, request: RequestBuilder) -> Result<Response, SendError> {
        let session = format!("{SESSION}={}", self.session);
        Ok(request.header(COOKIE, session).send().await?)
    }

    /// Asks what a sending needs, and whether the file `digest` was received.
    pub(crate) async fn ready(&self, digest: Option<&str>) -> Result<Ready, SendError> {
        let request = self
            .client
            .get(self.address(WINDOW)?)
            .query(&[("resumo", digest.unwrap_or_default())]);
        let answer = self.asked(request).await?;
        match answer.status() {
            StatusCode::OK => Ok(answer.json().await?),
            StatusCode::SEE_OTHER => Err(SendError::SignIn),
            StatusCode::FORBIDDEN => Err(SendError::Denied),
            StatusCode::NOT_FOUND => Err(SendError::ModuleOff),
            other => Err(SendError::Answer(other)),
        }
    }

    /// Sends the file as the desk of `branch`, and gives the page where it is confirmed.
    pub(crate) async fn send(
        &self,
        csrf: &str,
        branch: i64,
        file: String,
    ) -> Result<Url, SendError> {
        let form = Form::new()
            .text("csrf", csrf.to_owned())
            .text("biblioteca", branch.to_string())
            .part("arquivo", Part::text(file).file_name("elzevir-offline.koc"));
        let answer = self
            .asked(self.client.post(self.address(PAGE)?).multipart(form))
            .await?;
        let location = answer
            .headers()
            .get(LOCATION)
            .and_then(|location| location.to_str().ok());
        match (answer.status(), preview(&self.base, location)) {
            (StatusCode::SEE_OTHER, Some(url)) => Ok(url),
            (StatusCode::SEE_OTHER, None) => Err(SendError::SignIn),
            (StatusCode::FORBIDDEN, _) => Err(SendError::Denied),
            (other, _) => Err(SendError::Answer(other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sender_is_built_before_any_check_for_updates() {
        let base = Url::parse("http://127.0.0.1:7390/equipe").unwrap();
        assert!(Sender::new(base.clone(), "session".to_owned()).is_ok());
        assert!(Sender::new(base, "session".to_owned()).is_ok());
    }

    #[test]
    fn only_the_preview_of_the_same_server_is_followed() {
        let base = Url::parse("http://127.0.0.1:7390/equipe").unwrap();
        let goes = |location: &str| preview(&base, Some(location)).map(String::from);
        assert_eq!(
            goes("/equipe/circulacao/offline/conferir?envio=abc").as_deref(),
            Some("http://127.0.0.1:7390/equipe/circulacao/offline/conferir?envio=abc")
        );
        assert_eq!(goes("/equipe/login"), None);
        assert_eq!(
            goes("http://other/equipe/circulacao/offline/conferir"),
            None
        );
        assert_eq!(goes("//other/equipe/circulacao/offline/conferir"), None);
        assert_eq!(preview(&base, None), None);
    }

    #[test]
    fn the_page_of_a_file_is_told_from_the_others() {
        let is = |path: &str| {
            let url = Url::parse("http://127.0.0.1:7390").unwrap().join(path);
            is_received_file(&url.unwrap())
        };
        assert!(is("/equipe/circulacao/offline/arquivos/7"));
        assert!(!is("/equipe/circulacao/offline/conferir?envio=/arquivos/7"));
        assert!(!is("/equipe/circulacao/offline"));
    }
}
