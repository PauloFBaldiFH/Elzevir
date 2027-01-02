// SPDX-License-Identifier: GPL-3.0-or-later
//! `elzevir.toml`, the typed configuration of a data directory (doc 04, decision 8, and
//! docs/specs/catalog/call-number.md). Every key is optional; an unknown key is an
//! error, so a typo is not silently ignored.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use elzevir_app::drafts::DraftField;
use elzevir_app::source_servers::{
    DEFAULT_TIMEOUT_SECONDS, DEFAULT_Z3950_PORT, MAX_TIMEOUT_SECONDS, PasswordState, QuerySettings,
    RecordCharset, RecordSyntax, ServerAccess, ServerEntry, ServerLogin, ServerRecords,
    ServerState, SruAccess, SruVersion, Z3950Access,
};
use elzevir_domain::call_number::{AuthorTable, MAX_TABLE_LINES, TableReport};
use elzevir_domain::long_overdue::{DEFAULT_MAX_DAYS, LongOverdueSettings, is_long_overdue_range};
use elzevir_domain::mobile_number::{MobileNumber, NumberDefaults};
use elzevir_domain::policy::CirculationFile;
#[cfg(test)]
use elzevir_domain::policy::{CirculationPolicy, CirculationRow};
use elzevir_domain::serial::history::IssueCount;
use jiff::tz::TimeZone;
use lettre::Address;
use lettre::message::Mailbox;
use serde::Deserialize;

use crate::notice_mail::{MailSettings, Security};
use crate::notice_phone::{Channel, Gateway, PhoneHours};
use crate::toml_fault::Fault;

pub(crate) mod ai;
mod keys;

/// Most bytes of `elzevir.toml`.
const MAX_CONFIG: u64 = 1 << 20;

/// Most bytes of the author table: the printed tables are a few hundred kilobytes.
const MAX_TABLE: u64 = 8 << 20;

/// What `elzevir.toml` says.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Config {
    /// Provider settings are inert until an authorized operation resolves them.
    ai: Option<ai::Profile>,
    /// Additional host-approved choices, never activated by their position.
    #[serde(default)]
    ai_profiles: Vec<ai::Profile>,
    /// Shared across profiles, including the file default.
    ai_daily_limit: Option<u32>,
    /// How call numbers are suggested.
    #[serde(default)]
    call_number: CallNumber,
    /// The library itself.
    #[serde(default)]
    library: Library,
    /// How the catalog numbers Items (docs/specs/serials/receiving.md, item 22.5).
    #[serde(default)]
    catalog: Catalog,
    /// Circulation settings that are not rules.
    #[serde(default)]
    circulation: Circulation,
    /// How long patrons' data is kept (docs/specs/circulation/lgpd.md).
    #[serde(default)]
    privacy: Privacy,
    /// How the search box reads what is typed (docs/specs/catalog/search.md).
    #[serde(default)]
    search: Search,
    /// The library's serials (docs/specs/serials/receiving.md, item 20).
    #[serde(default)]
    serials: Serials,
    /// How acquisitions sum and round prices (docs/specs/acquisitions/budgets.md,
    /// item 19).
    #[serde(default)]
    acquisitions: Acquisitions,
    /// How notices go out (docs/specs/circulation/notices.md).
    #[serde(default)]
    notices: Notices,
    /// The templates of printed documents (docs/specs/catalog/labels.md).
    #[serde(default)]
    printing: Printing,
    /// Other catalogues to copy records from (docs/specs/catalog/draft-sources.md).
    #[serde(default)]
    draft_sources: Vec<DraftSourceEntry>,
    /// The SIP2 server for self-check terminals (docs/specs/circulation/sip2.md).
    sip2: Option<crate::sip2_server::Sip2Section>,
    /// The Z39.50 server of the public catalog (docs/specs/opac/z3950.md).
    z3950: Option<crate::z3950_server::Z3950Section>,
    /// The OAI-PMH repository of the public catalog (docs/specs/opac/oai-pmh.md).
    #[serde(default)]
    oai: crate::oai_config::OaiSection,
    /// The SRU server of the public catalog (docs/specs/opac/sru.md).
    #[serde(default)]
    sru: crate::sru_config::SruSection,
    /// The OPAC's public address and password recovery
    /// (docs/specs/opac/patron-account.md, item 28).
    #[serde(default)]
    opac: crate::opac_config::OpacSection,
    /// The outside sources of covers (docs/specs/catalog/covers.md, item 18).
    #[serde(default)]
    covers: crate::covers_config::CoversSection,
    /// Purchase suggestions (docs/specs/acquisitions/suggestions.md, item 4).
    #[serde(default)]
    suggestions: crate::suggestions_config::SuggestionsSection,
    /// How long staged import batches are kept (docs/specs/catalog/import-recipe.md,
    /// Keeping preserved cells and lineage, point 10).
    #[serde(default)]
    import: crate::import_config::ImportSection,
    /// Koha preferences left for review by `import-koha-prefs`; accepted and never read
    /// (docs/specs/migration/koha-preferences.md, item 6).
    #[serde(rename = "koha_legacy")]
    _koha_legacy: Option<std::collections::BTreeMap<String, String>>,
}

/// One `[[draft_sources]]` entry (fontes-de-rascunho.md, items 16 and 17, and
/// cliente-z3950.md, items 15 and 16).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftSourceEntry {
    /// Shown in the origin, `sru:<name>` or `z3950:<name>`.
    name: String,
    /// `sru` or `z3950`.
    kind: String,
    /// From 1 to 60; 10 when absent.
    timeout_seconds: Option<u64>,
    /// Asked when absent.
    enabled: Option<bool>,
    /// `bibliographic` (when absent) or `authority` (fontes-de-autoridade.md, item 1).
    records: Option<String>,
    /// SRU: base URL, `http` or `https`, without a query string.
    url: Option<String>,
    /// SRU: `1.2` (when absent) or `2.0`.
    version: Option<String>,
    /// SRU: `marcxml` when absent.
    record_schema: Option<String>,
    /// The server's CQL index of each query field in SRU, and its Bib-1 attributes in
    /// Z39.50, such as `1=4 5=100`.
    fields: Option<DraftFields>,
    /// Z39.50: host name or address, without scheme or port.
    host: Option<String>,
    /// Z39.50: 210 when absent.
    port: Option<u16>,
    /// Z39.50: one or more databases, separated by commas.
    database: Option<String>,
    /// Z39.50: the record syntax, `usmarc` (when absent) or `unimarc`.
    syntax: Option<String>,
    /// Z39.50: `auto` (when absent), `utf-8`, `marc-8` (USMARC) or `iso-5426` (UNIMARC).
    encoding: Option<String>,
    /// Z39.50: Bib-1 attributes added to every term, such as `4=1`.
    attributes: Option<String>,
    /// Z39.50: the group of the login.
    group: Option<String>,
    /// The login the other library gave (copy-cataloging.md, item 10).
    login: Option<String>,
    /// Whether it asks for a password, which is typed on the screen and never here.
    needs_password: Option<bool>,
    /// Whether it is on the library's own network (item 22).
    own_network: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftFields {
    isbn: Option<String>,
    issn: Option<String>,
    title: Option<String>,
    author: Option<String>,
    any: Option<String>,
    personal_name: Option<String>,
    corporate_name: Option<String>,
    meeting_name: Option<String>,
    name: Option<String>,
    subject: Option<String>,
    uniform_title: Option<String>,
    year: Option<String>,
    lc_call_number: Option<String>,
    dewey: Option<String>,
    control_number: Option<String>,
    standard_identifier: Option<String>,
}

impl DraftFields {
    /// Each key with its field.
    fn entries(&self) -> Vec<(DraftField, Option<&str>)> {
        vec![
            (DraftField::Isbn, self.isbn.as_deref()),
            (DraftField::Issn, self.issn.as_deref()),
            (DraftField::Title, self.title.as_deref()),
            (DraftField::Author, self.author.as_deref()),
            (DraftField::Any, self.any.as_deref()),
            (DraftField::PersonalName, self.personal_name.as_deref()),
            (DraftField::CorporateName, self.corporate_name.as_deref()),
            (DraftField::MeetingName, self.meeting_name.as_deref()),
            (DraftField::Name, self.name.as_deref()),
            (DraftField::Subject, self.subject.as_deref()),
            (DraftField::UniformTitle, self.uniform_title.as_deref()),
            (DraftField::Year, self.year.as_deref()),
            (DraftField::LcCallNumber, self.lc_call_number.as_deref()),
            (DraftField::Dewey, self.dewey.as_deref()),
            (DraftField::ControlNumber, self.control_number.as_deref()),
            (
                DraftField::StandardIdentifier,
                self.standard_identifier.as_deref(),
            ),
        ]
    }
}

/// The value of `key` among the `names` it takes, or its default when absent.
fn choice<T: Default>(
    key: &str,
    names: &str,
    value: Option<&str>,
    parse: impl Fn(&str) -> Option<T>,
) -> Result<T, String> {
    value.map_or_else(
        || Ok(T::default()),
        |name| parse(name).ok_or_else(|| format!("{key} must be {names}, not {name}")),
    )
}

impl DraftSourceEntry {
    /// The server, or why it cannot be.
    fn server(&self) -> Result<ServerEntry, String> {
        let records = match self.records.as_deref() {
            None => ServerRecords::Bibliographic,
            Some(name) => ServerRecords::from_name(name)
                .ok_or_else(|| format!("records must be bibliographic or authority, not {name}"))?,
        };
        let timeout_seconds = match self.timeout_seconds {
            None => DEFAULT_TIMEOUT_SECONDS,
            Some(seconds) => u8::try_from(seconds).map_err(|_| {
                format!("timeout_seconds must be 1 to {MAX_TIMEOUT_SECONDS}, not {seconds}")
            })?,
        };
        let access = match self.kind.as_str() {
            "sru" => ServerAccess::Sru(self.sru()?),
            "z3950" => ServerAccess::Z3950(self.z3950()?),
            other => return Err(format!("kind must be sru or z3950, not {other}")),
        };
        ServerEntry {
            name: self.name.clone(),
            records,
            access,
            timeout_seconds,
            country: None,
            state: if self.enabled.unwrap_or(true) {
                ServerState::InUse
            } else {
                ServerState::Listed
            },
            login: ServerLogin {
                group: self.group.clone().unwrap_or_default(),
                name: self.login.clone().unwrap_or_default(),
                password: if self.needs_password.unwrap_or_default() {
                    PasswordState::Needed
                } else {
                    PasswordState::None
                },
            },
            own_network: self.own_network.unwrap_or_default(),
        }
        .checked()
        .map_err(|problem| problem.to_string())
    }

    /// How the SRU server is asked; Z39.50 keys are refused.
    fn sru(&self) -> Result<SruAccess, String> {
        refuse_keys(
            "sru",
            &[
                ("host", self.host.is_some()),
                ("port", self.port.is_some()),
                ("database", self.database.is_some()),
                ("syntax", self.syntax.is_some()),
                ("encoding", self.encoding.is_some()),
                ("attributes", self.attributes.is_some()),
                ("group", self.group.is_some()),
            ],
        )?;
        Ok(SruAccess {
            url: self.url.clone().unwrap_or_default(),
            version: choice(
                "version",
                "1.2 or 2.0",
                self.version.as_deref(),
                SruVersion::from_name,
            )?,
            record_schema: self
                .record_schema
                .clone()
                .unwrap_or_else(|| "marcxml".to_owned()),
            fields: self
                .search_fields()
                .map(|(field, index)| (field, index.to_owned()))
                .collect(),
        })
    }

    /// How the Z39.50 server is asked; SRU keys are refused.
    fn z3950(&self) -> Result<Z3950Access, String> {
        refuse_keys(
            "z3950",
            &[
                ("url", self.url.is_some()),
                ("version", self.version.is_some()),
                ("record_schema", self.record_schema.is_some()),
            ],
        )?;
        Ok(Z3950Access {
            host: self.host.clone().unwrap_or_default(),
            port: self.port.unwrap_or(DEFAULT_Z3950_PORT),
            databases: self
                .database
                .as_deref()
                .unwrap_or_default()
                .split(',')
                .map(str::to_owned)
                .collect(),
            syntax: choice(
                "syntax",
                "usmarc or unimarc",
                self.syntax.as_deref(),
                RecordSyntax::from_name,
            )?,
            charset: choice(
                "encoding",
                "auto, utf-8, marc-8 or iso-5426",
                self.encoding.as_deref(),
                RecordCharset::from_name,
            )?,
            query: QuerySettings::read(
                self.attributes.as_deref().unwrap_or_default(),
                self.search_fields(),
            )
            .map_err(|problem| problem.to_string())?,
        })
    }

