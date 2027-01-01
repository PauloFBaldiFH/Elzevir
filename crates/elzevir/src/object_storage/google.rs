// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's own Google Drive as the remote folder.
//!
//! The person opens a link, chooses the account at Google and allows Elzevir to keep files
//! there. Google answers through the browser to an address of this computer, so no server
//! of the project takes part. The permission (`drive.file`) covers only the files that
//! Elzevir itself creates, and is kept beside the other storage credentials.
use super::{DENIED, INTERRUPTED};
use axum::{
    extract::{RawQuery, State},
    http::{HeaderMap, Request, Response, StatusCode, header},
    response::IntoResponse as _,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use opendal::{
    Buffer, ErrorKind, HttpBody, HttpTransport, HttpTransporter, Operator, services::Gdrive,
};
use sha2::{Digest as _, Sha256};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, mpsc};
use zeroize::Zeroizing;

const AUTHORIZE: &str = "https://accounts.google.com/o/oauth2/v2/auth";
/// Where the owner of a code turns Google Drive on for it.
const ACTIVATE: &str = "https://console.cloud.google.com/apis/library/drive.googleapis.com";
const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
/// How long Google has to answer what is not a copy.
const ANSWER: Duration = Duration::from_mins(1);
const API: &str = "https://www.googleapis.com";
/// The folder that appears in the person's Drive.
pub(super) const FOLDER: &str = "Elzevir";
/// What the settings keep as the address of this kind of folder.
pub(super) const ADDRESS: &str = "https://www.googleapis.com/drive";
/// How long the link waits. Other tasks of the server wait with it.
const PATIENCE: Duration = Duration::from_mins(10);

pub(crate) const REFUSED: &str = "The authorization was refused or cancelled.";
pub(crate) const EXPIRED: &str = "Nobody used the authorization link in time.";
pub(crate) const WRONG_KEY: &str = "Google does not recognize the ID or the secret of this code.";
pub(crate) const FULL: &str = "The remote account has no free space.";

/// The code that a person generates in their own Google account and gives to Elzevir. Google
/// asks for one from every program; with this one, only that account can authorize.
#[derive(Clone, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Key {
    id: String,
    secret: Zeroizing<String>,
}

impl Key {
    pub(crate) fn new(id: &str, secret: &str) -> Result<Self, String> {
        let (id, secret) = (id.trim(), secret.trim());
        if !valid_id(id)
            || secret.is_empty()
            || secret.len() > 256
            || !secret.bytes().all(|byte| byte.is_ascii_graphic())
        {
            return Err(WRONG_KEY.into());
        }
        Ok(Self {
            id: id.to_owned(),
            secret: Zeroizing::new(secret.to_owned()),
        })
    }

    /// Reads the file that Google offers when the code is generated.
    pub(super) fn from_file(bytes: &[u8]) -> Result<Self, String> {
        #[derive(serde::Deserialize)]
        struct File {
            installed: Installed,
        }
        #[derive(serde::Deserialize)]
        struct Installed {
            client_id: String,
            client_secret: Zeroizing<String>,
        }
        let file: File = serde_json::from_slice(bytes)
            .map_err(|_| "This is not the file of a code for desktop apps.")?;
        Self::new(&file.installed.client_id, &file.installed.client_secret)
    }

    pub(super) fn id(&self) -> &str {
        &self.id
    }

    /// The page that turns Google Drive on for this code.
    fn activation(&self) -> String {
        // The ID starts with the number of the project that Google created for it.
        match self.id.split_once('-') {
            Some((project, _)) if project.bytes().all(|byte| byte.is_ascii_digit()) => {
                format!("{ACTIVATE}?project={project}")
            }
            _ => ACTIVATE.to_owned(),
        }
    }
}

pub(super) fn valid_id(id: &str) -> bool {
    id.len() <= 200
        && id
            .strip_suffix(".apps.googleusercontent.com")
            .is_some_and(|start| {
                !start.is_empty()
                    && start
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            })
}

/// What the library's computer keeps to send copies: the code and the permission given to it.
#[derive(Clone, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Permission {
    pub(super) key: Key,
    refresh: Zeroizing<String>,
}

/// Where Google answers. Tests put a stand-in in its place.
#[derive(Clone, Debug)]
pub(super) struct Service {
    token: String,
    api: String,
    client: reqwest::Client,
    /// Time between two looks at a Google Drive that still has to be turned on.
    pace: Duration,
}

