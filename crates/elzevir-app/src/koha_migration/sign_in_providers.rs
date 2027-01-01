// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's identity providers (`identity_providers`, `identity_provider_domains`) for the
//! switch (docs/specs/operations/institutional-login.md, section 8): each one that says who
//! somebody is becomes a provider of the library, offered to nobody and without its secret,
//! and what the library had chosen there is named, to be chosen again here.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::dump::{Row, Table};
use super::{KohaPlan, number, text};
use crate::sign_in_providers::{
    Family, IssuerProblem, MAX_NAME_CHARS, MAX_PROVIDERS, ProviderEntry, ProviderProblem,
    SecretState,
};

/// The end of the address of a provider's configuration (section 4 of the
/// standard's Discovery 1.0); what comes before it is the issuer.
const DOCUMENT: &str = "/.well-known/openid-configuration";

/// Why a provider does not come (item 47).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProviderLeftOut {
    /// Its configuration is not what Koha writes.
    Unreadable,
    /// It has no address of a configuration document: plain OAuth, LDAP or CAS.
    NoDocument,
    /// That address is not an `https` one with the ending of the standard.
    Address,
    /// It is not of one institution alone.
    ManyInstitutions,
    /// Google, for every domain, or for more or other ones than may be written here.
    Domains,
    /// It has no client identifier that can be sent.
    Client,
    /// There are more than a library may have.
    TooMany,
}

/// What the library had chosen in Koha, to be chosen again (item 46).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProviderNote {
    /// The description was too long, empty, or of two providers.
    Name,
    /// No row of its domains accepted anybody.
    Unused,
    /// `allow_opac`, with the patron found by the e-mail.
    PatronsByEmail,
    /// `allow_opac`, with the patron found by the card number.
    PatronsByCardNumber,
    /// `allow_opac`, with the patron found by the user name, which is no way here.
    PatronsByUserName,
    /// `allow_staff`.
    Staff,
    /// `auto_register_opac`.
    MadePatrons,
    /// `auto_register_staff`.
    MadeStaff,
    /// `update_on_auth`.
    Updated,
    /// Only the addresses of some domains entered, which is Google's alone here.
    SomeDomains,
    /// A domain stood for those below it too, which none does here.
    DomainsBelow,
}

/// What reading the providers found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SignInProvidersRead {
    /// The providers that come, in the order they were registered.
    pub providers: Vec<ProviderEntry>,
    /// The providers left out, by name.
    pub left: Vec<(String, ProviderLeftOut)>,
    /// The names of the providers each note is about.
    pub notes: BTreeMap<ProviderNote, Vec<String>>,
}

/// Reads the providers into the plan.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let mut providers: Vec<&Row> = rows(Table::IdentityProviders).iter().collect();
    providers.sort_by_key(|row| number(text(row, "identity_provider_id").as_deref()));
    let read = &mut plan.sign_in_providers;
    for row in providers {
        let id = text(row, "identity_provider_id");
        let domains: Vec<Domain> = rows(Table::IdentityProviderDomains)
            .iter()
            .filter(|domain| id.is_some() && text(domain, "identity_provider_id") == id)
            .map(Domain::of)
            .collect();
        let (name, whole) = name(row, &read.providers);
        let entry = entry(row, name.clone(), &domains);
        match entry {
            Ok(_) if read.providers.len() >= MAX_PROVIDERS => {
                read.left.push((name, ProviderLeftOut::TooMany));
            }
            Ok(entry) => {
                let mut notes = notes(row, &entry, &domains);
                if !whole {
                    notes.insert(ProviderNote::Name);
                }
                for note in notes {
                    read.notes.entry(note).or_default().push(name.clone());
                }
                read.providers.push(entry);
            }
            Err(why) => read.left.push((name, why)),
        }
    }
}

/// One row of `identity_provider_domains`.
struct Domain {
    /// The domain in small letters; `None` for every one.
    name: Option<String>,
    /// Whether it starts with `*`, which stands for the domains that end so.
    and_below: bool,
    patrons: Side,
    staff: Side,
    updated: bool,
}

/// What a domain allowed in one interface.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Side {
    Refused,
    Entered,
    /// It entered, and the record of who had none was made.
    Made,
}

impl Side {
    fn enters(self) -> bool {
        self != Self::Refused
    }
}

impl Domain {
    fn of(row: &Row) -> Self {
        let on = |column| text(row, column).is_some_and(|value| value != "0");
        let written = text(row, "domain");
        let and_below = written.as_deref().is_some_and(|name| name.starts_with('*'));
        // Koha asks first whether the provider is allowed in that interface.
        let side = |allowed, made| match (on(allowed), on(made)) {
            (false, _) => Side::Refused,
            (true, false) => Side::Entered,
            (true, true) => Side::Made,
        };
        let patrons = side("allow_opac", "auto_register_opac");
        let staff = side("allow_staff", "auto_register_staff");
        Self {
            name: written.map(|name| name.trim_start_matches(['*', '.']).to_ascii_lowercase()),
            and_below,
            patrons,
            staff,
            updated: (patrons.enters() || staff.enters()) && on("update_on_auth"),
        }
    }