    /// The search fields `fields` sets, with what it says of each.
    fn search_fields(&self) -> impl Iterator<Item = (DraftField, &str)> {
        self.fields
            .iter()
            .flat_map(DraftFields::entries)
            .filter_map(|(field, text)| Some((field, text?)))
    }
}

/// An error naming the first of `keys` that is set, which `kind` does not take.
fn refuse_keys(kind: &str, keys: &[(&str, bool)]) -> Result<(), String> {
    match keys.iter().find(|(_, set)| *set) {
        Some((key, _)) => Err(format!("{key} does not apply to kind {kind}")),
        None => Ok(()),
    }
}

/// The servers of `[[draft_sources]]`, in order, with unique names. They enter the
/// library's list once (docs/specs/catalog/copy-cataloging.md, item 3).
fn draft_servers(entries: &[DraftSourceEntry]) -> Result<Vec<ServerEntry>, String> {
    let mut servers: Vec<ServerEntry> = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let server = entry
            .server()
            .map_err(|e| format!("draft_sources[{index}]: {e}"))?;
        if servers.iter().any(|other| other.name == server.name) {
            return Err(format!(
                "draft_sources[{index}]: the name {} is repeated",
                server.name
            ));
        }
        servers.push(server);
    }
    Ok(servers)
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Notices {
    /// The mail server; no e-mail goes out when absent.
    email: Option<Email>,
    /// The calling code of a mobile number typed without one, digits only; 55 when
    /// absent (docs/specs/circulation/message-preferences.md, item 14).
    country: Option<String>,
    /// The area code of a mobile number typed without one; such numbers are refused
    /// when absent.
    area: Option<String>,
    /// Where answers to the library's e-mail go when the message has no reply address of
    /// its own; the sender when absent (docs/specs/circulation/notices.md, item 18a; Koha:
    /// `ReplytoDefault`).
    email_reply_to: Option<String>,
    /// Where e-mail that could not be delivered returns to; the sender when absent (item
    /// 18b; Koha: `ReturnpathDefault`).
    email_return_path: Option<String>,
    /// Who is told of the overdue notices that wait on paper because their patrons have no
    /// e-mail address; the branch when absent (item 33e; Koha:
    /// `AddressForFailedOverdueNotices`).
    overdue_report_to: Option<String>,
    /// The library's mailbox that gets a hidden copy of each notice sent by e-mail; none when
    /// absent (item 18d; Koha: `NoticeBcc`).
    notice_copy_to: Option<String>,
    /// Who is told of the Items that passed from an expired hold to the next one; the branch
    /// that has them when absent (holds.md, item 18b.6; Koha: `ExpireReservesAutoFillEmail`).
    passed_on_report_to: Option<String>,
    /// Who is told of the mistakes reported in the records; nobody when absent
    /// (docs/specs/opac/record-reports.md, item 25; Koha: `CatalogerEmails`).
    mistakes_to: Option<String>,
    /// Who is told of the problems reported in the pages of the OPAC; nobody when absent
    /// (docs/specs/opac/page-problems.md, item 14).
    problems_to: Option<String>,
    /// The hour of the day, in the library's time zone, from which notices go to the phone;
    /// 8 when absent (docs/specs/circulation/message-preferences.md, item 20a).
    phone_from_hour: Option<i8>,
    /// The hour of the day until which they go; 20 when absent.
    phone_until_hour: Option<i8>,
    /// The library's Telegram bot; off when absent (message-preferences.md, item 25).
    telegram: Option<Telegram>,
    /// The `WhatsApp` gateway; off when absent (message-preferences.md, item 20).
    whatsapp: Option<WhatsApp>,
    /// The SMS provider; off when absent.
    sms: Option<Sms>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WhatsApp {
    /// The gateway's address.
    url: String,
    /// `evolution` (when absent), for Evolution API v2, or `json`.
    gateway: Option<String>,
    /// The Evolution API instance.
    instance: Option<String>,
    /// The environment variable that holds the token, so it is not written here.
    token_env: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Telegram {
    /// The environment variable that holds the bot's token.
    token_env: String,
    /// The Bot API's address; `https://api.telegram.org` when absent.
    api: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sms {
    /// The provider's address.
    url: String,
    /// The environment variable that holds the token.
    token_env: String,
    /// Most characters of one message; 160 when absent, 0 for no limit.
    max_chars: Option<usize>,
}

/// The key of a channel that is configured and whose secret is not on this computer, such as
/// `notices.email.password_env`. The secret stays out of the data and of the backups, so a
/// restored library starts without it: only that channel stops
/// (docs/specs/circulation/notices.md, item 18f). It is told by the key and never by what is
/// written there, which by mistake may be the secret itself.
pub(crate) type MissingSecret = &'static str;

/// The secret in the variable `name`; `None` when it is not set, or is empty.
fn secret(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|secret| !secret.is_empty())
}

/// `url` when it is an HTTP or HTTPS address.
fn web_address(url: &str) -> Result<String, String> {
    if url.starts_with("https://") || url.starts_with("http://") {
        Ok(url.to_owned())
    } else {
        Err(format!(
            "url must start with https:// or http://, not {url}"
        ))
    }
}

impl WhatsApp {
    fn channel(&self, token: String) -> Result<Channel, String> {
        let gateway = match (
            self.gateway.as_deref().unwrap_or("evolution"),
            &self.instance,
        ) {
            ("evolution", Some(instance)) if !instance.trim().is_empty() => Gateway::Evolution {
                instance: instance.trim().to_owned(),
            },
            ("evolution", _) => return Err("the evolution gateway needs an instance".to_owned()),
            ("json", None) => Gateway::Json,
            ("json", Some(_)) => return Err("instance goes with the evolution gateway".to_owned()),
            (other, _) => return Err(format!("gateway must be evolution or json, not {other}")),
        };
        Ok(Channel::WhatsApp {
            url: web_address(&self.url)?,
            gateway,
            token,
        })
    }
}

impl Telegram {
    fn channel(&self, token: String) -> Result<Channel, String> {
        Ok(Channel::Telegram {
            api: web_address(self.api.as_deref().unwrap_or("https://api.telegram.org"))?,
            token,
        })
    }
}

impl Sms {
    fn channel(&self, token: String) -> Result<Channel, String> {
        Ok(Channel::Sms {
            url: web_address(&self.url)?,
            token,
            max_chars: self.max_chars.unwrap_or(160),
        })
    }
}

/// What `[notices]` gives the server to send with.
struct Channels {
    mail: Option<MailSettings>,
    numbers: NumberDefaults,
    phone: Vec<Channel>,
    /// The channels that wait for their secret.
    missing: Vec<MissingSecret>,
}

/// The library's addresses in `[notices]`: for answers, for returned mail, for the report of
/// overdue notices on paper, for the copies of notices and for the report of holds passed on.
type Addresses = (
    Option<Mailbox>,
    Option<Address>,
    Option<Mailbox>,
    Option<Address>,
    Option<Mailbox>,
);

impl Notices {
    /// The [`Addresses`], or which one is not an e-mail address. They stand in `[notices]`,
    /// and not with the mail server, so that the switch from Koha can write
    /// them before the library fills in its server.
    fn addresses(&self) -> Result<Addresses, String> {
        fn read<A: std::str::FromStr>(
            name: &str,
            value: Option<&str>,
        ) -> Result<Option<A>, String> {
            value
                .map(|text| {
                    text.parse()
                        .map_err(|_| format!("{name} is not an e-mail address: {text}"))
                })
                .transpose()
        }
        Ok((
            read("email_reply_to", self.email_reply_to.as_deref())?,
            read("email_return_path", self.email_return_path.as_deref())?,
            read("overdue_report_to", self.overdue_report_to.as_deref())?,
            read("notice_copy_to", self.notice_copy_to.as_deref())?,
            read("passed_on_report_to", self.passed_on_report_to.as_deref())?,
        ))
    }

    /// The hours of the day in which notices go to the phone, or why `path` does not give them.
    fn phone_hours(&self, path: &Path) -> Result<PhoneHours, String> {
        PhoneHours::new(self.phone_from_hour, self.phone_until_hour)
            .map_err(|e| format!("{}: notices: {e}", path.display()))
    }

    /// The mail server, the defaults of mobile numbers and the channels to the phone, or
    /// why `path` does not give them. A channel without its secret is checked as the others,
    /// and stops alone.
    fn settings(&self, path: &Path) -> Result<Channels, String> {
        let (reply_to, return_path, overdue_report_to, notice_copy_to, passed_on_report_to) = self
            .addresses()
            .map_err(|e| format!("{}: notices: {e}", path.display()))?;
        let list = |key: &str, text: Option<&str>| {
            text.map(|text| {
                text.parse().map_err(|_| {
                    format!(
                        "{}: notices: {key} is not a list of e-mail addresses: {text}",
                        path.display()
                    )
                })
            })
            .transpose()
        };
        let mistakes_to = list("mistakes_to", self.mistakes_to.as_deref())?;
        let problems_to = list("problems_to", self.problems_to.as_deref())?;
        let mut missing = Vec::new();
        let mail = match &self.email {
            Some(section) => section
                .settings()
                .map_err(|e| format!("{}: notices.email: {e}", path.display()))?
                .map_err(|secret| missing.push(secret))
                .ok()
                .map(|settings| MailSettings {
                    reply_to,
                    return_path,
                    overdue_report_to,
                    notice_copy_to,
                    passed_on_report_to,
                    mistakes_to,
                    problems_to,
                    ..settings
                }),
            None => None,
        };
        let numbers = self
            .numbers()
            .map_err(|e| format!("{}: notices: {e}", path.display()))?;
        let mut phone = Vec::new();
        let mut add = |key: &'static str,
                       variable: &str,
                       channel: &dyn Fn(String) -> Result<Channel, String>|
         -> Result<(), String> {
            let secret = secret(variable);
            let waits = secret.is_none();
            // Without the secret the rest of the section is still checked.
            let made = channel(secret.unwrap_or_default()).map_err(|e| {
                let section = key.strip_suffix(".token_env").unwrap_or(key);
                format!("{}: {section}: {e}", path.display())
            })?;
            if waits {
                missing.push(key);
                phone.push(Channel::Stopped(made.reach()));
            } else {
                phone.push(made);
            }
            Ok(())
        };
        // Telegram first: it takes only the numbers whose chat is linked (item 25).
        if let Some(section) = &self.telegram {
            add("notices.telegram.token_env", &section.token_env, &|token| {
                section.channel(token)
            })?;
        }
        if let Some(section) = &self.whatsapp {
            add("notices.whatsapp.token_env", &section.token_env, &|token| {
                section.channel(token)
            })?;
        }
        if let Some(section) = &self.sms {
            add("notices.sms.token_env", &section.token_env, &|token| {
                section.channel(token)
            })?;
        }
        Ok(Channels {
            mail,
            numbers,
            phone,
            missing,
        })
    }

    /// The country and area code mobile numbers are completed with, or why they are
    /// not ones.
    fn numbers(&self) -> Result<NumberDefaults, String> {
        let digits = |value: &Option<String>, most: usize, name: &str| match value {
            Some(code)
                if code.is_empty()
                    || code.len() > most
                    || !code.bytes().all(|b| b.is_ascii_digit()) =>
            {
                Err(format!("{name} is 1 to {most} digits"))
            }
            other => Ok(other.clone().unwrap_or_default()),
        };
        let defaults = NumberDefaults::default();
        let numbers = NumberDefaults {
            country: Some(digits(&self.country, 3, "country")?)
                .filter(|code| !code.is_empty())
                .unwrap_or(defaults.country),
            area: digits(&self.area, 4, "area")?,
        };
        // A Brazilian area code must be one in use, or every number typed without one
        // would be refused.
        if !numbers.area.is_empty() && MobileNumber::read("9876-5432", &numbers).is_err() {
            return Err(format!("area {} is not an area code in use", numbers.area));
        }
        Ok(numbers)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Email {
    /// The sender's address, such as `Biblioteca <biblioteca@example.org>`.
    from: String,
    /// The mail server.
    host: String,
    /// Its port; 465 with `tls`, 587 with `starttls`, 25 with `none` when absent.
    port: Option<u16>,
    /// `tls`, `starttls` (when absent) or `none`.
    security: Option<String>,
    /// The user to sign in as; no sign-in when absent.
    user: Option<String>,
    /// The environment variable that holds the password, so it is not written here.
    password_env: Option<String>,
}

impl Email {
    /// The settings, or why they cannot be; reads the password from its variable. Inside, the
    /// secret the channel waits for, when only that is missing.
    fn settings(&self) -> Result<Result<MailSettings, MissingSecret>, String> {
        let security = match self.security.as_deref().unwrap_or("starttls") {
            "tls" => Security::Tls,
            "starttls" => Security::StartTls,
            "none" => Security::None,
            other => {
                return Err(format!(
                    "security must be tls, starttls or none, not {other}"
                ));
            }
        };
        let from = self
            .from
            .parse()
            .map_err(|_| format!("from is not an e-mail address: {}", self.from))?;
        let credentials = match (&self.user, &self.password_env) {
            (None, None) => None,
            (Some(user), Some(variable)) => {
                let Some(password) = secret(variable) else {
                    return Ok(Err("notices.email.password_env"));
                };
                Some((user.clone(), password))
            }
            _ => return Err("user and password_env go together".to_owned()),
        };
        Ok(Ok(MailSettings {
            from,
            host: self.host.clone(),
            port: self.port.unwrap_or(match security {
                Security::Tls => 465,
                Security::StartTls => 587,
                Security::None => 25,
            }),
            security,
            credentials,
            reply_to: None,
            return_path: None,
            overdue_report_to: None,
            notice_copy_to: None,
            passed_on_report_to: None,
            mistakes_to: None,
            problems_to: None,
        }))
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Circulation {
    /// Declaring long overdue Items lost; off when absent (docs/specs/circulation/account.md).
    long_overdue: Option<LongOverdue>,
    /// Holds (docs/specs/circulation/holds.md).
    #[serde(default)]
    holds: Holds,
    /// Where a renewal's new period starts, `due_date` or `now`; `due_date` when absent
    /// (docs/specs/circulation/renewal.md, item 5; Koha: `ManualRenewalPeriodBase`).
    renewal_base: Option<elzevir_domain::circulation::RenewalBase>,
    /// Where an automatic renewal's new period starts, `due_date` or `now`; `due_date` when
    /// absent (docs/specs/circulation/automatic-renewal.md, item 6; Koha:
    /// `AutomaticRenewalPeriodBase`).
    automatic_renewal_base: Option<elzevir_domain::circulation::RenewalBase>,
    /// Whether the automatic renewals send their result notices; on when absent
    /// (docs/specs/circulation/automatic-renewal.md, item 13; Koha: `AutoRenewalNotices`).
    automatic_renewal_notices: Option<bool>,
    /// Whether patrons turn automatic renewal on and off on the OPAC; off when absent
    /// (docs/specs/circulation/automatic-renewal.md, item 16; Koha:
    /// `AllowPatronToControlAutorenewal`).
    patrons_control_automatic_renewal: Option<bool>,
    /// Whether the desk lends Items to be used inside the library, due the same day; off
    /// when absent (docs/specs/circulation/checkout.md, item 19; Koha: `OnSiteCheckouts`).
    on_site_checkouts: Option<bool>,
    /// Whether a check-in of an Item not on loan records an in-house use; off when absent
    /// (docs/specs/circulation/check-in.md, item 10; Koha: `RecordLocalUseOnReturn`).
    record_local_use: Option<bool>,
    /// Where a renewed enrolment's new period starts, `now`, `expiry` or `combination`;
    /// `now` when absent (docs/specs/circulation/patrons.md, item 27; Koha:
    /// `BorrowerRenewalPeriodBase`).
    enrolment_renewal_base: Option<elzevir_domain::patron::EnrolmentRenewalBase>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Holds {
    /// Cancel the holds waiting past their last day to pick up; off when absent (Koha:
    /// `ExpireReservesMaxPickUpDelay`).
    expire_waiting: Option<bool>,
    /// Let patrons suspend and resume their own holds on the OPAC and the API; on when
    /// absent (Koha: `SuspendHoldsOpac`).
    patrons_suspend: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LongOverdue {
    /// Days past due after which the Item is lost.
    days: u32,
    /// The lost status it gets; 1 when absent.
    lost_status: Option<i64>,
    /// Charge the patron and end the loan; off when absent.
    charge: Option<bool>,
    /// Due dates older than this many days are left alone; 366 when absent.
    max_days: Option<u32>,
    /// End the loan even without charging; off when absent.
    mark_returned: Option<bool>,
    /// Lost statuses whose Items the run leaves alone; none when absent.
    #[serde(default)]
    skip_lost_statuses: Vec<i64>,
}

impl LongOverdue {
    /// The settings, or why they cannot be.
    fn settings(&self) -> Result<LongOverdueSettings, String> {
        let lost_status = self.lost_status.unwrap_or(1);
        // Koha skips a range whose lost value is zero, since zero is "not lost".
        if lost_status <= 0 {
            return Err("lost_status must be above zero".to_owned());
        }
        let max_days = self.max_days.unwrap_or(DEFAULT_MAX_DAYS);
        if !is_long_overdue_range(self.days, max_days) {
            return Err(format!(
                "days must be at least 1 and below max_days ({max_days}); to never declare an \
                 overdue Item lost, remove the section"
            ));
        }
        Ok(LongOverdueSettings {
            days: self.days,
            max_days,
            lost_status,
            charge: self.charge.unwrap_or(false),
            mark_returned: self.mark_returned.unwrap_or(false),
            skip_lost_statuses: self.skip_lost_statuses.clone(),
        })
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Printing {
    /// The spine label template, relative to the data directory; the built-in one when
    /// absent (etiquetas.md, item 5).
    spine_labels: Option<PathBuf>,
    /// The patron card template, likewise (carteirinhas.md, item 4).
    patron_cards: Option<PathBuf>,
    /// The receipt template, likewise (receipts.md, item 5).
    receipts: Option<PathBuf>,
    /// The template of the statement that a patron owes nothing, likewise (discharge.md,
    /// item 9).
    discharges: Option<PathBuf>,
    /// The catalog card template, likewise (catalog-card.md, item 18).
    catalog_card: Option<PathBuf>,
    /// The template of a gift's agreement, likewise (gifts.md, item 35).
    gift_agreement: Option<PathBuf>,
    /// The template of a gift's letter of thanks, likewise (gifts.md, item 35).
    gift_thanks: Option<PathBuf>,
    /// The librarian named under the catalog card (catalog-card.md, item 19).
    cataloguer: Option<String>,
    /// That librarian's registration in the Regional Council of Librarianship.
    cataloguer_registration: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Privacy {
    /// Days a returned loan or an ended hold keeps its patron; forever when absent
    /// (docs/specs/circulation/lgpd.md, item 12).
    reading_history_days: Option<u32>,
    /// Days after the enrolment expired before the patron is anonymized; never when absent.
    anonymize_expired_days: Option<u32>,
    /// The public page with the library's privacy policy
    /// (docs/specs/opac/privacy-policy-consent.md, item 1; Koha: `PrivacyPolicyURL`).
    policy_url: Option<String>,
    /// Days after which a person who is a donor and not a patron loses their data; never
    /// when absent (docs/specs/acquisitions/gifts.md, item 11).
    donor_days: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    /// Complete each word typed in the search box; on when absent (docs/specs/catalog/search.md,
    /// item 5a; Koha: `QueryAutoTruncate`).
    complete_words: Option<bool>,
    /// Find a record by its cancelled and wrong numbers too; off when absent
    /// (docs/specs/catalog/cancelled-numbers.md, item 5; Koha:
    /// `SearchCancelledAndInvalidISBNandISSN`).
    cancelled_numbers: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Acquisitions {
    /// Whether funds sum prices with tax; on when absent (docs/specs/acquisitions/budgets.md,
    /// item 19; Koha: `CalculateFundValuesIncludingTax`).
    fund_values_include_tax: Option<bool>,
    /// How unit prices and the tax of a line are rounded: `exact` (when absent) or
    /// `nearest_cent` (Koha: `OrderPriceRounding`).
    price_rounding: Option<elzevir_domain::acquisitions::totals::PriceRounding>,
    /// When the Items of a basket that names no moment are made: `ordering` (when
    /// absent), `receiving` or `cataloguing` (docs/specs/acquisitions/orders.md, item 3;
    /// Koha: `AcqCreateItem`).
    create_items: Option<elzevir_domain::acquisitions::basket::ItemsMade>,
    /// What receiving does to the not-for-loan number of the Items received: `available`
    /// (when absent), `unchanged` or a number (docs/specs/acquisitions/receiving.md, item
    /// 16; Koha: `AcqItemSetSubfieldsWhenReceived`).
    received_item_status: Option<elzevir_domain::acquisitions::receipt::ItemStatusChange>,
    /// What undoing a receipt does to the not-for-loan number of the Items kept:
    /// `unchanged` (when absent), `available` or a number (receiving.md, item 20; Koha:
    /// `AcqItemSetSubfieldsWhenReceiptIsCancelled`).
    undone_receipt_item_status: Option<elzevir_domain::acquisitions::receipt::ItemStatusChange>,
    /// Which fields and subfields of a MARC file's records give their lines and Items
    /// (docs/specs/acquisitions/orders.md, item 15; Koha: `MarcFieldsToOrder`,
    /// `MarcItemFieldsToOrder`).
    #[serde(default)]
    marc_order: elzevir_app::order_file::MarcOrderMapping,
    /// The sender of baskets' orders to vendors; `[notices.email] from` when absent
    /// (docs/specs/acquisitions/orders.md, item 8; Koha: `AcquisitionsDefaultEmailAddress`).
    orders_from: Option<String>,
    /// Where vendors' replies to orders go; nowhere else when absent (Koha:
    /// `AcquisitionsDefaultReplyTo`).
    orders_reply_to: Option<String>,
    /// Where the folders are that files of vendors come and go by; none when absent
    /// (docs/specs/acquisitions/edifact.md, item 78).
    edi_folder: Option<PathBuf>,
}

impl Acquisitions {
    /// What the file says for the choices the library may save instead
    /// (docs/specs/operations/policy-choices.md, item 129), or why an address of the orders in
    /// `path` is not one.
    fn choices(
        &self,
        path: &Path,
    ) -> Result<elzevir_domain::technical_policy::TechnicalFile, String> {
        sender_addresses(
            path,
            "acquisitions",
            ("orders_from", self.orders_from.as_deref()),
            ("orders_reply_to", self.orders_reply_to.as_deref()),
        )?;
        Ok(elzevir_domain::technical_policy::TechnicalFile {
            create_items: self.create_items,
            fund_values_include_tax: self.fund_values_include_tax,
            price_rounding: self.price_rounding,
            orders_from: self.orders_from.clone(),
            orders_reply_to: self.orders_reply_to.clone(),
            ..elzevir_domain::technical_policy::TechnicalFile::default()
        })
    }

    /// What receiving and undoing a receipt do to the Items' status, `available` and
    /// `unchanged` where absent.
    fn item_statuses(&self) -> elzevir_domain::acquisitions::receipt::ReceiptItemStatuses {
        let defaults = elzevir_domain::acquisitions::receipt::ReceiptItemStatuses::default();
        elzevir_domain::acquisitions::receipt::ReceiptItemStatuses {
            received: self.received_item_status.unwrap_or(defaults.received),
            undone: self.undone_receipt_item_status.unwrap_or(defaults.undone),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Serials {
    /// Whether the next expected issue takes the note of the issue received before it; on
    /// when absent (docs/specs/serials/receiving.md, item 20; Koha: `PreserveSerialNotes`).
    carry_notes: Option<bool>,
    /// Whether receiving an issue makes the issue before it loanable; off when absent
    /// (docs/specs/serials/receiving.md, item 23; Koha: `makePreviousSerialAvailable`).
    previous_issue_loanable: Option<bool>,
    /// Whether renewing a subscription adds a purchase suggestion for the library; off
    /// when absent (docs/specs/serials/renewal-and-expiry.md, item 10; Koha:
    /// `RenewSerialAddsSuggestion`).
    renewal_adds_suggestion: Option<bool>,
    /// Whether staff and patrons see routing lists; on when absent
    /// (docs/specs/serials/routing-lists.md, item 7; Koha: `RoutingSerials`).
    routing_lists: Option<bool>,
    /// Whether printing a routing slip places holds in the list's order; off when absent
    /// (docs/specs/serials/routing-lists.md, item 14; Koha: `RoutingListAddReserves`).
    routing_adds_holds: Option<bool>,
    /// The sender of claims to vendors; `[notices.email] from` when absent
    /// (docs/specs/serials/late-issues.md, item 18; Koha: `SerialsDefaultEmailAddress`).
    claims_from: Option<String>,
    /// Where vendors' replies to claims go; nowhere else when absent (Koha:
    /// `SerialsDefaultReplyTo`).
    claims_reply_to: Option<String>,
    /// How many latest issues the staff record shows, 1 to 100; 3 when absent
    /// (docs/specs/serials/history-and-alerts.md, item 5; Koha:
    /// `StaffSerialIssueDisplayCount`).
    staff_issue_count: Option<u8>,
}

impl Serials {
    /// What the file says for the choices about serials the library may save instead
    /// (docs/specs/operations/policy-choices.md, item 130), over what it says of the other
    /// technical services, or why a value in `path` is wrong. `opac` is
    /// `[opac] serial_issue_count`.
    fn choices(
        &self,
        path: &Path,
        opac: Option<u8>,
        technical: elzevir_domain::technical_policy::TechnicalFile,
    ) -> Result<elzevir_domain::technical_policy::TechnicalFile, String> {
        sender_addresses(
            path,
            "serials",
            ("claims_from", self.claims_from.as_deref()),
            ("claims_reply_to", self.claims_reply_to.as_deref()),
        )?;
        let count = |count: Option<u8>, name: &str| {
            count
                .map(|count| {
                    IssueCount::new(count).ok_or_else(|| {
                        format!("{}: {name} must be 1 to 100: {count}", path.display())
                    })
                })
                .transpose()
        };
        Ok(elzevir_domain::technical_policy::TechnicalFile {
            carry_notes: self.carry_notes,
            previous_issue_loanable: self.previous_issue_loanable,
            renewal_adds_suggestion: self.renewal_adds_suggestion,
            routing_lists: self.routing_lists,
            routing_adds_holds: self.routing_adds_holds,
            staff_issue_count: count(self.staff_issue_count, "serials: staff_issue_count")?,
            opac_issue_count: count(opac, "opac: serial_issue_count")?,
            claims_from: self.claims_from.clone(),
            claims_reply_to: self.claims_reply_to.clone(),
            ..technical
        })
    }
}

/// `[import]`'s retention, or which value is out of range.
fn import_retention(
    section: &crate::import_config::ImportSection,
    path: &Path,
) -> Result<crate::import_config::ImportRetention, String> {
    section
        .retention()
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Checks the sender `from` and the reply address `reply_to` of section `section`, each named
/// and typed, or says why one in `path` is not an e-mail address.
fn sender_addresses(
    path: &Path,
    section: &str,
    from: (&str, Option<&str>),
    reply_to: (&str, Option<&str>),
) -> Result<(), String> {
    for (name, value) in [from, reply_to] {
        if let Some(text) = value
            && text.parse::<Mailbox>().is_err()
        {
            return Err(format!(
                "{}: {section}: {name} is not an e-mail address: {text}",
                path.display()
            ));
        }
    }
    Ok(())
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    /// Whether and how an Item made without a barcode is numbered automatically; off when
    /// absent (docs/specs/catalog/automatic-barcodes.md, item 1; Koha: `autoBarcode`).
    auto_barcode: Option<elzevir_domain::barcode::AutoBarcode>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Library {
    /// The IANA name of its time zone, such as `America/Sao_Paulo`; the system's when
    /// absent (docs/specs/catalog/facets.md, item 16).
    time_zone: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct CallNumber {
    /// The library's author table (PHA, Cutter-Sanborn), relative to the data directory.
    author_table: Option<PathBuf>,
}

/// What the server says of the file itself.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FileState {
    /// Whether the data directory has the file.
    pub(crate) present: bool,
    /// Whether `[opac] address` is written and is no address, so no link can use it.
    pub(crate) opac_address_wrong: bool,
}

/// The configuration as the server uses it.
#[derive(Debug)]
pub(crate) struct Loaded {
    /// Inert profile from the same snapshot as the rest of the institution.
    pub(crate) ai: ai::Section,
    /// What the file says for each of its keys, fit to be shown.
    pub(crate) file_says: elzevir_app::file_keys::FileSays,
    /// What there is to say of the file itself.
    pub(crate) file: FileState,
    /// The author table, when one is configured.
    pub(crate) author_table: Option<Arc<AuthorTable>>,
    /// What reading the table found, to show at start.
    pub(crate) table_report: Option<(PathBuf, TableReport)>,
    /// The library's time zone.
    pub(crate) time_zone: TimeZone,
    /// Whether the file names that zone; otherwise it is the computer's.
    pub(crate) zone_chosen: bool,
    /// How long overdue Items are declared lost, when they are.
    pub(crate) long_overdue: Option<LongOverdueSettings>,
    /// The circulation choices the file sets, handed once to the store, which resolves
    /// them against Koha's defaults (docs/specs/operations/policy-choices.md, item 9).
    pub(crate) circulation: CirculationFile,
    /// Whether the search box completes each word.
    pub(crate) complete_words: bool,
    /// Whether the search box finds a record by its cancelled and wrong numbers
    /// (docs/specs/catalog/cancelled-numbers.md, item 5).
    pub(crate) cancelled_numbers: bool,
    /// What the file says of the technical services, where the library saved nothing.
    pub(crate) technical: elzevir_domain::technical_policy::TechnicalFile,
    /// What receiving and undoing a receipt do to the Items' status.
    /// Where the folders of vendors are (edifact.md, item 78).
    pub(crate) edi_folder: Option<PathBuf>,
    pub(crate) receipt_item_statuses: elzevir_domain::acquisitions::receipt::ReceiptItemStatuses,
    /// What a MARC file's records give their lines and Items.
    pub(crate) marc_order: elzevir_app::order_file::MarcOrderMapping,
    /// Whether an Item made without a barcode is numbered automatically.
    pub(crate) auto_barcode: elzevir_domain::barcode::AutoBarcode,
    /// How long history and expired patrons are kept.
    pub(crate) retention: elzevir_app::patrons::Retention,
    /// The address of the library's privacy policy.
    pub(crate) policy_url: Option<String>,
    /// The mail server, when notices go out by e-mail; `None` too while its password is
    /// missing.
    pub(crate) mail: Option<MailSettings>,
    /// The channels that are configured and wait for their secret.
    pub(crate) missing_secrets: Vec<MissingSecret>,
    /// The OPAC's public address, when patrons recover their password from it.
    pub(crate) password_reset: Option<String>,
    /// The OPAC's public address, when patrons share their lists by link
    /// (docs/specs/opac/lists.md, item 21).
    pub(crate) list_sharing: Option<String>,
    /// The `[opac]` values the library may save instead, handed once to the store
    /// (docs/specs/operations/policy-choices.md, item 36).
    pub(crate) opac: elzevir_domain::opac_policy::OpacFile,
    /// Self-registration's names, found in the store when the server starts
    /// (docs/specs/opac/patron-account.md, item 35).
    pub(crate) self_registration: Option<crate::opac_config::SelfRegistrationNames>,
    /// The country and area code mobile numbers are completed with.
    pub(crate) numbers: NumberDefaults,
    /// The channels to the phone, in the order a notice tries them.
    pub(crate) phone: Vec<Channel>,
    /// The hours of the day in which they send.
    pub(crate) phone_hours: PhoneHours,
    /// The library's own print templates.
    pub(crate) templates: elzevir_print::Templates,
    /// The librarian named under the catalog card, if any.
    pub(crate) cataloguer: Option<elzevir_app::citation::Cataloguer>,
    /// The servers of `[[draft_sources]]`, which enter the library's list once.
    pub(crate) draft_sources: Vec<ServerEntry>,
    /// The SIP2 server, when `[sip2]` is set.
    pub(crate) sip2: Option<crate::sip2_server::Sip2Settings>,
    /// The OAI-PMH repository, when `[oai]` turns it on.
    pub(crate) oai: Option<elzevir_app::oai::OaiSettings>,
    /// The SRU server, when `[sru]` turns it on.
    pub(crate) sru: Option<elzevir_app::sru::SruSettings>,
    /// The Z39.50 server, when `[z3950]` is set.
    pub(crate) z3950: Option<crate::z3950_server::Z3950Settings>,
    /// The outside sources of covers.
    pub(crate) covers: crate::covers_config::CoverSettings,
    /// The patron categories `[suggestions]` leaves out, with names still to find.
    pub(crate) suggestions: crate::suggestions_config::LeftOut,
    /// How long staged import batches are kept after their last activity.
    pub(crate) import_retention: crate::import_config::ImportRetention,
}

/// The OAI-PMH, SRU and Z39.50 servers of the public catalog, as `config` sets them.
type PublicServers = (
    Option<elzevir_app::oai::OaiSettings>,
    Option<elzevir_app::sru::SruSettings>,
    Option<crate::z3950_server::Z3950Settings>,
);

/// The servers `config` turns on, or what is wrong with them.
fn servers(config: &Config, path: &Path) -> Result<PublicServers, String> {
    let oai = config
        .oai
        .settings()
        .map_err(|e| format!("{}: oai: {e}", path.display()))?;
    let sru = config
        .sru
        .settings()
        .map_err(|e| format!("{}: sru: {e}", path.display()))?;
    let z3950 = config
        .z3950
        .as_ref()
        .map(crate::z3950_server::Z3950Section::settings)
        .transpose()
        .map_err(|e| format!("{}: z3950: {e}", path.display()))?;
    Ok((oai, sru, z3950))
}

// TOML's Display includes excerpts even for a rejected inline credential.
// Report the location and simple field names only, never source lines or values.
fn parse(text: &str, path: &Path) -> Result<Config, String> {
    toml::from_str(text).map_err(|error: toml::de::Error| {
        let fault = Fault::of(text, &error, |name| {
            crate::server_config::has_section(name).then_some(
                "the other elzevir.toml, the one that `elzevir init` creates and \
                 `elzevir serve --config` reads",
            )
        });
        format!("{} at line {}: {fault}", path.display(), fault.line)
    })
}

/// Whether this file, the one of the data directory, takes a section with this name.
pub(crate) fn has_section(name: &str) -> bool {
    match toml::from_str::<Config>(&format!("[{name}]\n")) {
        Ok(_) => true,
        Err(error) => !error.message().starts_with("unknown field"),
    }
}

impl Loaded {
    /// The values of the file that the library may save instead, for the store.
    pub(crate) fn choices(&self) -> crate::FileChoices {
        crate::FileChoices {
            circulation: self.circulation,
            opac: self.opac,
            technical: self.technical.clone(),
            time_zone: Some(self.time_zone.clone()),
        }
    }

    /// Whether the mail server is configured and its password is not on this computer.
    pub(crate) fn mail_lacks_password(&self) -> bool {
        self.missing_secrets.contains(&"notices.email.password_env")
    }

    /// The circulation policy the file gives, each value with its source, before anything
    /// the library saved; the server asks the store, which reads both.
    #[cfg(test)]
    pub(crate) const fn policy(&self) -> CirculationPolicy {
        CirculationPolicy::resolve(&self.circulation, &CirculationRow::EMPTY)
    }
}

/// Reads `data_dir/elzevir.toml` and what it points to; no file is no configuration.
pub(crate) fn load(data_dir: &Path) -> Result<Loaded, String> {
    let path = data_dir.join("elzevir.toml");
    let text = read_limited(&path, MAX_CONFIG)?;
    from_text(data_dir, &path, text.as_deref())
}

/// Checks `text` as the server would read it from `elzevir.toml`, for a configuration that
/// names no file (docs/specs/migration/koha-preferences.md, item 3).
pub(crate) fn check(text: &str) -> Result<(), String> {
    from_text(Path::new("."), Path::new("elzevir.toml"), Some(text)).map(drop)
}

/// The configuration `text` says, with the files it names read from `data_dir`.
pub(crate) fn from_text(
    data_dir: &Path,
    path: &Path,
    text: Option<&str>,
) -> Result<Loaded, String> {
    let config: Config = match text {
        None => Config::default(),
        Some(text) => parse(text, path)?,
    };
    let time_zone = match &config.library.time_zone {
        Some(name) => TimeZone::get(name)
            .map_err(|e| format!("{}: library.time_zone: {e}", path.display()))?,
        None => TimeZone::system(),
    };
    let long_overdue = (config.circulation.long_overdue.as_ref())
        .map(LongOverdue::settings)
        .transpose()
        .map_err(|e| format!("{}: circulation.long_overdue: {e}", path.display()))?;
    let retention = retention(&config, path)?;
    let policy_url = policy_url(&config.privacy)
        .map_err(|e| format!("{}: [privacy] policy_url: {e}", path.display()))?;
    let Channels {
        mail,
        numbers,
        phone,
        missing: missing_secrets,
    } = config.notices.settings(path)?;
    let phone_hours = config.notices.phone_hours(path)?;
    let (password_reset, self_registration, list_sharing) = config
        .opac
        .settings(config.notices.email.is_some())
        .map_err(|e| format!("{}: opac: {e}", path.display()))?;
    let (templates, cataloguer) = printing(data_dir, path, &config.printing)?;
    let draft_sources =
        draft_servers(&config.draft_sources).map_err(|e| format!("{}: {e}", path.display()))?;
    let sip2 = config
        .sip2
        .as_ref()
        .map(|sip2| sip2.settings(data_dir))
        .transpose()
        .map_err(|e| format!("{}: sip2: {e}", path.display()))?;
    let (oai, sru, z3950) = servers(&config, path)?;
    let covers = config
        .covers
        .settings()
        .map_err(|e| format!("{}: covers: {e}", path.display()))?;
    let suggestions =
        (config.suggestions.left_out()).map_err(|e| format!("{}: {e}", path.display()))?;
    let opac = (config.suggestions.choices(config.opac.choices()))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let (author_table, table_report) = (config.call_number.author_table.as_ref())
        .map(|table| author_table(&data_dir.join(table)))
        .transpose()?
        .unzip();
    Ok(Loaded {
        file_says: text.map(keys::said).unwrap_or_default(),
        file: FileState {
            present: text.is_some(),
            opac_address_wrong: config.opac.address_wrong(),
        },
        ai: ai::Section::new(config.ai, config.ai_profiles, config.ai_daily_limit)?,
        author_table,
        table_report,
        time_zone,
        zone_chosen: config.library.time_zone.is_some(),
        long_overdue,
        circulation: circulation_file(&config.circulation),
        complete_words: config.search.complete_words.unwrap_or(true),
        cancelled_numbers: config.search.cancelled_numbers.unwrap_or(false),
        technical: config.serials.choices(
            path,
            config.opac.serial_issue_count(),
            config.acquisitions.choices(path)?,
        )?,
        edi_folder: config.acquisitions.edi_folder.clone(),
        receipt_item_statuses: config.acquisitions.item_statuses(),
        marc_order: config.acquisitions.marc_order.clone(),
        auto_barcode: config.catalog.auto_barcode.unwrap_or_default(),
        retention,
        policy_url,
        mail,
        missing_secrets,
        password_reset,
        list_sharing,
        opac,
        self_registration,
        numbers,
        phone,
        phone_hours,
        templates,
        cataloguer,
        draft_sources,
        sip2,
        covers,
        suggestions,
        import_retention: import_retention(&config.import, path)?,
        oai,
        sru,
        z3950,
    })
}

/// The choices of `[circulation]` that a screen may change.
fn circulation_file(circulation: &Circulation) -> CirculationFile {
    CirculationFile {
        renewal_base: circulation.renewal_base,
        automatic_renewal_base: circulation.automatic_renewal_base,
        automatic_renewal_notices: circulation.automatic_renewal_notices,
        patrons_control_automatic_renewal: circulation.patrons_control_automatic_renewal,
        on_site_checkouts: circulation.on_site_checkouts,
        record_local_use: circulation.record_local_use,
        enrolment_renewal_base: circulation.enrolment_renewal_base,
        expire_waiting_holds: circulation.holds.expire_waiting,
        patrons_suspend_holds: circulation.holds.patrons_suspend,
    }
}

/// The address of the privacy policy, from `[privacy]`; an empty one is none.
fn policy_url(privacy: &Privacy) -> Result<Option<String>, String> {
    use elzevir_app::policy_answers::{MAX_POLICY_URL, is_policy_url};

    match privacy.policy_url.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(url) if is_policy_url(url) => Ok(Some(url.to_owned())),
        Some(_) => Err(format!(
            "the address must start with https:// or http:// and have at most \
             {MAX_POLICY_URL} characters"
        )),
    }
}

/// How long patrons' data is kept, from `[privacy]` and `[suggestions]`, or why a
/// period in `path` does not read.
fn retention(config: &Config, path: &Path) -> Result<elzevir_app::patrons::Retention, String> {
    // Zero reads as "never" to most people and would erase at once, for good (lgpd.md,
    // item 12a).
    let days = |key: &str, days: Option<u32>| match days {
        Some(0) => Err(format!(
            "{}: [privacy] {key} is at least 1: 0 would erase at once; to never erase, remove \
             the line",
            path.display()
        )),
        days => Ok(days),
    };
    let privacy = &config.privacy;
    Ok(elzevir_app::patrons::Retention {
        reading_history_days: days("reading_history_days", privacy.reading_history_days)?,
        anonymize_expired_days: days("anonymize_expired_days", privacy.anonymize_expired_days)?,
        donor_days: days("donor_days", privacy.donor_days)?,
        suggestions_days: config
            .suggestions
            .keep_days()
            .map_err(|e| format!("{}: {e}", path.display()))?,
        ..elzevir_app::patrons::Retention::default()
    })
}

/// The print templates `printing` names, read from `data_dir`, and the librarian named
/// under the catalog card (catalog-card.md, item 19).
fn printing(
    data_dir: &Path,
    path: &Path,
    printing: &Printing,
) -> Result<
    (
        elzevir_print::Templates,
        Option<elzevir_app::citation::Cataloguer>,
    ),
    String,
> {
    let cataloguer = elzevir_app::citation::Cataloguer::of(
        printing.cataloguer.as_deref(),
        printing.cataloguer_registration.as_deref(),
    )
    .map_err(|e| format!("{}: printing: {e}", path.display()))?;
    Ok((templates(data_dir, printing)?, cataloguer))
}

/// The templates of printed documents `printing` names, read from `data_dir`.
fn templates(data_dir: &Path, printing: &Printing) -> Result<elzevir_print::Templates, String> {
    Ok(elzevir_print::Templates {
        spine_labels: template(data_dir, printing.spine_labels.as_deref())?,
        patron_cards: template(data_dir, printing.patron_cards.as_deref())?,
        receipts: template(data_dir, printing.receipts.as_deref())?,
        discharges: template(data_dir, printing.discharges.as_deref())?,
        catalog_card: template(data_dir, printing.catalog_card.as_deref())?,
        gift_agreement: template(data_dir, printing.gift_agreement.as_deref())?,
        gift_thanks: template(data_dir, printing.gift_thanks.as_deref())?,
    })
}

/// The library's author table at `table_path`, and what reading it found.
fn author_table(table_path: &Path) -> Result<(Arc<AuthorTable>, (PathBuf, TableReport)), String> {
    let text = read_limited(table_path, MAX_TABLE)?
        .ok_or_else(|| format!("{}: the author table does not exist", table_path.display()))?;
    let (table, report) = AuthorTable::parse(&text).map_err(|e| {
        format!(
            "{}: {e} (at most {MAX_TABLE_LINES} lines)",
            table_path.display()
        )
    })?;
    Ok((Arc::new(table), (table_path.to_owned(), report)))
}

/// The text of a print template, relative to the data directory, when one is named
/// (etiquetas.md, item 5, and carteirinhas.md, item 4).
fn template(data_dir: &Path, file: Option<&Path>) -> Result<Option<String>, String> {
    let Some(file) = file else {
        return Ok(None);
    };
    let path = data_dir.join(file);
    read_limited(&path, MAX_CONFIG)?
        .map(Some)
        .ok_or_else(|| format!("{}: the template does not exist", path.display()))
}

/// The file as text, `None` when it does not exist.
fn read_limited(path: &Path, limit: u64) -> Result<Option<String>, String> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let mut text = String::new();
    file.take(limit + 1)
        .read_to_string(&mut text)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if u64::try_from(text.len()).unwrap_or(u64::MAX) > limit {
        return Err(format!("{}: larger than {limit} bytes", path.display()));
    }
    Ok(Some(text))
}

/// One line on what the table gave, and the lines to check against the book.
pub(crate) fn summary(path: &Path, report: &TableReport) -> String {
    let lines = |list: &[usize]| {
        list.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut out = format!(
        "elzevir: author table {}: {} entries from {} lines",
        path.display(),
        report.entries,
        report.lines
    );
    for (what, list) in [
        ("not understood", &report.not_understood),
        ("numbers out of order", &report.out_of_order),
        ("repeated", &report.repeated),
    ] {
        if !list.is_empty() {
            out.push_str("; ");
            out.push_str(what);
            out.push_str(" at lines ");
            out.push_str(&lines(list));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::notices::PhoneChannel;

    #[test]
    fn mobile_numbers_are_completed_with_the_librarys_codes() {
        let numbers = |text: &str| {
            from_text(Path::new("."), Path::new("elzevir.toml"), Some(text)).map(|l| l.numbers)
        };
        assert_eq!(numbers("").unwrap(), NumberDefaults::default());
        let ours = numbers("[notices]\ncountry = \"55\"\narea = \"44\"\n").unwrap();
        assert_eq!(ours.area, "44");
        for wrong in [
            "area = \"20\"",
            "area = \"4a\"",
            "country = \"\"",
            "country = \"1234\"",
        ] {
            let refused = numbers(&format!("[notices]\n{wrong}\n")).unwrap_err();
            assert!(refused.contains("notices:"), "{refused}");
        }
    }

    #[test]
    fn the_mail_server_is_read_and_its_password_comes_from_a_variable() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load(dir.path()).unwrap().mail.is_none());
        let config = dir.path().join("elzevir.toml");
        let write = |text: &str| std::fs::write(&config, text).unwrap();
        write(
            "[notices.email]\nfrom = \"Biblioteca <b@example.org>\"\nhost = \"smtp.example.org\"\n",
        );
        let mail = load(dir.path()).unwrap().mail.unwrap();
        assert_eq!((mail.port, mail.security), (587, Security::StartTls));
        assert!(mail.credentials.is_none());
        // `PATH` is always set; its value stands in for a password.
        write(
            "[notices.email]\nfrom = \"b@example.org\"\nhost = \"h\"\nsecurity = \"tls\"\n\
             user = \"u\"\npassword_env = \"PATH\"\n",
        );
        let mail = load(dir.path()).unwrap().mail.unwrap();
        assert_eq!((mail.port, mail.security), (465, Security::Tls));
        assert_eq!(mail.credentials.map(|(user, _)| user).as_deref(), Some("u"));
        for wrong in [
            "from = \"b@example.org\"\nhost = \"h\"\nsecurity = \"ssl\"\n",
            "from = \"nobody\"\nhost = \"h\"\n",
            "from = \"b@example.org\"\nhost = \"h\"\nuser = \"u\"\n",
            "from = \"nobody\"\nhost = \"h\"\nuser = \"u\"\npassword_env = \"ELZEVIR_NO_SUCH_VARIABLE_FOR_TESTS\"\n",
            "from = \"b@example.org\"\nhost = \"h\"\npassword = \"x\"\n",
        ] {
            write(&format!("[notices.email]\n{wrong}"));
            assert!(load(dir.path()).is_err(), "{wrong}");
        }
    }

    #[test]
    fn the_reply_and_the_return_addresses_stand_beside_the_mail_server() {
        let read = |text: &str| {
            from_text(Path::new("."), Path::new("elzevir.toml"), Some(text)).map(|l| l.mail)
        };
        let addresses = "[notices]\nemail_reply_to = \"Atendimento <atendimento@example.org>\"\n\
                         email_return_path = \"devolvidos@example.org\"\n\
                         overdue_report_to = \"avisos@example.org\"\n\
                         notice_copy_to = \"copias@example.org\"\n\
                         passed_on_report_to = \"reservas@example.org\"\n\
                         mistakes_to = \"cat@example.org, acervo@example.org\"\n";
        // The switch from Koha writes them before there is a mail server.
        assert!(read(addresses).unwrap().is_none());
        let server = "[notices.email]\nfrom = \"b@example.org\"\nhost = \"h\"\n";
        let mail = read(&format!("{addresses}{server}")).unwrap().unwrap();
        assert_eq!(
            mail.reply_to.unwrap().to_string(),
            "Atendimento <atendimento@example.org>"
        );
        assert_eq!(
            mail.return_path.unwrap().to_string(),
            "devolvidos@example.org"
        );
        assert_eq!(
            mail.overdue_report_to.unwrap().to_string(),
            "avisos@example.org"
        );
        assert_eq!(
            mail.notice_copy_to.unwrap().to_string(),
            "copias@example.org"
        );
        assert_eq!(
            mail.passed_on_report_to.unwrap().to_string(),
            "reservas@example.org"
        );
        assert_eq!(
            mail.mistakes_to.unwrap().to_string(),
            "cat@example.org, acervo@example.org"
        );
        let plain = read(server).unwrap().unwrap();
        assert!(plain.reply_to.is_none() && plain.return_path.is_none());
        assert!(plain.overdue_report_to.is_none() && plain.notice_copy_to.is_none());
        assert!(plain.passed_on_report_to.is_none() && plain.mistakes_to.is_none());
        for name in [
            "email_reply_to",
            "email_return_path",
            "overdue_report_to",
            "notice_copy_to",
            "passed_on_report_to",
            "mistakes_to",
        ] {
            let refused = read(&format!("[notices]\n{name} = \"nobody\"\n")).unwrap_err();
            assert!(refused.contains(&format!("notices: {name}")), "{refused}");
        }
    }

    #[test]
    fn notices_go_to_the_phone_from_8_to_20_unless_the_file_says() {
        let hours = |text: &str| {
            from_text(Path::new("."), Path::new("elzevir.toml"), Some(text)).map(|l| l.phone_hours)
        };
        assert_eq!(hours("").unwrap(), PhoneHours { from: 8, until: 20 });
        assert_eq!(
            hours("[notices]\nphone_from_hour = 9\n").unwrap(),
            PhoneHours { from: 9, until: 20 }
        );
        assert_eq!(
            hours("[notices]\nphone_from_hour = 0\nphone_until_hour = 24\n").unwrap(),
            PhoneHours { from: 0, until: 24 }
        );
        for wrong in [
            "phone_from_hour = -1",
            "phone_until_hour = 25",
            "phone_from_hour = 20",
            "phone_from_hour = 21\nphone_until_hour = 6",
        ] {
            let refused = hours(&format!("[notices]\n{wrong}\n"));
            assert!(refused.is_err(), "{wrong}");
        }
    }

    /// notices.md, item 18f: a library restored on another computer has the file and not the
    /// secrets, and starts.
    #[test]
    fn a_channel_without_its_secret_stops_alone() {
        const NONE: &str = "\"ELZEVIR_NO_SUCH_VARIABLE_FOR_TESTS\"";
        let load =
            |text: &str| from_text(Path::new("."), Path::new("elzevir.toml"), Some(text)).unwrap();
        let email = "[notices.email]\nfrom = \"b@example.org\"\nhost = \"h\"\nuser = \"u\"\npassword_env = ";
        let loaded = load(&format!(
            "[opac]\npassword_reset = true\naddress = \"https://b.example.org\"\n{email}{NONE}\n"
        ));
        assert_eq!(loaded.missing_secrets, ["notices.email.password_env"]);
        assert!(loaded.mail.is_none() && loaded.phone.is_empty());
        let phones = [
            ("telegram", String::new(), PhoneChannel::Telegram),
            (
                "whatsapp",
                "url = \"https://g\"\ninstance = \"b\"\n".to_owned(),
                PhoneChannel::WhatsApp,
            ),
            ("sms", "url = \"https://s\"\n".to_owned(), PhoneChannel::Sms),
        ];
        for (name, rest, channel) in phones {
            let loaded = load(&format!(
                "[notices.{name}]\n{rest}token_env = {NONE}\n{email}\"PATH\"\n"
            ));
            assert_eq!(
                loaded.missing_secrets,
                [format!("notices.{name}.token_env").as_str()]
            );
            // It stays in its place, so that what waits for it is not taken for lost, and the
            // e-mail goes on.
            assert!(
                matches!(loaded.phone.as_slice(), [Channel::Stopped(reach)] if reach.channel == channel)
            );
            assert!(loaded.mail.is_some(), "{name}");
            let whole = load(&format!("[notices.{name}]\n{rest}token_env = \"PATH\"\n"));
            assert!(whole.missing_secrets.is_empty());
            assert!(!matches!(whole.phone.as_slice(), [Channel::Stopped(_)]));
        }
    }

    #[test]
    fn the_channels_to_the_phone_are_read_in_order_with_their_tokens_from_variables() {
        let phone = |text: &str| {
            from_text(Path::new("."), Path::new("elzevir.toml"), Some(text)).map(|l| l.phone)
        };
        assert!(phone("").unwrap().is_empty());
        // `PATH` is always set; its value stands in for a token.
        let both = phone(
            "[notices.sms]\nurl = \"https://sms.example.org\"\ntoken_env = \"PATH\"\n\
             [notices.whatsapp]\nurl = \"http://localhost:8080\"\ninstance = \"b\"\n\
             token_env = \"PATH\"\n",
        )
        .unwrap();
        assert!(matches!(
            both.as_slice(),
            [
                Channel::WhatsApp {
                    gateway: Gateway::Evolution { .. },
                    ..
                },
                Channel::Sms { max_chars: 160, .. }
            ]
        ));
        let json = phone(
            "[notices.whatsapp]\nurl = \"https://gw.example.org\"\ngateway = \"json\"\n\
             token_env = \"PATH\"\n",
        )
        .unwrap();
        assert!(matches!(
            json.as_slice(),
            [Channel::WhatsApp {
                gateway: Gateway::Json,
                ..
            }]
        ));
        let all = phone(
            "[notices.whatsapp]\nurl = \"https://gw.example.org\"\ngateway = \"json\"\n\
             token_env = \"PATH\"\n[notices.telegram]\ntoken_env = \"PATH\"\n",
        )
        .unwrap();
        assert!(matches!(
            all.as_slice(),
            [Channel::Telegram { api, .. }, Channel::WhatsApp { .. }]
                if api == "https://api.telegram.org"
        ));
        for wrong in [
            "[notices.telegram]\napi = \"t\"\ntoken_env = \"PATH\"\n",
            "[notices.telegram]\napi = \"t\"\ntoken_env = \"ELZEVIR_NO_SUCH_VARIABLE_FOR_TESTS\"\n",
            "[notices.whatsapp]\nurl = \"https://g\"\ntoken_env = \"PATH\"\n",
            "[notices.whatsapp]\nurl = \"https://g\"\ngateway = \"json\"\ninstance = \"b\"\ntoken_env = \"PATH\"\n",
            "[notices.whatsapp]\nurl = \"https://g\"\ngateway = \"baileys\"\ntoken_env = \"PATH\"\n",
            "[notices.sms]\nurl = \"ftp://s\"\ntoken_env = \"PATH\"\n",
            "[notices.sms]\nurl = \"https://s\"\ntoken = \"x\"\n",
        ] {
            assert!(phone(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn the_table_is_read_relative_to_the_data_directory() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load(dir.path()).unwrap().author_table.is_none());
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[call_number]\nauthor_table = \"autores.txt\"\n",
        )
        .unwrap();
        assert!(load(dir.path()).unwrap_err().contains("does not exist"));
        std::fs::write(dir.path().join("autores.txt"), "Assi 848\nAb 12\nAc 11\n").unwrap();
        let loaded = load(dir.path()).unwrap();
        assert!(loaded.author_table.is_some());
        let (path, report) = loaded.table_report.unwrap();
        assert!(
            summary(&path, &report)
                .ends_with("3 entries from 3 lines; numbers out of order at lines 3")
        );
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[call_number]\nauthor_tabel = \"x\"\n",
        )
        .unwrap();
        assert!(load(dir.path()).unwrap_err().contains("unknown field"));
    }

    #[test]
    fn the_time_zone_is_named_or_the_systems() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()).unwrap().time_zone, TimeZone::system());
        let config = dir.path().join("elzevir.toml");
        std::fs::write(&config, "[library]\ntime_zone = \"America/Sao_Paulo\"\n").unwrap();
        let zone = load(dir.path()).unwrap().time_zone;
        assert_eq!(zone.iana_name(), Some("America/Sao_Paulo"));
        std::fs::write(&config, "[library]\ntime_zone = \"Mars/Olympus\"\n").unwrap();
        assert!(load(dir.path()).unwrap_err().contains("library.time_zone"));
    }

    #[test]
    fn retention_periods_are_off_unless_given() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            load(dir.path()).unwrap().retention,
            elzevir_app::patrons::Retention::default()
        );
        let config = dir.path().join("elzevir.toml");
        std::fs::write(
            &config,
            "[privacy]\nreading_history_days = 730\nanonymize_expired_days = 1095\n\
             donor_days = 1825\n",
        )
        .unwrap();
        let retention = load(dir.path()).unwrap().retention;
        assert_eq!(retention.reading_history_days, Some(730));
        assert_eq!(retention.anonymize_expired_days, Some(1095));
        assert_eq!(retention.donor_days, Some(1825));
        // Item 12a: zero is refused with the way out, and one day still counts.
        for key in [
            "reading_history_days",
            "anonymize_expired_days",
            "donor_days",
        ] {
            std::fs::write(&config, format!("[privacy]\n{key} = 0\n")).unwrap();
            let refused = load(dir.path()).unwrap_err();
            assert!(
                refused.contains(key) && refused.contains("remove the line"),
                "{refused}"
            );
            std::fs::write(&config, format!("[privacy]\n{key} = 1\n")).unwrap();
            load(dir.path()).unwrap();
        }
        std::fs::write(
            &config,
            "[privacy]\npolicy_url = \" https://biblioteca.example.org/privacidade \"\n",
        )
        .unwrap();
        assert_eq!(
            load(dir.path()).unwrap().policy_url.as_deref(),
            Some("https://biblioteca.example.org/privacidade")
        );
        std::fs::write(&config, "[privacy]\npolicy_url = \"javascript:alert(1)\"\n").unwrap();
        let refused = load(dir.path()).unwrap_err();
        assert!(refused.contains("[privacy] policy_url"), "{refused}");
        std::fs::write(&config, "[privacy]\nkeep_forever = true\n").unwrap();
        assert!(load(dir.path()).unwrap_err().contains("keep_forever"));
    }

    #[test]
    fn the_print_templates_are_read_from_the_data_directory() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            load(dir.path()).unwrap().templates,
            elzevir_print::Templates::default()
        );
        let config = dir.path().join("elzevir.toml");
        std::fs::write(
            &config,
            "[printing]\nspine_labels = \"etiquetas.typ\"\npatron_cards = \"cartoes.typ\"\n\
             receipts = \"recibo.typ\"\ngift_agreement = \"termo.typ\"\n\
             gift_thanks = \"carta.typ\"\ndischarges = \"nada-consta.typ\"\n",
        )
        .unwrap();
        assert!(load(dir.path()).unwrap_err().contains("does not exist"));
        std::fs::write(dir.path().join("etiquetas.typ"), "#let x = 1").unwrap();
        std::fs::write(dir.path().join("cartoes.typ"), "#let y = 2").unwrap();
        std::fs::write(dir.path().join("recibo.typ"), "#let z = 3").unwrap();
        std::fs::write(dir.path().join("termo.typ"), "#let u = 4").unwrap();
        std::fs::write(dir.path().join("carta.typ"), "#let v = 5").unwrap();
        std::fs::write(dir.path().join("nada-consta.typ"), "#let w = 6").unwrap();
        let templates = load(dir.path()).unwrap().templates;
        assert_eq!(templates.spine_labels.as_deref(), Some("#let x = 1"));
        assert_eq!(templates.patron_cards.as_deref(), Some("#let y = 2"));
        assert_eq!(templates.receipts.as_deref(), Some("#let z = 3"));
        assert_eq!(templates.gift_agreement.as_deref(), Some("#let u = 4"));
        assert_eq!(templates.gift_thanks.as_deref(), Some("#let v = 5"));
        assert_eq!(templates.discharges.as_deref(), Some("#let w = 6"));
    }

    #[test]
    fn the_cataloguer_of_the_catalog_card_is_read_from_printing() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()).unwrap().cataloguer, None);
        let config = dir.path().join("elzevir.toml");
        std::fs::write(
            &config,
            "[printing]\ncataloguer = \"Maria Fictícia\"\ncataloguer_registration = \"CRB-9/0000\"\n",
        )
        .unwrap();
        let cataloguer = load(dir.path()).unwrap().cataloguer.unwrap();
        assert_eq!(cataloguer.name(), "Maria Fictícia");
        assert_eq!(cataloguer.registration(), Some("CRB-9/0000"));
        std::fs::write(
            &config,
            "[printing]\ncataloguer_registration = \"CRB-9/0000\"\n",
        )
        .unwrap();
        assert!(
            load(dir.path())
                .unwrap_err()
                .contains("printing: cataloguer_registration needs cataloguer")
        );
        std::fs::write(&config, "[printing]\ncataloguer = \"\"\n").unwrap();
        assert!(
            load(dir.path())
                .unwrap_err()
                .contains("cataloguer is empty")
        );
    }

    #[test]
    fn waiting_holds_expire_only_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        assert!(
            !load(dir.path())
                .unwrap()
                .policy()
                .expire_waiting_holds()
                .value
        );
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[circulation.holds]\nexpire_waiting = true\n",
        )
        .unwrap();
        assert!(
            load(dir.path())
                .unwrap()
                .policy()
                .expire_waiting_holds()
                .value
        );
    }

    #[test]
    fn renewals_add_suggestions_only_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!technical(&dir).renewal_adds_suggestion().value);
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[serials]\nrenewal_adds_suggestion = true\n",
        )
        .unwrap();
        assert!(technical(&dir).renewal_adds_suggestion().value);
    }

    #[test]
    fn routing_lists_show_unless_turned_off_and_add_holds_only_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let routing = technical(&dir);
        assert!(routing.routing_lists().value && !routing.routing_adds_holds().value);
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[serials]\nrouting_lists = false\nrouting_adds_holds = true\n",
        )
        .unwrap();
        let routing = technical(&dir);
        assert!(!routing.routing_lists().value && routing.routing_adds_holds().value);
    }

    #[test]
    fn items_of_issues_are_numbered_and_made_loanable_only_when_asked() {
        use elzevir_domain::barcode::AutoBarcode;
        let dir = tempfile::tempdir().unwrap();
        let loaded = load(dir.path()).unwrap();
        assert_eq!(loaded.auto_barcode, AutoBarcode::Off);
        assert!(!technical(&dir).previous_issue_loanable().value);
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[catalog]\nauto_barcode = \"incremental\"\n\n[serials]\nprevious_issue_loanable = true\n",
        )
        .unwrap();
        let loaded = load(dir.path()).unwrap();
        assert_eq!(loaded.auto_barcode, AutoBarcode::Incremental);
        assert!(technical(&dir).previous_issue_loanable().value);
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[catalog]\nauto_barcode = \"branch_year_month\"\n",
        )
        .unwrap();
        assert_eq!(
            load(dir.path()).unwrap().auto_barcode,
            AutoBarcode::BranchYearMonth
        );
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[catalog]\nauto_barcode = \"hbyymmincr\"\n",
        )
        .unwrap();
        assert!(load(dir.path()).is_err());
    }

    #[test]
    fn the_search_box_completes_words_unless_turned_off() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load(dir.path()).unwrap().complete_words);
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[search]\ncomplete_words = false\ncancelled_numbers = true\n",
        )
        .unwrap();
        assert!(!load(dir.path()).unwrap().complete_words);
        assert!(load(dir.path()).unwrap().cancelled_numbers);
    }

    #[test]
    fn notes_carry_over_to_the_next_issue_unless_turned_off() {
        let dir = tempfile::tempdir().unwrap();
        assert!(technical(&dir).carry_notes().value);
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[serials]\ncarry_notes = false\n",
        )
        .unwrap();
        assert!(!technical(&dir).carry_notes().value);
    }

    #[test]
    fn the_counts_of_latest_issues_are_three_unless_set_from_one_to_a_hundred() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            technical(&dir).staff_issue_count().value,
            IssueCount::DEFAULT
        );
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[serials]\nstaff_issue_count = 10\n\n[opac]\nserial_issue_count = 1\n",
        )
        .unwrap();
        let counts = technical(&dir);
        assert_eq!(
            (
                counts.staff_issue_count().value.get(),
                counts.opac_issue_count().value.get()
            ),
            (10, 1)
        );
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[opac]\nserial_issue_count = 0\n",
        )
        .unwrap();
        let refused = load(dir.path()).unwrap_err();
        assert!(
            refused.contains("opac: serial_issue_count must be 1 to 100: 0"),
            "{refused}"
        );
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[serials]\nstaff_issue_count = 101\n",
        )
        .unwrap();
        let refused = load(dir.path()).unwrap_err();
        assert!(
            refused.contains("serials: staff_issue_count must be 1 to 100: 101"),
            "{refused}"
        );
    }

    #[test]
    fn claims_go_from_and_reply_to_their_own_addresses_when_set() {
        let dir = tempfile::tempdir().unwrap();
        assert!(technical(&dir).claims_from().value.is_empty());
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[serials]\nclaims_from = \"Periódicos <periodicos@example.org>\"\nclaims_reply_to = \"aquisicao@example.org\"\n",
        )
        .unwrap();
        let addresses = load(dir.path()).unwrap().technical;
        assert_eq!(
            addresses.claims_from.unwrap(),
            "Periódicos <periodicos@example.org>"
        );
        assert_eq!(addresses.claims_reply_to.unwrap(), "aquisicao@example.org");
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[serials]\nclaims_reply_to = \"no address\"\n",
        )
        .unwrap();
        let refused = load(dir.path()).unwrap_err();
        assert!(refused.contains("claims_reply_to"), "{refused}");
    }

    /// The policy of the technical services with nothing saved.
    fn technical(dir: &tempfile::TempDir) -> elzevir_domain::technical_policy::TechnicalPolicy {
        elzevir_domain::technical_policy::TechnicalPolicy::resolve(
            &load(dir.path()).unwrap().technical,
            &elzevir_domain::technical_policy::TechnicalRow::EMPTY,
        )
    }

    #[test]
    fn orders_go_from_and_reply_to_their_own_addresses_when_set() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            load(dir.path()).unwrap().technical,
            elzevir_domain::technical_policy::TechnicalFile::default()
        );
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[acquisitions]\norders_from = \"Compras <compras@example.org>\"\norders_reply_to = \"aquisicao@example.org\"\n",
        )
        .unwrap();
        let written = load(dir.path()).unwrap().technical;
        assert_eq!(
            written.orders_from.as_deref(),
            Some("Compras <compras@example.org>")
        );
        assert_eq!(
            written.orders_reply_to.as_deref(),
            Some("aquisicao@example.org")
        );
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[acquisitions]\norders_from = \"no address\"\n",
        )
        .unwrap();
        let refused = load(dir.path()).unwrap_err();
        assert!(
            refused.contains("acquisitions: orders_from is not an e-mail address"),
            "{refused}"
        );
    }

    #[test]
    fn acquisitions_sum_with_tax_and_round_nothing_unless_set() {
        use elzevir_domain::acquisitions::totals::{FundValues, PriceRounding};
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(technical(&dir).fund_values(), FundValues::default());
        let path = dir.path().join("elzevir.toml");
        std::fs::write(
            &path,
            "[acquisitions]\nfund_values_include_tax = false\nprice_rounding = \"nearest_cent\"\n",
        )
        .unwrap();
        assert_eq!(
            technical(&dir).fund_values(),
            FundValues {
                include_tax: false,
                rounding: PriceRounding::NearestCent,
            }
        );
        std::fs::write(&path, "[acquisitions]\nprice_rounding = \"cents\"\n").unwrap();
        assert!(load(dir.path()).is_err());
    }

    #[test]
    fn items_are_made_on_ordering_unless_set() {
        use elzevir_domain::acquisitions::basket::ItemsMade;
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(technical(&dir).create_items().value, ItemsMade::Ordering);
        let path = dir.path().join("elzevir.toml");
        std::fs::write(&path, "[acquisitions]\ncreate_items = \"cataloguing\"\n").unwrap();
        assert_eq!(technical(&dir).create_items().value, ItemsMade::Cataloguing);
        std::fs::write(&path, "[acquisitions]\ncreate_items = \"never\"\n").unwrap();
        assert!(load(dir.path()).is_err());
    }

    #[test]
    fn received_items_become_available_unless_set() {
        use elzevir_domain::acquisitions::receipt::{ItemStatusChange, ReceiptItemStatuses};
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            load(dir.path()).unwrap().receipt_item_statuses,
            ReceiptItemStatuses::default()
        );
        let path = dir.path().join("elzevir.toml");
        std::fs::write(
            &path,
            "[acquisitions]\nreceived_item_status = \"unchanged\"\nundone_receipt_item_status = -1\n",
        )
        .unwrap();
        assert_eq!(
            load(dir.path()).unwrap().receipt_item_statuses,
            ReceiptItemStatuses {
                received: ItemStatusChange::Unchanged,
                undone: ItemStatusChange::NotForLoan(-1),
            }
        );
        std::fs::write(&path, "[acquisitions]\nreceived_item_status = \"lent\"\n").unwrap();
        assert!(load(dir.path()).is_err());
    }

    #[test]
    fn marc_order_mappings_are_fields_and_subfields() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            load(dir.path()).unwrap().marc_order,
            elzevir_app::order_file::MarcOrderMapping::default()
        );
        let path = dir.path().join("elzevir.toml");
        std::fs::write(
            &path,
            "[acquisitions.marc_order]\nprice = \"947$a|947$c\"\n\
             [acquisitions.marc_order.items]\nhome_branch = \"975$a\"\n",
        )
        .unwrap();
        let mapping = load(dir.path()).unwrap().marc_order;
        assert_eq!(mapping.price.unwrap().to_string(), "947$a|947$c");
        assert_eq!(mapping.items.home_branch.unwrap().to_string(), "975$a");
        std::fs::write(&path, "[acquisitions.marc_order]\nprice = \"947\"\n").unwrap();
        assert!(load(dir.path()).is_err());
        std::fs::write(&path, "[acquisitions.marc_order]\nsort1 = \"947$s\"\n").unwrap();
        assert!(load(dir.path()).is_err());
    }

    #[test]
    fn a_renewal_starts_at_the_due_date_unless_set_to_now() {
        use elzevir_domain::circulation::RenewalBase;
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            load(dir.path()).unwrap().policy().renewal_base().value,
            RenewalBase::DueDate
        );
        let path = dir.path().join("elzevir.toml");
        std::fs::write(&path, "[circulation]\nrenewal_base = \"now\"\n").unwrap();
        assert_eq!(
            load(dir.path()).unwrap().policy().renewal_base().value,
            RenewalBase::Now
        );
        std::fs::write(&path, "[circulation]\nrenewal_base = \"today\"\n").unwrap();
        assert!(load(dir.path()).is_err());
    }

    #[test]
    fn enrolments_renew_from_today_unless_set() {
        use elzevir_domain::patron::EnrolmentRenewalBase;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.toml");
        assert_eq!(
            load(dir.path())
                .unwrap()
                .policy()
                .enrolment_renewal_base()
                .value,
            EnrolmentRenewalBase::Now
        );
        for (text, base) in [
            ("expiry", EnrolmentRenewalBase::Expiry),
            ("combination", EnrolmentRenewalBase::Combination),
        ] {
            let line = format!("[circulation]\nenrolment_renewal_base = \"{text}\"\n");
            std::fs::write(&path, line).unwrap();
            assert_eq!(
                load(dir.path())
                    .unwrap()
                    .policy()
                    .enrolment_renewal_base()
                    .value,
                base
            );
        }
        std::fs::write(
            &path,
            "[circulation]\nenrolment_renewal_base = \"dateexpiry\"\n",
        )
        .unwrap();
        assert!(load(dir.path()).is_err());
    }

    #[test]
    fn on_site_checkouts_are_off_unless_turned_on() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!load(dir.path()).unwrap().policy().on_site_checkouts().value);
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[circulation]\non_site_checkouts = true\n",
        )
        .unwrap();
        assert!(load(dir.path()).unwrap().policy().on_site_checkouts().value);
    }

    #[test]
    fn in_house_use_is_not_recorded_unless_turned_on() {
        use elzevir_domain::policy::Source;
        let dir = tempfile::tempdir().unwrap();
        let absent = load(dir.path()).unwrap().policy().record_local_use();
        assert!(!absent.value);
        assert_eq!(absent.source, Source::KohaDefault);
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[circulation]\nrecord_local_use = true\n",
        )
        .unwrap();
        // The value names the key it came from, for the refusals and the screen that explain.
        let set = load(dir.path()).unwrap().policy().record_local_use();
        assert!(set.value);
        assert_eq!(set.source, Source::File("[circulation] record_local_use"));
    }

    #[test]
    fn an_automatic_renewal_has_its_own_base() {
        use elzevir_domain::circulation::RenewalBase;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.toml");
        std::fs::write(&path, "[circulation]\nrenewal_base = \"now\"\n").unwrap();
        let loaded = load(dir.path()).unwrap();
        assert_eq!(
            loaded.policy().automatic_renewal_base().value,
            RenewalBase::DueDate
        );
        assert!(loaded.policy().automatic_renewal_notices().value);
        assert!(!loaded.policy().patrons_control_automatic_renewal().value);
        std::fs::write(
            &path,
            "[circulation]\nautomatic_renewal_base = \"now\"\nautomatic_renewal_notices = false\npatrons_control_automatic_renewal = true\n",
        )
        .unwrap();
        let loaded = load(dir.path()).unwrap();
        assert_eq!(
            loaded.policy().automatic_renewal_base().value,
            RenewalBase::Now
        );
        assert!(!loaded.policy().automatic_renewal_notices().value);
        assert!(loaded.policy().patrons_control_automatic_renewal().value);
        assert_eq!(loaded.policy().renewal_base().value, RenewalBase::DueDate);
    }

    #[test]
    fn patrons_suspend_their_holds_unless_turned_off() {
        let dir = tempfile::tempdir().unwrap();
        assert!(
            load(dir.path())
                .unwrap()
                .policy()
                .patrons_suspend_holds()
                .value
        );
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[circulation.holds]\npatrons_suspend = false\n",
        )
        .unwrap();
        assert!(
            !load(dir.path())
                .unwrap()
                .policy()
                .patrons_suspend_holds()
                .value
        );
    }

    #[test]
    fn koha_preferences_for_review_are_accepted_as_text() {
        // docs/specs/migration/koha-preferences.md, item 6.
        check("[koha_legacy]\nOPACUserCSS = \"a\"\n\"OAI-PMH:ConfFile\" = \"\"\n").unwrap();
        assert!(check("[koha_legacy]\nmaxoutstanding = 5\n").is_err());
        assert!(check("[koha_legado]\nx = \"1\"\n").is_err());
    }

    #[test]
    fn long_overdue_is_off_unless_its_days_are_given() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()).unwrap().long_overdue, None);
        let config = dir.path().join("elzevir.toml");
        std::fs::write(&config, "[circulation.long_overdue]\ndays = 60\n").unwrap();
        assert_eq!(
            load(dir.path()).unwrap().long_overdue,
            Some(LongOverdueSettings {
                days: 60,
                max_days: 366,
                lost_status: 1,
                charge: false,
                mark_returned: false,
                skip_lost_statuses: Vec::new(),
            })
        );
        std::fs::write(
            &config,
            "[circulation.long_overdue]\ndays = 60\nlost_status = 2\ncharge = true\n\
             skip_lost_statuses = [3, 4]\n",
        )
        .unwrap();
        let settings = load(dir.path()).unwrap().long_overdue.unwrap();
        assert_eq!((settings.lost_status, settings.charge), (2, true));
        assert_eq!(settings.skip_lost_statuses, [3, 4]);
        std::fs::write(
            &config,
            "[circulation.long_overdue]\ndays = 60\nlost_status = 0\n",
        )
        .unwrap();
        assert!(load(dir.path()).unwrap_err().contains("lost_status"));
        // Item 20a: a range nothing falls in, or that takes what fell due yesterday.
        let range = |text: &str| {
            std::fs::write(&config, format!("[circulation.long_overdue]\n{text}")).unwrap();
            load(dir.path()).map(|loaded| loaded.long_overdue.unwrap().days)
        };
        for refused in [
            "days = 0\n",
            "days = 366\n",
            "days = 400\n",
            "days = 60\nmax_days = 60\n",
        ] {
            let why = range(refused).unwrap_err();
            assert!(why.contains("remove the section"), "{refused}: {why}");
        }
        assert_eq!(range("days = 1\n"), Ok(1));
        assert_eq!(range("days = 365\n"), Ok(365));
        assert_eq!(range("days = 400\nmax_days = 730\n"), Ok(400));
        std::fs::write(&config, "[circulation.long_overdue]\nlost_status = 1\n").unwrap();
        assert!(load(dir.path()).unwrap_err().contains("days"));
    }

    #[test]
    fn authority_sources_are_kept_apart_from_draft_sources() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("elzevir.toml");
        std::fs::write(
            &config,
            "[[draft_sources]]\nname = \"Livros\"\nkind = \"sru\"\nurl = \"https://a\"\n\
             [[draft_sources]]\nname = \"Nomes\"\nkind = \"sru\"\nurl = \"https://b\"\n\
             records = \"authority\"\n\
             [draft_sources.fields]\npersonal_name = \"local.personalName\"\nany = \"cql.anywhere\"\n\
             [[draft_sources]]\nname = \"Assuntos\"\nkind = \"z3950\"\nhost = \"z\"\n\
             database = \"auth\"\nrecords = \"authority\"\n",
        )
        .unwrap();
        let loaded = load(dir.path()).unwrap();
        let kinds: Vec<_> = loaded
            .draft_sources
            .iter()
            .map(|server| (server.name.as_str(), server.records))
            .collect();
        assert_eq!(
            kinds,
            [
                ("Livros", ServerRecords::Bibliographic),
                ("Nomes", ServerRecords::Authority),
                ("Assuntos", ServerRecords::Authority),
            ]
        );
        let ServerAccess::Sru(authority) = &loaded.draft_sources[1].access else {
            panic!("{:?}", loaded.draft_sources);
        };
        assert_eq!(
            authority
                .fields
                .get(&DraftField::PersonalName)
                .map(String::as_str),
            Some("local.personalName")
        );
        for (wrong, says) in [
            (
                "[[draft_sources]]\nname = \"A\"\nkind = \"sru\"\nurl = \"https://a\"\n\
                 records = \"authority\"\n[draft_sources.fields]\nisbn = \"bath.isbn\"\n",
                "fields.isbn",
            ),
            (
                "[[draft_sources]]\nname = \"A\"\nkind = \"sru\"\nurl = \"https://a\"\n\
                 [draft_sources.fields]\npersonal_name = \"local.personalName\"\n",
                "fields.personal_name",
            ),
            (
                "[[draft_sources]]\nname = \"A\"\nkind = \"sru\"\nurl = \"https://a\"\n\
                 records = \"holdings\"\n",
                "records",
            ),
        ] {
            std::fs::write(&config, wrong).unwrap();
            let error = load(dir.path()).unwrap_err();
            assert!(error.contains(says), "{wrong}: {error}");
        }
    }

    #[test]
    fn z3950_sources_are_read_with_their_defaults() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("elzevir.toml"),
            "[[draft_sources]]\nname = \"Z\"\nkind = \"z3950\"\nhost = \" z.example.org \"\n\
             database = \"livros, periodicos\"\n\
             [[draft_sources]]\nname = \"V6\"\nkind = \"z3950\"\nhost = \"::1\"\nport = 2100\n\
             database = \"db\"\nencoding = \"marc-8\"\ntimeout_seconds = 3\n\
             [[draft_sources]]\nname = \"U\"\nkind = \"z3950\"\nhost = \"u.example.org\"\n\
             database = \"db\"\nsyntax = \"unimarc\"\nencoding = \"iso-5426\"\n\
             attributes = \"4=1\"\n[draft_sources.fields]\ntitle = \"1=4, 5=100\"\n",
        )
        .unwrap();
        let servers = load(dir.path()).unwrap().draft_sources;
        let read: Vec<_> = servers
            .iter()
            .map(|server| match &server.access {
                ServerAccess::Z3950(access) => (access.clone(), server.timeout_seconds),
                ServerAccess::Sru(other) => panic!("{other:?}"),
            })
            .collect();
        let access = |host: &str, port, databases: &[&str], syntax, charset| Z3950Access {
            host: host.to_owned(),
            port,
            databases: databases.iter().map(|name| (*name).to_owned()).collect(),
            syntax,
            charset,
            query: QuerySettings::default(),
        };
        let mut own = access(
            "u.example.org",
            210,
            &["db"],
            RecordSyntax::Unimarc,
            RecordCharset::Iso5426,
        );
        own.query = QuerySettings::read("4=1", [(DraftField::Title, "1=4 5=100")]).unwrap();
        let books = ["livros", "periodicos"];
        let marc21 = RecordSyntax::Usmarc;
        assert_eq!(
            read,
            [
                (
                    access("z.example.org", 210, &books, marc21, RecordCharset::Auto),
                    DEFAULT_TIMEOUT_SECONDS
                ),
                (
                    access("::1", 2100, &["db"], marc21, RecordCharset::Marc8),
                    3
                ),
                (own, DEFAULT_TIMEOUT_SECONDS),
            ]
        );
    }

    #[test]
    fn draft_sources_are_read_in_order_and_checked() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load(dir.path()).unwrap().draft_sources.is_empty());
        let config = dir.path().join("elzevir.toml");
        let write = |text: &str| std::fs::write(&config, text).unwrap();
        write(
            "[[draft_sources]]\nname = \"Exemplo\"\nkind = \"sru\"\n\
             url = \"https://sru.example.org/cat/\"\ntimeout_seconds = 5\n\
             [draft_sources.fields]\nisbn = \"bath.isbn\"\nany = \" \"\n\
             [[draft_sources]]\nname = \"Desligada\"\nkind = \"sru\"\n\
             url = \"http://off.example.org\"\nenabled = false\n\
             [[draft_sources]]\nname = \"Segunda\"\nkind = \"sru\"\n\
             url = \"http://dois.example.org/sru\"\nversion = \"2.0\"\n",
        );
        let servers = load(dir.path()).unwrap().draft_sources;
        let states: Vec<_> = servers
            .iter()
            .map(|server| (server.name.as_str(), server.state))
            .collect();
        assert_eq!(
            states,
            [
                ("Exemplo", ServerState::InUse),
                ("Desligada", ServerState::Listed),
                ("Segunda", ServerState::InUse),
            ]
        );
        let sru = |index: usize| match &servers[index].access {
            ServerAccess::Sru(access) => access,
            ServerAccess::Z3950(other) => panic!("{other:?}"),
        };
        assert_eq!(sru(0).url, "https://sru.example.org/cat");
        assert_eq!(servers[0].timeout_seconds, 5);
        assert_eq!(sru(0).record_schema, "marcxml");
        assert_eq!(
            sru(0).fields,
            std::collections::BTreeMap::from([(DraftField::Isbn, "bath.isbn".to_owned())])
        );
        assert_eq!(
            (sru(2).version, servers[2].timeout_seconds),
            (SruVersion::V2_0, DEFAULT_TIMEOUT_SECONDS)
        );
    }

    #[test]
    fn a_draft_source_that_cannot_be_asked_is_refused_by_its_key() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("elzevir.toml");
        let write = |text: &str| std::fs::write(&config, text).unwrap();
        let entry = |extra: &str| format!("[[draft_sources]]\nname = \"A\"\n{extra}");
        for (wrong, says) in [
            (entry("kind = \"wais\"\nurl = \"https://a\"\n"), "kind"),
            (entry("kind = \"z3950\"\nurl = \"https://a\"\n"), "url"),
            (entry("kind = \"z3950\"\ndatabase = \"a\"\n"), "host"),
            (
                entry("kind = \"z3950\"\nhost = \"z.example.org:210\"\ndatabase = \"a\"\n"),
                "host",
            ),
            (
                entry("kind = \"z3950\"\nhost = \"z3950://z.example.org\"\ndatabase = \"a\"\n"),
                "host",
            ),
            (
                entry("kind = \"z3950\"\nhost = \"z.example.org\"\ndatabase = \"a,\"\n"),
                "database",
            ),
            (
                entry("kind = \"z3950\"\nhost = \"z.example.org\"\n"),
                "database",
            ),
            (
                entry("kind = \"z3950\"\nhost = \"z\"\ndatabase = \"a\"\nport = 0\n"),
                "port",
            ),
            (
                entry("kind = \"z3950\"\nhost = \"z\"\ndatabase = \"a\"\nencoding = \"latin1\"\n"),
                "encoding",
            ),
            (
                entry("kind = \"z3950\"\nhost = \"z\"\ndatabase = \"a\"\nattributes = \"4\"\n"),
                "attributes",
            ),
            (entry("kind = \"sru\"\nurl = \"ftp://a\"\n"), "url"),
            (entry("kind = \"sru\"\nurl = \"https://a?x=1\"\n"), "url"),
            (
                entry("kind = \"sru\"\nurl = \"https://a\"\nversion = \"1.1\"\n"),
                "version",
            ),
            (
                entry("kind = \"sru\"\nurl = \"https://a\"\ntimeout_seconds = 61\n"),
                "timeout",
            ),
            (
                entry("kind = \"sru\"\nurl = \"https://a\"\nport = 80\n"),
                "port",
            ),
            (
                format!("{0}{0}", entry("kind = \"sru\"\nurl = \"https://a\"\n")),
                "repeated",
            ),
            (
                "[[draft_sources]]\nname = \" \"\nkind = \"sru\"\nurl = \"https://a\"\n".to_owned(),
                "name",
            ),
        ] {
            write(&wrong);
            let error = load(dir.path()).unwrap_err();
            assert!(error.contains(says), "{wrong}: {error}");
        }
    }

    #[test]
    fn a_record_syntax_takes_only_the_settings_that_fit_it() {
        let dir = tempfile::tempdir().unwrap();
        let entry = |extra: &str| format!("[[draft_sources]]\nname = \"A\"\n{extra}");
        for (wrong, says) in [
            (
                entry(
                    "kind = \"z3950\"\nhost = \"z\"\ndatabase = \"a\"\nencoding = \"iso-5426\"\n",
                ),
                "encoding",
            ),
            (
                entry(
                    "kind = \"z3950\"\nhost = \"z\"\ndatabase = \"a\"\nsyntax = \"unimarc\"\n\
                     encoding = \"marc-8\"\n",
                ),
                "encoding",
            ),
            (
                entry("kind = \"z3950\"\nhost = \"z\"\ndatabase = \"a\"\nsyntax = \"sutrs\"\n"),
                "syntax",
            ),
            (
                entry(
                    "kind = \"z3950\"\nhost = \"z\"\ndatabase = \"a\"\nsyntax = \"unimarc\"\n\
                     records = \"authority\"\n",
                ),
                "authority",
            ),
            (
                entry("kind = \"sru\"\nurl = \"https://a\"\nsyntax = \"unimarc\"\n"),
                "syntax",
            ),
        ] {
            std::fs::write(dir.path().join("elzevir.toml"), &wrong).unwrap();
            let error = load(dir.path()).unwrap_err();
            assert!(error.contains(says), "{wrong}: {error}");
        }
    }
}