impl Service {
    pub(super) fn official() -> Result<Self, String> {
        Ok(Self {
            token: "https://oauth2.googleapis.com/token".into(),
            api: API.into(),
            client: super::https_client()?,
            pace: Duration::from_secs(5),
        })
    }

    async fn token(&self, key: &Key, fields: &[(&str, &str)]) -> Result<Tokens, Failure> {
        let body = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs([("client_id", &key.id), ("client_secret", &*key.secret)])
            .extend_pairs(fields)
            .finish();
        let answer = self
            .client
            .post(&self.token)
            .header(
                header::CONTENT_TYPE.as_str(),
                "application/x-www-form-urlencoded",
            )
            .body(body)
            .timeout(ANSWER)
            .send()
            .await
            .map_err(|_| Failure::Unreachable)?;
        let accepted = answer.status().is_success();
        // Google answers 400 to a permission that was withdrawn or a code already used.
        if !accepted && !answer.status().is_client_error() {
            return Err(Failure::Unreachable);
        }
        let bytes = bounded(answer).await?;
        if !accepted {
            return Err(if says(&bytes, "invalid_client") {
                Failure::Key
            } else {
                Failure::Refused
            });
        }
        serde_json::from_slice(&bytes).map_err(|_| Failure::Unreachable)
    }

    /// The account that authorized, to show which Drive receives the copies.
    async fn account(&self, access: &str) -> Result<String, Failure> {
        #[derive(serde::Deserialize)]
        struct About {
            user: User,
        }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct User {
            email_address: String,
        }
        let answer = self
            .client
            .get(format!(
                "{}/drive/v3/about?fields=user(emailAddress)",
                self.api
            ))
            .bearer_auth(access)
            .timeout(ANSWER)
            .send()
            .await
            .map_err(|_| Failure::Unreachable)?;
        match answer.status().as_u16() {
            200 => {}
            403 if disabled(&bounded(answer).await?) => return Err(Failure::Disabled),
            401 | 403 => return Err(Failure::Refused),
            _ => return Err(Failure::Unreachable),
        }
        serde_json::from_slice::<About>(&bounded(answer).await?)
            .map(|about| about.user.email_address)
            .map_err(|_| Failure::Unreachable)
    }

    /// Reads and writes in the folder with the permission the person gave.
    pub(super) fn operator(&self, permission: &Permission) -> Result<Operator, String> {
        // The transport signs each request, because a large copy outlives one access token.
        let service = Gdrive::default().root(FOLDER).access_token("managed");
        let op = Operator::new(service).map_err(|_| "Check the Google Drive settings.")?;
        let transport = HttpTransporter::new(Signed {
            inner: super::Paced::new(opendal_http_transport_reqwest::ReqwestTransport::new(
                self.client.clone(),
            )),
            access: Arc::new(Mutex::new(None)),
            permission: Arc::new(permission.clone()),
            service: self.clone(),
        });
        let ctx = op.context().with_http_transport(transport);
        Ok(op.with_context(ctx))
    }
}

fn says(body: &[u8], reason: &str) -> bool {
    body.windows(reason.len())
        .any(|part| part == reason.as_bytes())
}

/// Whether Google refuses because its Drive was never turned on for this code.
fn disabled(body: &[u8]) -> bool {
    says(body, "accessNotConfigured") || says(body, "SERVICE_DISABLED")
}

async fn bounded(mut answer: reqwest::Response) -> Result<Zeroizing<Vec<u8>>, Failure> {
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = answer.chunk().await.map_err(|_| Failure::Unreachable)? {
        if bytes.len() + chunk.len() > 16_384 {
            return Err(Failure::Unreachable);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

#[derive(serde::Deserialize)]
struct Tokens {
    access_token: Zeroizing<String>,
    #[serde(default)]
    refresh_token: Option<Zeroizing<String>>,
    expires_in: u64,
    #[serde(default)]
    scope: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    Refused,
    Key,
    Disabled,
    Unreachable,
}

impl From<Failure> for String {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Refused | Failure::Disabled => DENIED,
            Failure::Key => WRONG_KEY,
            Failure::Unreachable => INTERRUPTED,
        }
        .into()
    }
}

struct Access {
    token: Zeroizing<String>,
    until: Instant,
}

/// Puts the current access token in each request to Drive.
struct Signed {
    inner: super::Paced,
    access: Arc<Mutex<Option<Access>>>,
    permission: Arc<Permission>,
    service: Service,
}

impl std::fmt::Debug for Signed {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Signed { .. }")
    }
}

