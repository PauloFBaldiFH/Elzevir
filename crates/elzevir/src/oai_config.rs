// SPDX-License-Identifier: GPL-3.0-or-later
//! `[oai]` of `elzevir.toml` and the repository it opens (docs/specs/opac/oai-pmh.md,
//! items 1 and 2).

use std::sync::Arc;

use elzevir_app::oai::{OaiCatalog, OaiSettings};
use elzevir_app::rdf::IriBase;
use elzevir_store::ElzevirStore;
use elzevir_web::{OaiEvent, OaiRepository};
use serde::Deserialize;

use crate::health::Probe;
use crate::{logging, server_config};

/// The default records per response (`OAI-PMH:MaxCount`).
const DEFAULT_MAX_COUNT: usize = 50;
/// The most records per response.
const MAX_MAX_COUNT: usize = 1_000;

/// `[oai]` as written.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OaiSection {
    #[serde(default)]
    enabled: bool,
    repository_identifier: Option<String>,
    base_url: Option<String>,
    repository_name: Option<String>,
    #[serde(default)]
    admin_email: Vec<String>,
    max_count: Option<usize>,
}

impl OaiSection {
    /// The settings when the repository is on, or what is wrong with them.
    pub(crate) fn settings(&self) -> Result<Option<OaiSettings>, String> {
        if !self.enabled {
            return Ok(None);
        }
        let identifier = self
            .repository_identifier
            .clone()
            .ok_or("repository_identifier is required")?;
        let valid_identifier = (1..=64).contains(&identifier.len())
            && identifier
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'));
        if !valid_identifier {
            return Err(
                "repository_identifier has 1 to 64 letters, digits, '.', '-' or '_'".to_owned(),
            );
        }
        let base_url = self.base_url.clone().ok_or("base_url is required")?;
        let valid_url = (base_url.starts_with("http://") || base_url.starts_with("https://"))
            && !base_url.contains(['?', '#', ' '])
            && base_url.len() <= 512;
        if !valid_url {
            return Err("base_url is an http:// or https:// address, without ? or #".to_owned());
        }
        let name = self
            .repository_name
            .as_deref()
            .map(str::trim)
            .filter(|name| (1..=200).contains(&name.chars().count()))
            .ok_or("repository_name has 1 to 200 characters")?;
        if self.admin_email.is_empty()
            || self
                .admin_email
                .iter()
                .any(|email| !email.contains('@') || email.len() > 254)
        {
            return Err("admin_email lists at least one e-mail address".to_owned());
        }
        let max_count = self.max_count.unwrap_or(DEFAULT_MAX_COUNT);
        if !(1..=MAX_MAX_COUNT).contains(&max_count) {
            return Err(format!("max_count is 1 to {MAX_MAX_COUNT}"));
        }
        Ok(Some(OaiSettings {
            resources: resources(&base_url, None, None),
            repository_identifier: identifier,
            base_url,
            repository_name: name.to_owned(),
            admin_emails: self.admin_email.clone(),
            max_count,
        }))
    }
}

/// Where the IRIs of the BIBFRAME format start (item 16a): the server's `iri_base`, else
/// `/bibframe` at its public address, else at the host of `base_url`. A harvester keeps
/// what it read, so they never follow the host of a request.
fn resources(base_url: &str, iri_base: Option<&str>, public_address: Option<&str>) -> IriBase {
    let host_end = base_url
        .find("://")
        .map_or(0, |scheme| scheme.saturating_add(3));
    let host = base_url
        .char_indices()
        .find(|(at, character)| *at >= host_end && *character == '/')
        .and_then(|(at, _)| base_url.get(..at))
        .unwrap_or(base_url);
    let server = public_address.unwrap_or(host);
    iri_base
        .map_or_else(|| IriBase::new(&format!("{server}/bibframe")), IriBase::new)
        .with_server(server)
}

/// The repository of `settings` over `catalog`, with the addresses of `server`, logging as
/// the server of `probe`, which keeps the records left out.
pub(crate) fn repository(
    settings: &OaiSettings,
    server: &server_config::Settings,
    (store, catalog): (&Arc<ElzevirStore>, &Arc<dyn OaiCatalog>),
    probe: &Arc<Probe>,
) -> OaiRepository {
    let probe = Arc::clone(probe);
    let settings = OaiSettings {
        resources: resources(
            &settings.base_url,
            server.iri_base.as_deref(),
            server.public_address.as_deref(),
        ),
        ..settings.clone()
    };
    OaiRepository {
        catalog: Arc::clone(catalog),
        sets: Arc::clone(store) as _,
        reader: Arc::default(),
        settings: Arc::new(settings),
        log: Arc::new(move |event: OaiEvent| {
            probe.not_harvested(&event.broken);
            logging::oai_request(probe.instance(), &event);
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(text: &str) -> Result<Option<OaiSettings>, String> {
        toml::from_str::<OaiSection>(text)
            .map_err(|e| e.to_string())?
            .settings()
    }

    const VALID: &str = "enabled = true\nrepository_identifier = \"ELZ-TEST\"\n\
        base_url = \"https://opac.example.org/oai\"\nrepository_name = \"Biblioteca\"\n\
        admin_email = [\"admin@example.org\"]\n";

    #[test]
    fn a_section_is_off_until_enabled_and_takes_the_defaults() {
        assert_eq!(settings("").unwrap(), None);
        assert_eq!(settings("enabled = false\nmax_count = 0").unwrap(), None);
        let on = settings(VALID).unwrap().unwrap();
        assert_eq!(on.max_count, 50);
        assert_eq!(on.admin_emails, ["admin@example.org"]);
    }

    #[test]
    fn the_iris_follow_the_server_and_then_the_repository_address() {
        let instance = |base: &IriBase| {
            base.entity(elzevir_domain::statement::EntityRef {
                entity: elzevir_domain::statement::EntityKind::Instance,
                id: 7,
            })
        };
        let oai = "https://opac.example.org/lib/oai";
        for (iri_base, public_address, iri, page) in [
            (
                None,
                None,
                "https://opac.example.org/bibframe/instances/7",
                "https://opac.example.org/p",
            ),
            (
                None,
                Some("https://lib.example"),
                "https://lib.example/bibframe/instances/7",
                "https://lib.example/p",
            ),
            (
                Some("https://id.example/bf"),
                Some("https://lib.example"),
                "https://id.example/bf/instances/7",
                "https://lib.example/p",
            ),
        ] {
            let base = resources(oai, iri_base, public_address);
            assert_eq!(instance(&base), iri);
            assert_eq!(base.served("/p").as_deref(), Some(page));
        }
    }

    #[test]
    fn a_wrong_section_says_what_is_wrong() {
        for (change, error) in [
            (
                "repository_identifier = \"ELZ-TEST\"",
                "repository_identifier = \"ELZ TEST\"",
            ),
            (
                "base_url = \"https://opac.example.org/oai\"",
                "base_url = \"ftp://x\"",
            ),
            (
                "repository_name = \"Biblioteca\"",
                "repository_name = \" \"",
            ),
            ("admin_email = [\"admin@example.org\"]", "admin_email = []"),
        ] {
            let text = VALID.replace(change, error);
            assert!(settings(&text).is_err(), "{text}");
        }
        assert!(settings(&format!("{VALID}max_count = 1001")).is_err());
        assert!(settings(&format!("{VALID}sets = true")).is_err());
    }
}
