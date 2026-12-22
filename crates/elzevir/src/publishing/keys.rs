// SPDX-License-Identifier: GPL-3.0-or-later
//! Chooses the certificate of each visit, and answers the authority's own visit.

use super::store::Certificate;
use rustls::{
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, pem::PemObject as _},
    server::{ClientHello, ResolvesServerCert},
    sign::CertifiedKey,
};
use std::{
    collections::BTreeMap,
    sync::{Arc, PoisonError, RwLock},
};

/// The protocol name of the authority's visit (RFC 8737).
const CHALLENGE: &[u8] = b"acme-tls/1";

#[derive(Default, Debug)]
pub(super) struct Keys {
    current: RwLock<Option<(Vec<String>, Arc<CertifiedKey>)>>,
    challenges: RwLock<BTreeMap<String, Arc<CertifiedKey>>>,
}

/// The validity of the certificate in use, and how the authority identifies it.
#[derive(Clone)]
pub(super) struct Validity {
    pub(super) from: i64,
    pub(super) until: i64,
    pub(super) identifier: Option<instant_acme::CertificateIdentifier<'static>>,
}

impl Validity {
    /// Two thirds of the validity, for an authority that suggests no moment.
    pub(super) fn default_renewal(&self) -> i64 {
        let length = self.until.saturating_sub(self.from);
        self.from.saturating_add(length / 3 * 2)
    }

    /// Five sixths of the validity: whatever the authority suggests, there is time left to
    /// try again after a failure.
    pub(super) fn latest_renewal(&self) -> i64 {
        let length = self.until.saturating_sub(self.from);
        self.from.saturating_add(length / 6 * 5)
    }
}

impl Keys {
    /// Puts a certificate in use, or takes the current one out of use.
    pub(super) fn install(
        &self,
        certificate: Option<&Certificate>,
    ) -> Result<Option<Validity>, String> {
        let ready = certificate.map(prepare).transpose()?;
        let (current, validity) = ready.map_or((None, None), |(names, key, validity)| {
            (Some((names, key)), Some(validity))
        });
        *self.current.write().unwrap_or_else(PoisonError::into_inner) = current;
        Ok(validity)
    }

    /// Answers the authority's visit to `name` with the digest it expects.
    pub(super) fn challenge(&self, name: &str, digest: &[u8]) -> Result<(), String> {
        let failed = |_| "cannot prepare the certificate request";
        let mut params = rcgen::CertificateParams::new(vec![name.to_owned()]).map_err(failed)?;
        params.custom_extensions = vec![rcgen::CustomExtension::new_acme_identifier(digest)];
        let pair = rcgen::KeyPair::generate().map_err(failed)?;
        let certificate = params.self_signed(&pair).map_err(failed)?;
        // The answer carries an extension that only the authority understands, so it cannot
        // pass the checks an ordinary certificate passes in `certified`.
        let private = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(pair.serialize_der()));
        let signer = rustls::crypto::ring::sign::any_supported_type(&private)
            .map_err(|_| "cannot prepare the certificate request")?;
        let key = Arc::new(CertifiedKey::new(vec![certificate.der().clone()], signer));
        self.challenges
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name.to_owned(), key);
        Ok(())
    }

    pub(super) fn clear_challenges(&self) {
        self.challenges
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}

fn certified(
    chain: Vec<CertificateDer<'static>>,
    key: PrivateKeyDer<'static>,
) -> Result<Arc<CertifiedKey>, String> {
    CertifiedKey::from_der(chain, key, &rustls::crypto::ring::default_provider())
        .map(Arc::new)
        .map_err(|_| "the certificate and its key do not match".to_owned())
}

type Ready = (Vec<String>, Arc<CertifiedKey>, Validity);

fn prepare(certificate: &Certificate) -> Result<Ready, String> {
    let chain = CertificateDer::pem_slice_iter(certificate.chain.as_bytes())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "invalid certificate")?;
    let key = PrivateKeyDer::from_pem_slice(certificate.key.as_bytes())
        .map_err(|_| "invalid certificate key")?;
    let first = chain.first().ok_or("empty certificate")?;
    let (_, parsed) =
        x509_parser::parse_x509_certificate(first).map_err(|_| "invalid certificate")?;
    let validity = Validity {
        from: parsed.validity().not_before.timestamp(),
        until: parsed.validity().not_after.timestamp(),
        // Without the identifier the renewal follows the validity alone.
        identifier: instant_acme::CertificateIdentifier::try_from(first)
            .ok()
            .map(instant_acme::CertificateIdentifier::into_owned),
    };
    Ok((certificate.names.clone(), certified(chain, key)?, validity))
}

impl ResolvesServerCert for Keys {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let name = hello.server_name()?.to_ascii_lowercase();
        if hello
            .alpn()
            .is_some_and(|mut protocols| protocols.any(|protocol| protocol == CHALLENGE))
        {
            return self
                .challenges
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&name)
                .cloned();
        }
        self.current
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .filter(|(names, _)| names.contains(&name))
            .map(|(_, key)| Arc::clone(key))
    }
}

/// The TLS side of the listener: modern versions, one HTTP version and the challenge.
pub(super) fn server_config(keys: Arc<Keys>) -> Result<Arc<rustls::ServerConfig>, String> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| "cannot prepare HTTPS")?
        .with_no_client_auth()
        .with_cert_resolver(keys);
    config.alpn_protocols = vec![b"http/1.1".to_vec(), CHALLENGE.to_vec()];
    Ok(Arc::new(config))
}