impl Signed {
    async fn bearer(&self) -> opendal::Result<header::HeaderValue> {
        let mut access = self.access.lock().await;
        if access
            .as_ref()
            .is_none_or(|a| a.until <= Instant::now() + Duration::from_mins(2))
        {
            let new = self
                .service
                .token(
                    &self.permission.key,
                    &[
                        ("grant_type", "refresh_token"),
                        ("refresh_token", &self.permission.refresh),
                    ],
                )
                .await
                .map_err(|failure| match failure {
                    Failure::Unreachable => opendal::Error::new(ErrorKind::Unexpected, INTERRUPTED),
                    // Also a code that its owner erased at Google.
                    Failure::Refused | Failure::Key | Failure::Disabled => {
                        opendal::Error::new(ErrorKind::PermissionDenied, DENIED)
                    }
                })?;
            *access = Some(Access {
                until: Instant::now() + Duration::from_secs(new.expires_in.min(86_400)),
                token: new.access_token,
            });
        }
        let token = access.as_ref().map_or("", |access| access.token.as_str());
        let mut value = header::HeaderValue::from_str(&format!("Bearer {token}"))
            .map_err(|_| opendal::Error::new(ErrorKind::PermissionDenied, DENIED))?;
        value.set_sensitive(true);
        Ok(value)
    }
}

impl HttpTransport for Signed {
    async fn fetch(&self, mut request: Request<Buffer>) -> opendal::Result<Response<HttpBody>> {
        if self.service.api != API {
            let address = request
                .uri()
                .to_string()
                .replacen(API, &self.service.api, 1);
            *request.uri_mut() = address
                .parse()
                .map_err(|_| opendal::Error::new(ErrorKind::ConfigInvalid, INTERRUPTED))?;
        }
        let bearer = self.bearer().await?;
        request.headers_mut().insert(header::AUTHORIZATION, bearer);
        let response = self.inner.fetch(request).await?;
        match response.status() {
            StatusCode::UNAUTHORIZED => {
                Err(opendal::Error::new(ErrorKind::PermissionDenied, DENIED))
            }
            // Drive uses the same status for a full account, a busy service and a refusal.
            StatusCode::FORBIDDEN => {
                let body = response.into_body().to_buffer().await?.to_vec();
                Err(if says(&body, "storageQuotaExceeded") {
                    opendal::Error::new(ErrorKind::RateLimited, FULL)
                } else if says(&body, "ateLimitExceeded") {
                    opendal::Error::new(ErrorKind::RateLimited, INTERRUPTED)
                } else {
                    opendal::Error::new(ErrorKind::PermissionDenied, DENIED)
                })
            }
            _ => Ok(response),
        }
    }
}

/// What Google sends back through the browser.
enum Answer {
    Code(Zeroizing<String>),
    Refused,
}

/// An authorization that waits for the person.
pub(super) struct Authorization {
    listener: tokio::net::TcpListener,
    asked: Asked,
}

/// What the link asks for, and what proves that an answer belongs to it.
struct Asked {
    key: Key,
    redirect: String,
    state: String,
    verifier: Zeroizing<String>,
}

fn secret() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| "Cannot prepare the authorization.")?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

