// SPDX-License-Identifier: GPL-3.0-or-later
//! Asks the authority for a certificate and says what the operator can do about a refusal.

use super::{
    Problem,
    keys::{Keys, Validity},
    settings::Settings,
    store::{Account, Certificate, Store},
};
use instant_acme as acme;
use std::{future::Future, path::Path, pin::Pin, time::Duration};

/// An authority's answers are small; a longer one is not an answer.
const ANSWER: usize = 256 * 1024;

/// The program's own HTTP client: certificates always checked, no redirect followed.
struct Http(reqwest::Client);

impl Http {
    fn new(root: Option<&Path>) -> Result<Self, String> {
        drop(rustls::crypto::ring::default_provider().install_default());
        let mut builder = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30));
        if let Some(root) = root {
            let pem = super::store::read(root, 64 * 1024)?;
            let root = reqwest::Certificate::from_pem(&pem)
                .map_err(|_| "invalid root certificate of the authority")?;
            builder = builder.add_root_certificate(root);
        }
        builder
            .build()
            .map(Self)
            .map_err(|_| "cannot prepare the request to the authority".to_owned())
    }
}

impl acme::HttpClient for Http {
    fn request(
        &self,
        request: axum::http::Request<acme::BodyWrapper<axum::body::Bytes>>,
    ) -> Pin<Box<dyn Future<Output = Result<acme::BytesResponse, acme::Error>> + Send>> {
        let client = self.0.clone();
        Box::pin(async move {
            let failed = |error: reqwest::Error| acme::Error::Other(Box::new(error));
            let (parts, body) = request.into_parts();
            let body = axum::body::to_bytes(axum::body::Body::new(body), ANSWER)
                .await
                .map_err(|_| acme::Error::Str("the request to the authority is too long"))?;
            let response = client
                .request(parts.method, parts.uri.to_string())
                .headers(parts.headers)
                .body(body)
                .send()
                .await
                .map_err(failed)?;
            let mut answer = axum::http::Response::new(());
            *answer.status_mut() = response.status();
            *answer.headers_mut() = response.headers().clone();
            let mut bytes = Vec::new();
            let mut response = response;
            while let Some(chunk) = response.chunk().await.map_err(failed)? {
                if bytes.len() + chunk.len() > ANSWER {
                    return Err(acme::Error::Str("the authority's answer is too long"));
                }
                bytes.extend_from_slice(&chunk);
            }
            Ok(acme::BytesResponse::from(
                answer.map(|()| axum::body::Body::from(bytes)),
            ))
        })
    }
}

/// The reason the authority gives, in the terms of what the operator can fix.
fn reason(kind: Option<&str>) -> Problem {
    match kind.and_then(|kind| kind.rsplit(':').next()) {
        Some("dns") => Problem::NameNotFound,
        Some("connection") => Problem::NotReached,
        Some("tls" | "unauthorized" | "incorrectResponse") => Problem::AnotherAnswer,
        Some("caa") => Problem::NameForbids,
        Some("rejectedIdentifier" | "unsupportedIdentifier") => Problem::NameRefused,
        Some("rateLimited") => Problem::TooMany,
        _ => Problem::Refused,
    }
}

