// SPDX-License-Identifier: GPL-3.0-or-later
//! Authenticated, bounded HTTPS transport for an institution's configured provider.

use std::{sync::Arc, time::Duration};

use reqwest::{
    Client, ClientBuilder, RequestBuilder, Response, Url,
    header::{AUTHORIZATION, CONTENT_ENCODING, CONTENT_TYPE, HeaderName, HeaderValue},
};
use rustls::{ClientConfig, RootCertStore};
use thiserror::Error;
use tokio::sync::Semaphore;

use super::{ChatDialect, MAX_ENVELOPE_BYTES, Protocol, ProviderError, TextReply, check_status};

mod dialogue;
mod dns;
mod models;
mod photos;
mod probe;
pub use dialogue::Progress;
pub use models::ModelList;
pub use photos::PhotoError;
pub use probe::{Check, Probe};
#[cfg(test)]
mod tests;

/// An exchange failed. Diagnostics retain no credential, URL, headers or body.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Error)]
pub enum TransportError {
    /// Endpoint, deadline or API credential was invalid.
    #[error("invalid provider configuration")]
    Configuration,
    /// The TLS client could not be initialized with trusted system roots.
    #[error("provider TLS initialization failed")]
    Trust,
    /// The institution's other exchange is still running.
    #[error("provider already in use")]
    Busy,
    /// The total deadline elapsed.
    #[error("provider deadline exceeded")]
    Timeout,
    /// No secure connection was made: DNS, address policy, TCP or TLS failed.
    /// Nothing was sent.
    #[error("provider not reached")]
    Unreachable,
    /// The connection failed after the request may have left.
    #[error("secure provider connection failed")]
    Connection,
    /// The approved endpoint has no known place for a list of models.
    #[error("provider has no known model list")]
    NoModelList,
    /// The request or response failed protocol validation.
    #[error(transparent)]
    Protocol(#[from] ProviderError),
}

impl TransportError {
    /// Whether it is certain that no request left this server. A deadline or a
    /// broken connection proves nothing, so either counts as sent.
    #[must_use]
    pub const fn nothing_sent(self) -> bool {
        matches!(
            self,
            Self::Configuration | Self::Trust | Self::Busy | Self::Unreachable | Self::NoModelList
        )
    }
}

/// Share one instance across requests for the same institution. It owns the
/// approved destination and its secret and deliberately has no Debug implementation.
/// A clone shares the destination and every limit on simultaneous exchanges.
#[derive(Clone)]
pub struct HttpsProvider {
    protocol: Protocol,
    endpoint: Url,
    credential: HeaderValue,
    client: Client,
    slot: Arc<Semaphore>,
    lanes: dialogue::Lanes,
    dialect: ChatDialect,
    vision_model: Option<String>,
    timeout: Duration,
}

/// Check the static HTTPS destination policy without credentials or DNS.
/// Address checks still run at connection time.
#[must_use]
pub fn valid_endpoint(endpoint: &str) -> bool {
    parse_endpoint(endpoint).is_ok()
}

fn parse_endpoint(endpoint: &str) -> Result<Url, TransportError> {
    let endpoint = Url::parse(endpoint).map_err(|_| TransportError::Configuration)?;
    let domain = endpoint.domain().ok_or(TransportError::Configuration)?;
    if endpoint.scheme() != "https"
        || endpoint.port() == Some(0)
        || endpoint.query().is_some()
        || endpoint.fragment().is_some()
        || !endpoint.username().is_empty()
        || endpoint.password().is_some()
        || !domain.contains('.')
        || domain.split('.').any(str::is_empty)
        || matches!(
            domain.rsplit('.').next(),
            Some("local" | "localhost" | "internal" | "onion")
        )
    {
        return Err(TransportError::Configuration);
    }
    Ok(endpoint)
}

impl HttpsProvider {
    /// Creates a client for the exact API endpoint with system trust. No network I/O.
    ///
    /// # Errors
    ///
    /// Refuses invalid configuration and reports unavailable trust roots.
    pub fn new(
        protocol: Protocol,
        endpoint: &str,
        key: &str,
        timeout: Duration,
    ) -> Result<Self, TransportError> {
        Self::build(protocol, endpoint, key, timeout, |timeout| {
            let mut roots = RootCertStore::empty();
            roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
            builder(roots, timeout)
        })
    }