    fn enters(&self) -> bool {
        self.patrons.enters() || self.staff.enters()
    }
}

/// The name on one line and cut to what the button takes, and whether that is all of it. Two
/// with the same description get their codes, which Koha keeps apart.
fn name(row: &Row, taken: &[ProviderEntry]) -> (String, bool) {
    let code = text(row, "code").unwrap_or_default();
    let written = text(row, "description");
    let described = written.is_some();
    let line = written
        .unwrap_or_else(|| code.clone())
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let cut = |line: &str, room: usize| -> String {
        let cut: String = line.chars().take(room).collect();
        cut.trim_end().to_owned()
    };
    let short = cut(&line, MAX_NAME_CHARS);
    if taken.iter().any(|other| other.name == short) {
        let code = format!(" ({code})");
        let room = MAX_NAME_CHARS.saturating_sub(code.chars().count());
        return (cut(&line, room) + &code, false);
    }
    let whole = described && short == line;
    (short, whole)
}

/// The provider as registered here, never with its secret.
fn entry(row: &Row, name: String, domains: &[Domain]) -> Result<ProviderEntry, ProviderLeftOut> {
    let config: Value = text(row, "config")
        .and_then(|config| serde_json::from_str(&config).ok())
        .ok_or(ProviderLeftOut::Unreadable)?;
    let field = |field: &str| config.get(field).and_then(Value::as_str).map(str::trim);
    let document = field("well_known_url")
        .filter(|address| !address.is_empty())
        .ok_or(ProviderLeftOut::NoDocument)?;
    let issuer = document
        .strip_suffix(DOCUMENT)
        .ok_or(ProviderLeftOut::Address)?;
    let google = matches!(Family::of(issuer), Ok(Family::Google));
    // With a row for every domain, Koha let in every account of Google.
    if google && domains.iter().any(|domain| domain.name.is_none()) {
        return Err(ProviderLeftOut::Domains);
    }
    ProviderEntry {
        name,
        issuer: issuer.to_owned(),
        client_id: field("key").unwrap_or_default().to_owned(),
        domains: domains
            .iter()
            .filter(|domain| google && domain.enters())
            .filter_map(|domain| domain.name.clone())
            .collect(),
        own_network: false,
        secret: SecretState::Needed,
    }
    .checked()
    .map_err(|problem| match problem {
        ProviderProblem::ClientId => ProviderLeftOut::Client,
        ProviderProblem::Domain | ProviderProblem::DomainNeeded => ProviderLeftOut::Domains,
        ProviderProblem::Issuer(IssuerProblem::SharedTenant | IssuerProblem::OpenToAnybody) => {
            ProviderLeftOut::ManyInstitutions
        }
        // The name was cut to fit, and the last two are of an offer, which this is not.
        ProviderProblem::Issuer(_)
        | ProviderProblem::Name
        | ProviderProblem::PatronField
        | ProviderProblem::NewcomerPlace => ProviderLeftOut::Address,
    })
}

