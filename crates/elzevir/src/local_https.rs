// SPDX-License-Identifier: GPL-3.0-or-later
//! The protected address of the library's network and the certificate Elzevir makes for it
//! (docs/specs/operations/access-addresses.md, §8).

use std::io::Read as _;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use jiff::civil::Date;
use jiff::{Timestamp, ToSpan as _, tz::TimeZone};
use rcgen::{
    BasicConstraints, CertificateParams, CidrSubnet, DistinguishedName, DnType,
    ExtendedKeyUsagePurpose, GeneralSubtree, IsCa, Issuer, KeyPair, KeyUsagePurpose,
    NameConstraints, SanType,
};
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use serde::{Deserialize, Serialize};

use crate::publishing::listener::{Incoming, Limits, Peer};

/// The private folder of the authority, inside the data directory.
const FOLDER: &str = "local-https";
const FILE: &str = "certificates.json";
/// Most bytes read of the record.
const LIMIT: u64 = 64 * 1024;
/// How long the authority is valid, and each certificate it signs, in years.
const AUTHORITY_YEARS: i32 = 10;
const SERVER_YEARS: i32 = 1;
/// The certificate is made again when it has fewer days than this, a third of its validity.
const RENEWAL_DAYS: i64 = 120;
/// How often the server looks at the addresses of this computer again.
const LOOK: Duration = Duration::from_mins(1);
/// Most addresses named by the certificate.
const ADDRESSES: usize = 32;
/// The private ranges, the only ones the authority can vouch for.
const RANGES: [(IpAddr, u8); 4] = [
    (IpAddr::V4(std::net::Ipv4Addr::new(10, 0, 0, 0)), 8),
    (IpAddr::V4(std::net::Ipv4Addr::new(172, 16, 0, 0)), 12),
    (IpAddr::V4(std::net::Ipv4Addr::new(192, 168, 0, 0)), 16),
    (
        IpAddr::V6(std::net::Ipv6Addr::new(0xfc00, 0, 0, 0, 0, 0, 0, 0)),
        7,
    ),
];
const FAILED: &str = "cannot prepare the certificate of the library's network";

/// A certificate and its private key, both in PEM.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    certificate: String,
    key: String,
}

impl Drop for Pair {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.key);
    }
}

/// The certificate in use, which the authority signed.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Server {
    addresses: Vec<IpAddr>,
    until: Date,
    pair: Pair,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    /// What tells this authority from that of another library, in the list of the browser.
    mark: String,
    until: Date,
    authority: Pair,
    server: Option<Server>,
}

/// The addresses of this computer that the certificate names, in a fixed order.
fn private(addresses: &[IpAddr]) -> Vec<IpAddr> {
    let mut found: Vec<IpAddr> = addresses
        .iter()
        .copied()
        .filter(|address| match address {
            IpAddr::V4(address) => address.is_private(),
            IpAddr::V6(address) => address.is_unique_local(),
        })
        .collect();
    found.sort();
    found.dedup();
    found.truncate(ADDRESSES);
    found
}

/// Makes `params` hold from the day before `today`, for a desk whose clock is late.
fn valid(params: &mut CertificateParams, today: Date, until: Date) -> Result<(), String> {
    let midnight = |day: Date| {
        let part = |part: i8| u8::try_from(part).map_err(|_| FAILED);
        let (month, day_of_month) = (part(day.month())?, part(day.day())?);
        Ok::<_, String>(rcgen::date_time_ymd(
            i32::from(day.year()),
            month,
            day_of_month,
        ))
    };
    params.not_before = midnight(today.yesterday().map_err(|_| FAILED)?)?;
    params.not_after = midnight(until)?;
    Ok(())
}

/// The parameters of the authority: the same `mark` gives the same name, which is how a
/// certificate says who signed it.
fn authority(mark: &str) -> CertificateParams {
    let mut params = CertificateParams::default();
    let mut name = DistinguishedName::new();
    name.push(DnType::OrganizationName, "Elzevir");
    name.push(DnType::CommonName, format!("Elzevir {mark}"));
    params.distinguished_name = name;
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    params.name_constraints = Some(NameConstraints {
        permitted_subtrees: RANGES
            .into_iter()
            .map(|(address, prefix)| {
                GeneralSubtree::IpAddress(CidrSubnet::from_addr_prefix(address, prefix))
            })
            // Without a name here, every name would be allowed.
            .chain([GeneralSubtree::DnsName("local".to_owned())])
            .collect(),
        excluded_subtrees: Vec::new(),
    });
    params
}