    fn build(
        protocol: Protocol,
        endpoint: &str,
        key: &str,
        timeout: Duration,
        make_client: impl FnOnce(Duration) -> Result<ClientBuilder, TransportError>,
    ) -> Result<Self, TransportError> {
        let endpoint = parse_endpoint(endpoint)?;
        if key.is_empty()
            || key.len() > 4096
            || !key.bytes().all(|b| b.is_ascii_graphic())
            || timeout.is_zero()
            || timeout > Duration::from_mins(2)
        {
            return Err(TransportError::Configuration);
        }
        let mut credential = match protocol {
            Protocol::ChatCompletions => HeaderValue::from_str(&format!("Bearer {key}")),
            Protocol::AnthropicMessages => HeaderValue::from_str(key),
        }
        .map_err(|_| TransportError::Configuration)?;
        credential.set_sensitive(true);
        let client = make_client(timeout)?
            .build()
            .map_err(|_| TransportError::Trust)?;
        Ok(Self {
            protocol,
            endpoint,
            credential,
            client,
            slot: Arc::new(Semaphore::new(1)),
            lanes: dialogue::Lanes::new(),
            dialect: ChatDialect::default(),
            vision_model: None,
            timeout,
        })
    }

    /// The protocol a dialogue for this provider needs.
    #[must_use]
    pub const fn protocol(&self) -> Protocol {
        self.protocol
    }

    /// Speaks to a Chat Completions server in the given dialect.
    #[must_use]
    pub fn with_chat_dialect(mut self, dialect: ChatDialect) -> Self {
        self.dialect = dialect;
        self
    }

    /// Sends one text request. Dropping the future cancels the local exchange
    /// and releases its slot. It cannot revoke work already received upstream.
    ///
    /// # Errors
    ///
    /// Reports contention, deadline, secure transport or protocol failure.
    pub async fn text(
        &self,
        model: &str,
        instructions: &str,
        evidence: &str,
        output_tokens: u32,
    ) -> Result<TextReply, TransportError> {
        let _permit = self.slot.try_acquire().map_err(|_| TransportError::Busy)?;
        let bytes = self.protocol.encode_text(
            self.dialect,
            model,
            instructions,
            evidence,
            output_tokens,
        )?;
        self.send(bytes).await
    }

    async fn send(&self, bytes: Vec<u8>) -> Result<TextReply, TransportError> {
        let response = self.exchange(self.post(bytes)).await?;
        let body = read_whole(response, MAX_ENVELOPE_BYTES).await?;
        Ok(self.protocol.text_reply(200, &body)?)
    }

    fn post(&self, body: Vec<u8>) -> RequestBuilder {
        self.client
            .post(self.endpoint.clone())
            .header(CONTENT_TYPE, "application/json")
            .body(body)
    }

    // A successful response with its body unread. Any other status is an error,
    // whose body is never read.
    async fn exchange(&self, mut request: RequestBuilder) -> Result<Response, TransportError> {
        let header = match self.protocol {
            Protocol::ChatCompletions => AUTHORIZATION,
            Protocol::AnthropicMessages => {
                request = request.header("anthropic-version", "2023-06-01");
                HeaderName::from_static("x-api-key")
            }
        };
        let response = request
            .header(header, self.credential.clone())
            .send()
            .await
            .map_err(|error| io_error(&error))?;
        check_status(response.status().as_u16())?;
        if response
            .headers()
            .get_all(CONTENT_ENCODING)
            .iter()
            .any(|v| !v.as_bytes().eq_ignore_ascii_case(b"identity"))
        {
            return Err(ProviderError::UnsupportedContent.into());
        }
        Ok(response)
    }
}

async fn read_whole(mut response: Response, limit: usize) -> Result<Vec<u8>, TransportError> {
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err(ProviderError::TooLarge.into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| io_error(&error))? {
        if chunk.len() > limit - body.len() {
            return Err(ProviderError::TooLarge.into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn builder(roots: RootCertStore, timeout: Duration) -> Result<ClientBuilder, TransportError> {
    if roots.is_empty() {
        return Err(TransportError::Trust);
    }
    let tls =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|_| TransportError::Trust)?
            .with_root_certificates(roots)
            .with_no_client_auth();
    Ok(Client::builder()
        .tls_backend_preconfigured(tls)
        .https_only(true)
        .dns_resolver(Arc::new(dns::PublicDns))
        .no_proxy()
        .http1_only()
        .pool_max_idle_per_host(0)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .no_gzip()
        .no_deflate()
        .no_brotli()
        .no_zstd()
        .timeout(timeout))
}

fn io_error(error: &reqwest::Error) -> TransportError {
    if error.is_connect() && !error.is_timeout() {
        TransportError::Unreachable
    } else if error.is_timeout() {
        TransportError::Timeout
    } else {
        TransportError::Connection
    }
}
