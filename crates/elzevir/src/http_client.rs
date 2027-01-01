// SPDX-License-Identifier: GPL-3.0-or-later
//! Operational HTTPS trusts the host certificate store and never disables validation.
use std::{sync::Arc, time::Duration};

/// Why no secure address is reached, and what to do about it.
pub(crate) const NO_CERTIFICATES: &str = "This computer has no certificates to check secure sites. Install the package ca-certificates and start Elzevir again.";

/// The certificates of this computer, read once.
fn certificates() -> &'static [rustls::pki_types::CertificateDer<'static>] {
    static FOUND: std::sync::OnceLock<Vec<rustls::pki_types::CertificateDer<'static>>> =
        std::sync::OnceLock::new();
    FOUND.get_or_init(|| rustls_native_certs::load_native_certs().certs)
}

/// Whether this computer can check the certificate of a site.
pub(crate) fn has_certificates() -> bool {
    !certificates().is_empty()
}

/// Says so at the start of the server, when it cannot.
pub(crate) fn warn_without_certificates() {
    if !has_certificates() {
        eprintln!("elzevir: {NO_CERTIFICATES}");
        crate::logging::no_certificates();
    }
}

pub(crate) fn secure_agent(redirects: u32, timeout: Duration) -> Result<ureq::Agent, String> {
    agent(redirects, timeout, true)
}

/// An agent that validates certificates; `https_only` false also allows plain `http`, for
/// servers the library configured that way (draft sources).
pub(crate) fn agent(
    redirects: u32,
    timeout: Duration,
    https_only: bool,
) -> Result<ureq::Agent, String> {
    if !has_certificates() {
        return Err(NO_CERTIFICATES.to_owned());
    }
    Ok(any_agent(redirects, timeout, https_only))
}

/// One like it that is there also without certificates: it then refuses every secure
/// address and still reaches a server of the library by `http`. The screens have it, so that
/// what is missing does not stop the rest of the system.
pub(crate) fn any_agent(redirects: u32, timeout: Duration, https_only: bool) -> ureq::Agent {
    use ureq::tls::{Certificate, RootCerts, TlsConfig};
    let roots: Vec<Certificate<'static>> = certificates()
        .iter()
        .map(|der| Certificate::from_der(der.as_ref()).to_owned())
        .collect();
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::new_with_certs(&roots))
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(https_only)
        .http_status_as_error(false)
        // A login never follows a redirect to another host, or out of `https`.
        .redirect_auth_headers(ureq::config::RedirectAuthHeaders::SameHost)
        .max_redirects(redirects)
        .timeout_global(Some(timeout))
        .build()
        .into()
}