impl Record {
    fn new(today: Date) -> Result<Self, String> {
        let mark = crate::backup_archive::identifier()?
            .chars()
            .take(8)
            .collect::<String>();
        let until = today
            .checked_add(AUTHORITY_YEARS.years())
            .map_err(|_| FAILED)?;
        let mut params = authority(&mark);
        valid(&mut params, today, until)?;
        let key = KeyPair::generate().map_err(|_| FAILED)?;
        let certificate = params.self_signed(&key).map_err(|_| FAILED)?;
        Ok(Self {
            mark,
            until,
            authority: Pair {
                certificate: certificate.pem(),
                key: key.serialize_pem(),
            },
            server: None,
        })
    }

    /// Whether the certificate names every one of `addresses` and is not near its end.
    fn serves(&self, addresses: &[IpAddr], today: Date) -> bool {
        self.server.as_ref().is_some_and(|server| {
            addresses.iter().all(|one| server.addresses.contains(one))
                && today
                    .checked_add(RENEWAL_DAYS.days())
                    .is_ok_and(|soon| soon < server.until)
        })
    }

    fn sign(&mut self, addresses: Vec<IpAddr>, today: Date) -> Result<(), String> {
        let until = today
            .checked_add(SERVER_YEARS.years())
            .map_err(|_| FAILED)?
            .min(self.until);
        let mut params = CertificateParams::default();
        let mut name = DistinguishedName::new();
        name.push(DnType::CommonName, "Elzevir");
        params.distinguished_name = name;
        valid(&mut params, today, until)?;
        params.subject_alt_names = addresses.iter().copied().map(SanType::IpAddress).collect();
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.use_authority_key_identifier_extension = true;
        let signer = KeyPair::from_pem(&self.authority.key).map_err(|_| FAILED)?;
        let issuer = Issuer::new(authority(&self.mark), signer);
        let key = KeyPair::generate().map_err(|_| FAILED)?;
        let certificate = params.signed_by(&key, &issuer).map_err(|_| FAILED)?;
        self.server = Some(Server {
            addresses,
            until,
            pair: Pair {
                certificate: certificate.pem(),
                key: key.serialize_pem(),
            },
        });
        Ok(())
    }

    /// The certificate in use, ready for a connection; `None` for a damaged record.
    fn ready(&self) -> Option<Arc<CertifiedKey>> {
        let pair = &self.server.as_ref()?.pair;
        let chain = [&pair.certificate, &self.authority.certificate]
            .into_iter()
            .map(|pem| CertificateDer::from_pem_slice(pem.as_bytes()).ok())
            .collect::<Option<Vec<_>>>()?;
        let key = PrivateKeyDer::from_pem_slice(pair.key.as_bytes()).ok()?;
        CertifiedKey::from_der(chain, key, &rustls::crypto::ring::default_provider())
            .map(Arc::new)
            .ok()
    }
}

/// The record in the private folder of the data directory.
struct Store<'a> {
    data: &'a Path,
}

impl Store<'_> {
    fn file(&self) -> PathBuf {
        self.data.join(FOLDER).join(FILE)
    }

    /// `None` when there is none, or a damaged one: it can always be made again.
    fn load(&self) -> Option<Record> {
        let path = self.file();
        if crate::backup_archive::regular(&path).ok()? > LIMIT {
            return None;
        }
        let mut bytes = zeroize::Zeroizing::new(Vec::new());
        std::fs::File::open(path)
            .and_then(|file| file.take(LIMIT).read_to_end(&mut bytes))
            .ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    fn save(&self, record: &Record) -> Result<(), String> {
        let folder = self.data.join(FOLDER);
        crate::backup_cli::make_directory(&folder)?;
        crate::file_owner::private_tree(&folder, self.data)?;
        let bytes = zeroize::Zeroizing::new(serde_json::to_vec(record).map_err(|_| FAILED)?);
        crate::private_record::publish(self.data, &self.file(), &bytes)
    }

    /// The record that names `addresses` today, made or renewed when it has to be.
    fn current(&self, addresses: &[IpAddr], today: Date) -> Result<Record, String> {
        let addresses = private(addresses);
        let kept = self.load().filter(|record| {
            today < record.until && KeyPair::from_pem(&record.authority.key).is_ok()
        });
        let mut record = match kept {
            Some(record) if record.serves(&addresses, today) && record.ready().is_some() => {
                return Ok(record);
            }
            Some(record) => record,
            None => Record::new(today)?,
        };
        record.sign(addresses, today)?;
        self.save(&record)?;
        Ok(record)
    }
}

/// The public certificate of the authority of this library, made when there is none yet. It
/// is what the other computers install; it holds no key.
pub(crate) fn authority_certificate(data: &Path) -> Result<String, String> {
    let record = Store { data }.current(&crate::addresses::local_ips(), today())?;
    Ok(record.authority.certificate.clone())
}