fn notes(row: &Row, entry: &ProviderEntry, domains: &[Domain]) -> BTreeSet<ProviderNote> {
    let any = |has: fn(&Domain) -> bool| domains.iter().any(has);
    let found_by = match text(row, "matchpoint").as_deref() {
        Some("cardnumber") => ProviderNote::PatronsByCardNumber,
        Some("userid") => ProviderNote::PatronsByUserName,
        _ => ProviderNote::PatronsByEmail,
    };
    let of_google = !entry.domains.is_empty();
    [
        (!any(Domain::enters), ProviderNote::Unused),
        (any(|d| d.patrons.enters()), found_by),
        (any(|d| d.staff.enters()), ProviderNote::Staff),
        (any(|d| d.patrons == Side::Made), ProviderNote::MadePatrons),
        (any(|d| d.staff == Side::Made), ProviderNote::MadeStaff),
        (any(|d| d.updated), ProviderNote::Updated),
        (
            !of_google && any(|d| d.name.is_some()),
            ProviderNote::SomeDomains,
        ),
        (
            of_google && any(|d| d.and_below),
            ProviderNote::DomainsBelow,
        ),
    ]
    .into_iter()
    .filter_map(|(so, note)| so.then_some(note))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(cells: &[(&'static str, &str)]) -> Row {
        cells
            .iter()
            .map(|(column, value)| (*column, Some(value.as_bytes().to_vec())))
            .collect()
    }

    fn provider(id: &str, config: &str) -> Row {
        row(&[
            ("identity_provider_id", id),
            ("code", &format!("campus{id}")),
            ("description", "Universidade Fictícia"),
            ("protocol", "OIDC"),
            ("config", config),
            ("matchpoint", "email"),
        ])
    }

    fn of(address: &str) -> String {
        format!(
            r#"{{"key":"biblioteca","secret":"segredo-ficticio","well_known_url":"{address}/.well-known/openid-configuration"}}"#
        )
    }

    fn domain(id: &str, name: Option<&str>, on: &[&'static str]) -> Row {
        let mut cells = vec![("identity_provider_id", id)];
        cells.extend(name.map(|name| ("domain", name)));
        cells.extend(on.iter().map(|column| (*column, "1")));
        row(&cells)
    }

    fn read_all(providers: Vec<Row>, domains: Vec<Row>) -> SignInProvidersRead {
        let mut plan = KohaPlan::default();
        let tables = BTreeMap::from([
            (Table::IdentityProviders, providers),
            (Table::IdentityProviderDomains, domains),
        ]);
        read(&tables, &mut plan);
        plan.sign_in_providers
    }

    fn left(config: &str, domains: Vec<Row>) -> ProviderLeftOut {
        let read = read_all(vec![provider("1", config)], domains);
        assert_eq!(read.providers, []);
        read.left.first().unwrap().1
    }

    #[test]
    fn a_provider_comes_without_its_secret_and_with_what_to_choose_again() {
        let read = read_all(
            vec![provider(
                "1",
                &of("https://login.ficticia.example/realms/campus"),
            )],
            vec![domain(
                "1",
                Some("ficticia.example"),
                &[
                    "allow_opac",
                    "auto_register_opac",
                    "auto_register_staff",
                    "update_on_auth",
                ],
            )],
        );
        let [entry] = &read.providers[..] else {
            panic!("{read:?}");
        };
        assert_eq!(entry.issuer, "https://login.ficticia.example/realms/campus");
        assert_eq!(entry.client_id, "biblioteca");
        assert_eq!(entry.secret, SecretState::Needed);
        assert!(entry.domains.is_empty());
        assert!(!format!("{read:?}").contains("segredo"), "{read:?}");
        // It was not allowed for the staff, so it never made one.
        assert_eq!(
            read.notes.keys().copied().collect::<Vec<_>>(),
            [
                ProviderNote::PatronsByEmail,
                ProviderNote::MadePatrons,
                ProviderNote::Updated,
                ProviderNote::SomeDomains,
            ]
        );
    }

    #[test]
    fn google_comes_with_the_domains_that_entered() {
        let google = of("https://accounts.google.com");
        let read = read_all(
            vec![provider("1", &google)],
            vec![
                domain("1", Some("*.Ficticia.example"), &["allow_opac"]),
                domain("1", Some("outra.example"), &[]),
                domain("2", Some("alheia.example"), &["allow_opac"]),
            ],
        );
        assert_eq!(read.providers[0].domains, ["ficticia.example"]);
        assert!(read.notes.contains_key(&ProviderNote::DomainsBelow));
        for domains in [vec![], vec![domain("1", None, &["allow_opac"])]] {
            assert_eq!(left(&google, domains), ProviderLeftOut::Domains);
        }
    }

    #[test]
    fn what_says_nothing_of_who_somebody_is_stays_there() {
        let oauth = r#"{"key":"k","secret":"s","authorize_url":"https://a.example/a","token_url":"https://a.example/t"}"#;
        for (config, why) in [
            ("not json", ProviderLeftOut::Unreadable),
            (oauth, ProviderLeftOut::NoDocument),
            (
                &*of("http://login.ficticia.example"),
                ProviderLeftOut::Address,
            ),
            (
                r#"{"key":"k","well_known_url":"https://login.ficticia.example/configuration"}"#,
                ProviderLeftOut::Address,
            ),
            (
                &*of("https://login.microsoftonline.com/common/v2.0"),
                ProviderLeftOut::ManyInstitutions,
            ),
            (
                r#"{"well_known_url":"https://login.ficticia.example/.well-known/openid-configuration"}"#,
                ProviderLeftOut::Client,
            ),
        ] {
            assert_eq!(left(config, Vec::new()), why, "{config}");
        }
    }

    #[test]
    fn two_of_the_same_name_get_their_codes_and_the_sixth_stays() {
        let providers = (1..=6)
            .rev()
            .map(|id| provider(&id.to_string(), &of(&format!("https://l{id}.example"))))
            .collect();
        let read = read_all(providers, Vec::new());
        let names: Vec<&str> = read.providers.iter().map(|entry| &*entry.name).collect();
        assert_eq!(
            names[..2],
            ["Universidade Fictícia", "Universidade Fictícia (campus2)"]
        );
        assert_eq!(names.len(), MAX_PROVIDERS);
        assert_eq!(
            read.left,
            [(
                "Universidade Fictícia (campus6)".to_owned(),
                ProviderLeftOut::TooMany
            )]
        );
        assert_eq!(read.notes[&ProviderNote::Unused].len(), MAX_PROVIDERS);
    }
}