impl Authorization {
    /// Opens the address, on this computer only, that receives the answer.
    pub(super) async fn open(key: Key) -> Result<Self, String> {
        let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|_| "Cannot prepare the authorization.")?;
        let port = listener
            .local_addr()
            .map_err(|_| "Cannot prepare the authorization.")?
            .port();
        Ok(Self {
            listener,
            asked: Asked {
                key,
                redirect: format!("http://127.0.0.1:{port}"),
                state: secret()?,
                verifier: Zeroizing::new(secret()?),
            },
        })
    }

    /// The link that the person opens in the browser, on this computer or on another one.
    pub(super) fn link(&self) -> String {
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(self.asked.verifier.as_bytes()));
        let query = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs([
                ("client_id", self.asked.key.id()),
                ("redirect_uri", &self.asked.redirect),
                ("response_type", "code"),
                ("scope", SCOPE),
                ("state", &self.asked.state),
                ("code_challenge", &challenge),
                ("code_challenge_method", "S256"),
                // Google only returns a lasting permission when it asks for consent.
                ("prompt", "consent"),
            ])
            .finish();
        format!("{AUTHORIZE}?{query}")
    }

    /// Waits for the browser, then keeps the permission. Answers with the account and it.
    /// `show` receives one more link when Google Drive still has to be turned on.
    pub(super) async fn finish(
        self,
        service: &Service,
        show: impl Fn(&str) -> Result<(), String>,
    ) -> Result<(String, Permission), String> {
        let limit = tokio::time::Instant::now() + PATIENCE;
        let (sender, mut answers) = mpsc::channel(1);
        let router = axum::Router::new()
            .fallback(received)
            .with_state(Arc::new(Waiting {
                state: self.asked.state.clone(),
                sender,
            }));
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let mut server = tokio::spawn(
            axum::serve(self.listener, router)
                .with_graceful_shutdown(async move { drop(stopped.await) })
                .into_future(),
        );
        // The server ends with this call, whatever its result is.
        let _server = Ending(server.abort_handle());
        let answer = tokio::time::timeout_at(limit, answers.recv())
            .await
            .map_err(|_| EXPIRED)?
            .ok_or(REFUSED)?;
        let result = self
            .asked
            .accept(service, answer, &mut answers, limit, show)
            .await;
        // Lets the browser receive its page before the address closes.
        // A server that already ended needs no notice.
        stop.send(()).ok();
        drop(tokio::time::timeout(Duration::from_secs(1), &mut server).await);
        result
    }
}

impl Asked {
    /// Exchanges the answer for a lasting permission.
    async fn accept(
        &self,
        service: &Service,
        answer: Answer,
        answers: &mut mpsc::Receiver<Answer>,
        limit: tokio::time::Instant,
        show: impl Fn(&str) -> Result<(), String>,
    ) -> Result<(String, Permission), String> {
        let Answer::Code(code) = answer else {
            return Err(REFUSED.into());
        };
        let tokens = service
            .token(
                &self.key,
                &[
                    ("grant_type", "authorization_code"),
                    ("code", &code),
                    ("code_verifier", &self.verifier),
                    ("redirect_uri", &self.redirect),
                ],
            )
            .await?;
        // The person can leave the permission unmarked on Google's page.
        if tokens
            .scope
            .is_some_and(|scope| !scope.split(' ').any(|one| one == SCOPE))
        {
            return Err(REFUSED.into());
        }
        let refresh = tokens.refresh_token.ok_or(DENIED)?;
        let mut shown = false;
        let account = loop {
            match service.account(&tokens.access_token).await {
                Err(Failure::Disabled) => {}
                known => break known?,
            }
            if !shown {
                show(&self.key.activation())?;
                shown = true;
            }
            tokio::select! {
                answer = answers.recv() => {
                    // Only a person who gives up answers a second time.
                    if matches!(answer, None | Some(Answer::Refused)) {
                        return Err(REFUSED.into());
                    }
                }
                () = tokio::time::sleep(service.pace) => {}
                () = tokio::time::sleep_until(limit) => return Err(EXPIRED.into()),
            }
        };
        let permission = Permission {
            key: self.key.clone(),
            refresh,
        };
        Ok((account, permission))
    }
}