/// The certificate of the authority as the library keeps it, for the panel's own test.
pub(crate) fn kept_authority(data: &Path) -> Option<CertificateDer<'static>> {
    let record = Store { data }.load()?;
    CertificateDer::from_pem_slice(record.authority.certificate.as_bytes()).ok()
}

/// The validity goes by whole days, whatever the library's time zone.
fn today() -> Date {
    Timestamp::now().to_zoned(TimeZone::UTC).date()
}

/// The certificate in use, put in the place of the one before it with no restart.
#[derive(Debug, Default)]
struct Key(RwLock<Option<Arc<CertifiedKey>>>);

impl ResolvesServerCert for Key {
    fn resolve(&self, _: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// The protected address, ready to serve.
pub(crate) struct Protected {
    incoming: Incoming,
    key: Arc<Key>,
    data: PathBuf,
    /// The addresses the certificate in use names; `None` while there is none.
    named: Option<Vec<IpAddr>>,
}

impl Protected {
    /// Prepares the certificate and starts to accept on `listener`.
    pub(crate) fn open(listener: tokio::net::TcpListener, data: &Path) -> Result<Self, String> {
        let key = Arc::new(Key::default());
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|_| FAILED)?
            .with_no_client_auth()
            .with_cert_resolver(Arc::clone(&key) as _);
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        let limits = Limits {
            // Large files are read here, as at the main address.
            silence: Duration::from_mins(10),
            ..Limits::default()
        };
        let incoming =
            Incoming::new(vec![listener], &Arc::new(config), limits).map_err(|_| FAILED)?;
        // Without a certificate this address refuses every visit until it has one, and the
        // library opens all the same.
        let named = look(data, &key).inspect_err(|_| not_renewed()).ok();
        Ok(Self {
            incoming,
            key,
            data: data.to_owned(),
            named,
        })
    }

    /// Serves `app` until `stop` ends, and follows the addresses of this computer.
    pub(crate) async fn serve(
        self,
        app: axum::Router,
        stop: impl Future<Output = ()> + Send + 'static,
    ) -> std::io::Result<()> {
        let Self {
            incoming,
            key,
            data,
            named,
        } = self;
        let app = elzevir_web::restrict_access(
            elzevir_web::encrypted_network(app),
            elzevir_web::AccessPolicy::default(),
        )
        .layer(axum::middleware::map_request(crate::publishing::known_peer));
        let server = axum::serve(incoming, app.into_make_service_with_connect_info::<Peer>())
            .with_graceful_shutdown(stop);
        tokio::select! {
            ended = server.into_future() => ended,
            () = follow(data, key, named) => Ok(()),
        }
    }
}

/// Puts in use the certificate of the addresses this computer has now, and says which.
fn look(data: &Path, key: &Key) -> Result<Vec<IpAddr>, String> {
    let addresses = crate::addresses::local_ips();
    let record = Store { data }.current(&addresses, today())?;
    let ready = record.ready().ok_or(FAILED)?;
    *key.0.write().unwrap_or_else(PoisonError::into_inner) = Some(ready);
    Ok(private(&addresses))
}

fn not_renewed() {
    tracing::warn!(target: "elzevir::ops", event = "local_https.not_renewed");
}

/// Looks again from time to time; it never ends.
async fn follow(data: PathBuf, key: Arc<Key>, mut named: Option<Vec<IpAddr>>) {
    let mut day = today();
    loop {
        tokio::time::sleep(LOOK).await;
        let known = named.clone();
        let (data, key) = (data.clone(), Arc::clone(&key));
        let looked = tokio::task::spawn_blocking(move || {
            // The record is read again only for a new address or a new day.
            (known.as_ref() != Some(&private(&crate::addresses::local_ips())) || today() != day)
                .then(|| look(&data, &key))
        });
        match looked.await {
            Ok(Some(Ok(now))) => {
                named = Some(now);
                day = today();
            }
            Ok(Some(Err(_))) => not_renewed(),
            Ok(None) | Err(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use rustls::client::WebPkiServerVerifier;
    use rustls::client::danger::ServerCertVerifier as _;
    use rustls::pki_types::{ServerName, UnixTime};

    use super::*;

    const DAY: Date = jiff::civil::date(2027, 1, 4);

    fn ips(addresses: &[&str]) -> Vec<IpAddr> {
        addresses.iter().map(|one| one.parse().unwrap()).collect()
    }

    /// Whether a desk that installed the authority of `record` accepts it at `name` on `day`.
    fn accepted(record: &Record, name: &str, day: Date) -> bool {
        let mut roots = rustls::RootCertStore::empty();
        let pem = record.authority.certificate.as_bytes();
        roots
            .add(CertificateDer::from_pem_slice(pem).unwrap())
            .unwrap();
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let desk = WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider)
            .build()
            .unwrap();
        let ready = record.ready().unwrap();
        let seconds = day.to_zoned(TimeZone::UTC).unwrap().timestamp().as_second();
        let now = UnixTime::since_unix_epoch(Duration::from_secs(seconds.unsigned_abs()));
        let name = ServerName::try_from(name.to_owned()).unwrap();
        desk.verify_server_cert(&ready.cert[0], &ready.cert[1..], &name, &[], now)
            .is_ok()
    }

    #[test]
    fn a_desk_that_installed_the_authority_accepts_the_library_at_its_addresses() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store {
            data: folder.path(),
        };
        let here = ips(&["127.0.0.1", "192.168.0.10", "8.8.8.8", "fd00::1"]);
        let record = store.current(&here, DAY).unwrap();
        for (name, good) in [
            ("192.168.0.10", true),
            ("fd00::1", true),
            ("192.168.0.11", false),
            ("8.8.8.8", false),
        ] {
            assert_eq!(accepted(&record, name, DAY), good, "{name}");
        }
        assert!(accepted(&record, "192.168.0.10", DAY.yesterday().unwrap()));
        assert!(!accepted(
            &record,
            "192.168.0.10",
            DAY.saturating_add(2.years())
        ));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&folder.path().join(FOLDER)), 0o700);
            assert_eq!(mode(&store.file()), 0o600);
        }
    }

    #[test]
    fn whoever_copies_the_key_cannot_imitate_a_site_of_the_internet() {
        let mut record = Record::new(DAY).unwrap();
        record.sign(ips(&["203.0.113.7"]), DAY).unwrap();
        assert!(!accepted(&record, "203.0.113.7", DAY));
        record.sign(ips(&["10.0.0.5"]), DAY).unwrap();
        assert!(accepted(&record, "10.0.0.5", DAY));
        // The same key, asked for a name.
        let mut params = CertificateParams::new(vec!["bank.example.com".to_owned()]).unwrap();
        valid(&mut params, DAY, DAY.saturating_add(1.years())).unwrap();
        let signer = KeyPair::from_pem(&record.authority.key).unwrap();
        let key = KeyPair::generate().unwrap();
        let forged = params
            .signed_by(&key, &Issuer::new(authority(&record.mark), signer))
            .unwrap();
        record.server.as_mut().unwrap().pair = Pair {
            certificate: forged.pem(),
            key: key.serialize_pem(),
        };
        assert!(!accepted(&record, "bank.example.com", DAY));
    }

    #[test]
    fn a_new_address_or_a_new_year_keeps_what_the_desks_installed() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store {
            data: folder.path(),
        };
        let first = store.current(&ips(&["192.168.0.10"]), DAY).unwrap();
        let made = |record: &Record| record.server.as_ref().unwrap().pair.certificate.clone();
        // Nothing new: the browser of a desk that did not install it keeps its exception.
        let same = store.current(&ips(&["192.168.0.10"]), DAY).unwrap();
        assert_eq!(made(&first), made(&same));
        // A cable unplugged for a moment is no reason either.
        assert_eq!(made(&first), made(&store.current(&[], DAY).unwrap()));
        let moved = store.current(&ips(&["10.0.0.5"]), DAY).unwrap();
        let later = DAY.saturating_add(300.days());
        let renewed = store.current(&ips(&["10.0.0.5"]), later).unwrap();
        assert_ne!(made(&first), made(&moved));
        assert_ne!(made(&moved), made(&renewed));
        for (record, day) in [(&moved, DAY), (&renewed, later)] {
            assert_eq!(record.authority.certificate, first.authority.certificate);
            assert!(accepted(record, "10.0.0.5", day));
        }
        assert!(accepted(
            &renewed,
            "10.0.0.5",
            DAY.saturating_add(500.days())
        ));
    }

    #[test]
    fn a_damaged_record_is_made_again() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store {
            data: folder.path(),
        };
        let first = store.current(&ips(&["10.0.0.5"]), DAY).unwrap();
        for damage in ["", "{}", "not json"] {
            std::fs::write(store.file(), damage).unwrap();
            let again = store.current(&ips(&["10.0.0.5"]), DAY).unwrap();
            assert_ne!(again.authority.certificate, first.authority.certificate);
            assert!(accepted(&again, "10.0.0.5", DAY));
        }
        let public = authority_certificate(folder.path()).unwrap();
        assert!(public.contains("BEGIN CERTIFICATE") && !public.contains("PRIVATE"));
    }
}