fn problem(error: &acme::Error) -> Problem {
    match error {
        acme::Error::Api(answer) => match reason(answer.r#type.as_deref()) {
            Problem::Refused => answer
                .subproblems
                .first()
                .map_or(Problem::Refused, |first| reason(first.r#type.as_deref())),
            known => known,
        },
        acme::Error::Other(_) | acme::Error::Timeout(_) => Problem::NoAuthority,
        _ => Problem::Refused,
    }
}

/// Opens the library's account with the authority, creating it the first time.
async fn account(store: &Store, settings: &Settings) -> Result<acme::Account, Problem> {
    let builder = || {
        Http::new(settings.authority_root.as_deref())
            .map(|http| acme::Account::builder_with_http(Box::new(http)))
            .map_err(|_| Problem::NoAuthority)
    };
    if let Some(saved) = store.account()
        && saved.directory == settings.directory()
    {
        return builder()?
            .from_credentials(saved.credentials)
            .await
            .map_err(|error| problem(&error));
    }
    let request = acme::NewAccount {
        contact: &[],
        terms_of_service_agreed: true,
        only_return_existing: false,
    };
    let (account, credentials) = builder()?
        .create(&request, settings.directory().to_owned(), None)
        .await
        .map_err(|error| problem(&error))?;
    store
        .save_account(&Account {
            directory: settings.directory().to_owned(),
            credentials,
        })
        .map_err(|_| Problem::CannotSave)?;
    Ok(account)
}

/// When the authority suggests renewing, in seconds since the epoch.
pub(super) async fn suggested_renewal(
    store: &Store,
    settings: &Settings,
    validity: &Validity,
) -> Option<i64> {
    let identifier = validity.identifier.as_ref()?;
    let (info, _) = account(store, settings)
        .await
        .ok()?
        .renewal_info(identifier)
        .await
        .ok()?;
    let (start, end) = (
        info.suggested_window.start.unix_timestamp(),
        info.suggested_window.end.unix_timestamp(),
    );
    // Spread over the window, as the authority asks, and the same after a restart.
    let spread = u64::try_from(end.saturating_sub(start)).unwrap_or(0).max(1);
    let seed = identifier.serial.bytes().fold(0_u64, |sum, byte| {
        sum.wrapping_mul(31).wrapping_add(byte.into())
    });
    Some(start.saturating_add(i64::try_from(seed % spread).unwrap_or(0)))
}

/// A name that the authority cannot even read is refused as a malformed order.
fn order_problem(error: &acme::Error) -> Problem {
    match error {
        acme::Error::Api(answer)
            if answer
                .r#type
                .as_deref()
                .is_some_and(|kind| kind.ends_with(":malformed")) =>
        {
            Problem::NameRefused
        }
        error => problem(error),
    }
}

async fn order(
    account: &acme::Account,
    names: &[acme::Identifier],
    replaced: Option<&acme::CertificateIdentifier<'static>>,
) -> Result<acme::Order, acme::Error> {
    if let Some(replaced) = replaced {
        // An authority may not know the certificate, or may have seen it replaced already.
        let renewal = acme::NewOrder::new(names).replaces(replaced.clone());
        if let Ok(order) = account.new_order(&renewal).await {
            return Ok(order);
        }
    }
    account.new_order(&acme::NewOrder::new(names)).await
}

/// Obtains a certificate for `names`. The listener must already answer with `keys`.
pub(super) async fn obtain(
    store: &Store,
    settings: &Settings,
    names: &[String],
    keys: &Keys,
    replaced: Option<&acme::CertificateIdentifier<'static>>,
) -> Result<Certificate, Problem> {
    let account = account(store, settings).await?;
    let identifiers: Vec<_> = names.iter().cloned().map(acme::Identifier::Dns).collect();
    let mut order = order(&account, &identifiers, replaced)
        .await
        .map_err(|error| order_problem(&error))?;
    let answered = answer(&mut order, keys).await;
    keys.clear_challenges();
    answered?;
    let key = order.finalize().await.map_err(|error| problem(&error))?;
    let chain = order
        .poll_certificate(&patience())
        .await
        .map_err(|error| problem(&error))?;
    Ok(Certificate {
        directory: settings.directory().to_owned(),
        names: names.to_vec(),
        chain,
        key,
    })
}

fn patience() -> acme::RetryPolicy {
    acme::RetryPolicy::new()
        .initial_delay(Duration::from_secs(1))
        .backoff(1.5)
        .timeout(Duration::from_secs(90))
}

async fn answer(order: &mut acme::Order, keys: &Keys) -> Result<(), Problem> {
    let mut authorizations = order.authorizations();
    while let Some(authorization) = authorizations.next().await {
        let mut authorization = authorization.map_err(|error| problem(&error))?;
        match authorization.status {
            acme::AuthorizationStatus::Valid => continue,
            acme::AuthorizationStatus::Pending => {}
            _ => return Err(Problem::Refused),
        }
        let mut challenge = authorization
            .challenge(acme::ChallengeType::TlsAlpn01)
            .ok_or(Problem::Refused)?;
        let acme::Identifier::Dns(name) = challenge.identifier().identifier else {
            return Err(Problem::Refused);
        };
        let name = name.clone();
        keys.challenge(&name, challenge.key_authorization().digest().as_ref())
            .map_err(|_| Problem::Refused)?;
        challenge
            .set_ready()
            .await
            .map_err(|error| problem(&error))?;
    }
    let status = order
        .poll_ready(&patience())
        .await
        .map_err(|error| problem(&error))?;
    if status == acme::OrderStatus::Ready {
        return Ok(());
    }
    // The order only says that it failed; each name says why.
    let mut authorizations = order.authorizations();
    while let Some(Ok(mut authorization)) = authorizations.next().await {
        let Ok(state) = authorization.refresh().await else {
            break;
        };
        let refused = state
            .challenges
            .iter()
            .find_map(|challenge| challenge.error.as_ref());
        if let Some(refused) = refused {
            return Err(reason(refused.r#type.as_deref()));
        }
    }
    Err(Problem::Refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_refusal_becomes_something_the_operator_can_fix() {
        for (kind, expected) in [
            ("dns", Problem::NameNotFound),
            ("connection", Problem::NotReached),
            ("unauthorized", Problem::AnotherAnswer),
            ("tls", Problem::AnotherAnswer),
            ("caa", Problem::NameForbids),
            ("rejectedIdentifier", Problem::NameRefused),
            ("rateLimited", Problem::TooMany),
            ("serverInternal", Problem::Refused),
        ] {
            let kind = format!("urn:ietf:params:acme:error:{kind}");
            assert_eq!(reason(Some(&kind)), expected);
        }
        assert_eq!(reason(None), Problem::Refused);
        let lost = acme::Error::Other("connection refused".into());
        assert_eq!(problem(&lost), Problem::NoAuthority);
    }
}