struct Ending(tokio::task::AbortHandle);
impl Drop for Ending {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct Waiting {
    state: String,
    sender: mpsc::Sender<Answer>,
}

async fn received(
    State(waiting): State<Arc<Waiting>>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> axum::response::Response {
    let language = headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|value| value.to_str().ok())
        .filter(|value| value.to_ascii_lowercase().starts_with("pt"))
        .map_or("en", |_| "pt-BR");
    let mut state = None;
    let mut answer = None;
    for (name, value) in url::form_urlencoded::parse(query.unwrap_or_default().as_bytes()) {
        match &*name {
            "state" => state = Some(value.into_owned()),
            "code" if value.len() <= 2048 => {
                answer = Some(Answer::Code(Zeroizing::new(value.into_owned())));
            }
            "error" => answer = Some(Answer::Refused),
            _ => {}
        }
    }
    let known = state.is_some_and(|state| state == waiting.state);
    let (status, key) = match answer.filter(|_| known) {
        Some(answer) => {
            let key = match answer {
                Answer::Code(_) => "google-page-received",
                Answer::Refused => "google-page-refused",
            };
            // A second visit to the same address changes nothing.
            drop(waiting.sender.try_send(answer));
            (StatusCode::OK, key)
        }
        None => (StatusCode::NOT_FOUND, "google-page-unknown"),
    };
    page(status, language, key)
}

fn page(status: StatusCode, language: &str, key: &str) -> axum::response::Response {
    let text = elzevir_panel::Messages::new(language)
        .map_or_else(|_| "Elzevir".to_owned(), |messages| messages.get(key));
    let headers = [
        (header::CONTENT_TYPE, "text/html; charset=utf-8"),
        (header::CACHE_CONTROL, "no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::CONTENT_SECURITY_POLICY, "default-src 'none'"),
    ];
    let body = format!(
        "<!doctype html><html lang=\"{language}\"><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width\">\
         <title>Elzevir</title><h1>Elzevir</h1><p>{text}</p></html>"
    );
    (status, headers, body).into_response()
}

/// Whether this is a link that [`Authorization::link`] made: the only address, besides the
/// one of `rclone`, that the server gives to the panel for the person to open.
pub(crate) fn is_link(text: &str) -> bool {
    text.len() <= 1024 && (redirect(text).is_some() || is_activation(text))
}

/// Whether this is the link that turns Google Drive on, after the authorization.
pub(crate) fn is_activation(text: &str) -> bool {
    text.strip_prefix(ACTIVATE).is_some_and(|rest| {
        rest.strip_prefix("?project=")
            .map_or(rest.is_empty(), |project| {
                project.bytes().all(|byte| byte.is_ascii_digit())
            })
    })
}

/// The address of this computer that waits for the answer to a link.
fn redirect(link: &str) -> Option<(url::Url, String)> {
    let link = url::Url::parse(link).ok()?;
    if !link.as_str().starts_with(&format!("{AUTHORIZE}?")) {
        return None;
    }
    let value = |wanted: &str| {
        link.query_pairs()
            .find_map(|(name, value)| (name == wanted).then(|| value.into_owned()))
    };
    let address = url::Url::parse(&value("redirect_uri")?).ok()?;
    (address.scheme() == "http" && address.host_str() == Some("127.0.0.1") && address.port()? > 0)
        .then_some((address, value("state")?))
}

/// Gives the server the answer that a browser on another computer could not deliver. The
/// person copies it from the address bar of the page that did not open.
pub(crate) fn deliver(link: &str, pasted: &str) -> Result<(), String> {
    const OTHER: &str = "This is not the address of the page that did not open.";
    let (waiting, state) = redirect(link).ok_or(OTHER)?;
    // A terminal can break a long address in lines.
    let pasted = pasted.split_whitespace().collect::<String>();
    let pasted = url::Url::parse(&pasted).map_err(|_| OTHER)?;
    let same = pasted
        .query_pairs()
        .any(|(name, value)| name == "state" && value == state);
    if !same || pasted.origin() != waiting.origin() {
        return Err(OTHER.into());
    }
    visit(&waiting, pasted.query().unwrap_or_default())
}

/// Ends the wait without an authorization.
pub(crate) fn give_up(link: &str) -> Result<(), String> {
    let (waiting, state) = redirect(link).ok_or(REFUSED)?;
    let query = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs([("error", "access_denied"), ("state", &state)])
        .finish();
    visit(&waiting, &query)
}

fn visit(address: &url::Url, query: &str) -> Result<(), String> {
    use std::io::{Read as _, Write as _};
    let port = address.port().ok_or(EXPIRED)?;
    let run = || {
        let mut stream = std::net::TcpStream::connect_timeout(
            &(std::net::Ipv4Addr::LOCALHOST, port).into(),
            Duration::from_secs(2),
        )?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        write!(
            stream,
            "GET /?{query} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
        )?;
        let mut start = [0u8; 12];
        stream.read_exact(&mut start)?;
        std::io::Result::Ok(start == *b"HTTP/1.1 200")
    };
    match run() {
        Ok(true) => Ok(()),
        Ok(false) | Err(_) => Err(EXPIRED.into()),
    }
}

#[cfg(test)]
#[path = "google_tests.rs"]
mod tests;
