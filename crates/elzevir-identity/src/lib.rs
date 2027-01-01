// SPDX-License-Identifier: GPL-3.0-or-later
//! The conversation with the institution's sign-in, by `OpenID` Connect
//! (docs/specs/operations/institutional-login.md, section 2; ADR 0049): the authorization
//! code flow with PKCE, and nothing else of the standard.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use elzevir_app::sign_in_providers::{
    ATTEMPT_LASTS, Answer, Attempt, Begun, ClientSecret, FlowFailure, ProviderFlow, Returned,
    SignInProvider,
};
use jiff::{SignedDuration, Timestamp};
use ring::rand::{SecureRandom as _, SystemRandom};
use serde_json::Value;
use url::form_urlencoded::Serializer;
use zeroize::Zeroizing;

mod end;
mod signed;
#[cfg(test)]
mod tests;

use signed::Key;

/// Where a provider says how to talk to it (`OpenID` Connect Discovery 1.0, section 4).
const DOCUMENT: &str = ".well-known/openid-configuration";
/// How long what a provider says about itself is used without asking again.
const KNOWN_FOR: SignedDuration = SignedDuration::from_mins(10);
/// The longest text that came from outside and is shown or kept.
const MAX_SAID: usize = 300;

/// Why a request got no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LineError {
    /// The address was not found, did not take the connection, or did not answer in time.
    #[error("no answer")]
    Unreachable,
    /// The certificate is not trusted.
    #[error("the certificate is not trusted")]
    Untrusted,
    /// The address is inside a private network, and may not be.
    #[error("the address is inside a private network")]
    NotPublic,
}

/// A request to a provider. It takes JSON as the answer.
pub struct Request {
    /// The `https` address.
    pub address: String,
    /// The value of `Authorization`, when the address asks for one.
    pub authorization: Option<Zeroizing<String>>,
    /// The fields of a form to send by `POST`, as `application/x-www-form-urlencoded`; a
    /// `GET` without them.
    pub form: Option<Zeroizing<String>>,
}

impl Request {
    fn get(address: String) -> Self {
        Self {
            address,
            authorization: None,
            form: None,
        }
    }
}

/// What a provider answered.
#[derive(Debug, Clone)]
pub struct Response {
    /// The status.
    pub status: u16,
    /// The body.
    pub body: Vec<u8>,
}

impl Response {
    /// The body of an answer that worked, as JSON.
    fn json(&self) -> Option<Value> {
        (self.status == 200)
            .then(|| serde_json::from_slice(&self.body).ok())
            .flatten()
    }
}

/// The network of the program: one request, to an `https` address, following no other.
pub trait Line: Send + Sync {
    /// Sends `request`. With `own_network`, it may go to an address of the library's own
    /// network.
    ///
    /// # Errors
    ///
    /// See [`LineError`].
    fn send(&self, request: &Request, own_network: bool) -> Result<Response, LineError>;
}

/// The text `name` of `object`, when it is one.
fn text<'a>(object: &'a Value, name: &str) -> Option<&'a str> {
    object.get(name)?.as_str()
}

/// How the secret goes to the provider (Core 1.0, section 9).
#[derive(Debug, Clone, Copy)]
enum SecretGoes {
    /// In the `Authorization` header.
    Header,
    /// Among the fields of the form.
    Form,
}

/// What a provider says about itself (Discovery 1.0, section 3), as far as it is used.
#[derive(Debug, Clone)]
struct Metadata {
    authorization: String,
    token: String,
    /// Tells about the person of an access.
    person: Option<String>,
    keys: Vec<Key>,
    secret_goes: SecretGoes,
    /// The return names its issuer (RFC 9207).
    names_itself: bool,
    /// It ends its own session when asked (RP-Initiated Logout 1.0).
    signs_out: bool,
}

/// What a provider said about itself, and when.
#[derive(Clone)]
struct Known {
    metadata: Arc<Metadata>,
    at: Timestamp,
}

/// `OpenID` Connect, over the network of the program.
pub struct OpenIdConnect {
    line: Arc<dyn Line>,
    /// By issuer, and by whether it may be on the library's own network.
    known: Mutex<HashMap<(String, bool), Known>>,
}

impl OpenIdConnect {
    /// Talks to the providers over `line`.
    #[must_use]
    pub fn new(line: Arc<dyn Line>) -> Self {
        Self {
            line,
            known: Mutex::default(),
        }
    }

    /// What `provider` says about itself, read again when it is older than `at_most`.
    fn known(
        &self,
        provider: &SignInProvider,
        at_most: SignedDuration,
        now: Timestamp,
    ) -> Result<Known, FlowFailure> {
        let own_network = provider.entry.own_network;
        let of = (provider.entry.issuer.clone(), own_network);
        let kept = self
            .known
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&of)
            .cloned();
        if let Some(kept) = kept
            // A clock that went back makes what is kept old, and not new for ever.
            && (SignedDuration::ZERO..at_most).contains(&now.duration_since(kept.at))
        {
            return Ok(kept);
        }
        let read = Known {
            metadata: Arc::new(self.read(&of.0, own_network)?),
            at: now,
        };
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        // Addresses that were written and changed since do not stay for ever.
        known.retain(|_, one| now.duration_since(one.at).abs() < KNOWN_FOR);
        known.insert(of, read.clone());
        Ok(read)
    }

    fn read(&self, issuer: &str, own_network: bool) -> Result<Metadata, FlowFailure> {
        let ask = |address: String| {
            let answer = self.line.send(&Request::get(address), own_network);
            answer
                .map_err(no_answer)?
                .json()
                .ok_or(FlowFailure::Configuration)
        };
        let said = ask(format!("{}/{DOCUMENT}", issuer.trim_end_matches('/')))?;
        let named = text(&said, "issuer").ok_or(FlowFailure::Configuration)?;
        // Another issuer could answer for the people of this one (Discovery 1.0, section 4.3).
        if named != issuer {
            return Err(FlowFailure::OtherIssuer(short(named)));
        }
        let address = |name| {
            let address = text(&said, name)?;
            is_address(address).then(|| address.to_owned())
        };
        let needed = |name| address(name).ok_or(FlowFailure::Configuration);
        let keys = Key::of_set(&ask(needed("jwks_uri")?)?);
        if keys.is_empty() {
            return Err(FlowFailure::Configuration);
        }
        Ok(Metadata {
            authorization: needed("authorization_endpoint")?,
            token: needed("token_endpoint")?,
            person: address("userinfo_endpoint"),
            keys,
            secret_goes: secret_goes(&said)?,
            names_itself: said
                .get("authorization_response_iss_parameter_supported")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            signs_out: address("end_session_endpoint").is_some(),
        })
    }
}

/// Whether `text` is an `https` address that can be asked, and that a browser can be sent to.
fn is_address(text: &str) -> bool {
    let clean = text
        .bytes()
        .all(|byte| byte.is_ascii_graphic() && !b"#\\\"<>".contains(&byte));
    clean
        && text.starts_with("https://")
        && url::Url::parse(text).is_ok_and(|address| {
            address.host().is_some()
                && address.username().is_empty()
                && address.password().is_none()
        })
}

/// How `said` wants the secret: the standard's own way when it says nothing (Discovery 1.0,
/// section 3).
fn secret_goes(said: &Value) -> Result<SecretGoes, FlowFailure> {
    let Some(ways) = said.get("token_endpoint_auth_methods_supported") else {
        return Ok(SecretGoes::Header);
    };
    let takes = |way: &str| {
        ways.as_array()
            .is_some_and(|ways| ways.iter().any(|one| one.as_str() == Some(way)))
    };
    if takes("client_secret_basic") {
        Ok(SecretGoes::Header)
    } else if takes("client_secret_post") {
        Ok(SecretGoes::Form)
    } else {
        Err(FlowFailure::Configuration)
    }
}

fn no_answer(error: LineError) -> FlowFailure {
    match error {
        LineError::Unreachable => FlowFailure::Unreachable,
        LineError::Untrusted => FlowFailure::Untrusted,
        LineError::NotPublic => FlowFailure::NotPublic,
    }
}

/// `text`, cut to what a page can show.
fn short(text: &str) -> String {
    text.chars().take(MAX_SAID).collect()
}

/// A text nobody can guess, of 256 bits.
fn chance() -> Result<String, FlowFailure> {
    let mut bytes = Zeroizing::new([0; 32]);
    // A computer without chance does not even open the connection.
    SystemRandom::new()
        .fill(&mut *bytes)
        .map_err(|_| FlowFailure::Unreachable)?;
    Ok(URL_SAFE_NO_PAD.encode(*bytes))
}

impl ProviderFlow for OpenIdConnect {
    fn begin(
        &self,
        provider: &SignInProvider,
        return_address: &str,
        password_again: bool,
        now: Timestamp,
    ) -> Result<Begun, FlowFailure> {
        // Whoever asks for the password again is testing, or is about to do something that
        // matters: what the provider says is read anew.
        let at_most = if password_again {
            SignedDuration::ZERO
        } else {
            KNOWN_FOR
        };
        let known = self.known(provider, at_most, now)?;
        let (state, nonce, verifier) = (chance()?, chance()?, Zeroizing::new(chance()?));
        let challenge = ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes());
        let mut asked = Serializer::new(String::new());
        asked
            .append_pair("response_type", "code")
            .append_pair("client_id", &provider.entry.client_id)
            .append_pair("redirect_uri", return_address)
            .append_pair("scope", "openid email profile")
            .append_pair("state", &state)
            .append_pair("nonce", &nonce)
            .append_pair("code_challenge", &URL_SAFE_NO_PAD.encode(challenge))
            .append_pair("code_challenge_method", "S256");
        if password_again {
            // With `max_age`, the provider has to say when it happened (Core 1.0, 3.1.2.1).
            asked
                .append_pair("prompt", "login")
                .append_pair("max_age", "0");
        }
        // Google shows only the accounts of the institution. The answer is checked anyway.
        if let [domain] = provider.entry.domains.as_slice() {
            asked.append_pair("hd", domain);
        }
        let page = &known.metadata.authorization;
        let joined = if page.contains('?') { '&' } else { '?' };
        Ok(Begun {
            address: format!("{page}{joined}{}", asked.finish()),
            attempt: Attempt {
                provider: provider.clone(),
                return_address: return_address.to_owned(),
                state,
                nonce,
                verifier,
                until: now + ATTEMPT_LASTS,
            },
        })
    }

    fn finish(
        &self,
        attempt: &Attempt,
        secret: &ClientSecret,
        returned: &Returned,
        now: Timestamp,
    ) -> Result<Answer, FlowFailure> {
        self.end(attempt, secret, returned, now)
    }
}
