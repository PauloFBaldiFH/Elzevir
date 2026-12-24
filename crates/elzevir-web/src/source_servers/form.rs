// SPDX-License-Identifier: GPL-3.0-or-later
//! The fields of a server as typed, what they say, and why they may be refused
//! (docs/specs/catalog/copy-cataloging.md, items 6e and 6f).

use std::collections::BTreeMap;
use std::fmt;

use elzevir_app::drafts::DraftField;
use elzevir_app::server_test::MAX_WORD_CHARS;
use elzevir_app::source_servers::{
    Cells, DEFAULT_TIMEOUT_SECONDS, DEFAULT_Z3950_PORT, LineProblem, MAX_ADDRESS_CHARS,
    MAX_ATTRIBUTES, MAX_DATABASE_CHARS, MAX_LOGIN_CHARS, MAX_NAME_CHARS, MAX_TIMEOUT_SECONDS,
    PasswordState, QuerySettings, RecordCharset, RecordSyntax, ServerAccess, ServerEntry,
    ServerLogin, ServerPassword, ServerProblem, ServerRecords, ServerState, SourceServer,
    SruAccess, SruVersion, Z3950Access, usual_attributes,
};
use elzevir_web_templates::{I18n, ServerChoice, ServerForm, ServerIndex};
use serde::Deserialize;

/// The search fields a server may have an index or attributes for, in the order of the form.
const INDEXES: [DraftField; 11] = [
    DraftField::Any,
    DraftField::Isbn,
    DraftField::Issn,
    DraftField::Title,
    DraftField::Author,
    DraftField::Name,
    DraftField::PersonalName,
    DraftField::CorporateName,
    DraftField::MeetingName,
    DraftField::UniformTitle,
    DraftField::Subject,
];

/// The record schema of a new SRU server.
const DEFAULT_SCHEMA: &str = "marcxml";

/// The form as sent. Every field stays as typed until it is saved.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Typed {
    pub(super) csrf: String,
    /// A number, kept as text because a flattened form reads only texts.
    row_version: String,
    nome: String,
    pais: String,
    limite: String,
    tipo: String,
    protocolo: String,
    pub(super) em_uso: Option<String>,
    host: String,
    porta: String,
    bases: String,
    sintaxe: String,
    caracteres: String,
    /// The attributes of every term.
    atributos: String,
    url: String,
    versao: String,
    esquema: String,
    grupo: String,
    login: String,
    senha: Secret,
    /// The server takes no password; the one kept goes.
    sem_senha: Option<String>,
    /// The server may be on the library's own network.
    rede: Option<String>,
    /// The button pressed, when it is **Test**: of the form, or `guardado` for what the list keeps.
    pub(super) testar: String,
    /// The word a test looks for.
    pub(super) palavra: String,
    /// The search indexes and the attributes of each field, by the name of their field in the form.
    #[serde(flatten)]
    others: BTreeMap<String, String>,
    /// The field a refusal is about.
    #[serde(skip)]
    refused: Option<String>,
}

/// What was typed as the password: it goes neither to a page nor to a log.
#[derive(Default, Deserialize)]
#[serde(transparent)]
struct Secret(String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(redacted)")
    }
}

/// Why what was typed is not saved.
pub(super) enum Problem {
    /// The time limit is not a number of the range.
    Timeout,
    /// The port is not a number of the range.
    Port,
    /// A choice no page offers.
    Choice,
    /// The entry breaks a rule of the list.
    Entry(ServerProblem),
    /// The word of the test is too long.
    Word,
    /// No server can have this password.
    Password,
    /// The password kept is for another address.
    OtherAddress,
    /// Another server of this protocol has the name.
    Taken(&'static str),
}

/// The name of the form's field for the index of `field`.
fn index_field(field: DraftField) -> String {
    format!("indice_{}", field.name())
}

/// The name of the form's field for the attributes of `field`, or of every term.
fn attributes_field(field: Option<DraftField>) -> String {
    field.map_or_else(
        || "atributos".to_owned(),
        |field| format!("atributos_{}", field.name()),
    )
}

const fn protocol_label(kind: &str) -> &'static str {
    match kind.as_bytes() {
        b"sru" => "SRU",
        _ => "Z39.50",
    }
}

/// The record syntax as catalogers know it.
pub(super) fn syntax_label(syntax: &str) -> &'static str {
    if syntax == RecordSyntax::Unimarc.as_str() {
        "UNIMARC"
    } else {
        "MARC 21"
    }
}

/// The character set, by its own name or "as the record says".
pub(super) fn charset_label(t: &I18n, charset: &str) -> String {
    if charset == RecordCharset::Auto.as_str() {
        t.get("sources-charset-auto")
    } else {
        charset.to_uppercase().replace("ISO-", "ISO ")
    }
}

impl Typed {
    /// The form of a new server.
    pub(super) fn blank(records: ServerRecords) -> Self {
        Self {
            limite: DEFAULT_TIMEOUT_SECONDS.to_string(),
            tipo: records.as_str().to_owned(),
            protocolo: "z3950".to_owned(),
            em_uso: Some("1".to_owned()),
            porta: DEFAULT_Z3950_PORT.to_string(),
            esquema: DEFAULT_SCHEMA.to_owned(),
            ..Self::default()
        }
    }

    /// The form of a server of the list.
    pub(super) fn of(server: &SourceServer) -> Self {
        let entry = &server.entry;
        let mut typed = Self {
            row_version: server.row_version.to_string(),
            nome: entry.name.clone(),
            pais: entry.country.clone().unwrap_or_default(),
            limite: entry.timeout_seconds.to_string(),
            protocolo: entry.access.kind().to_owned(),
            grupo: entry.login.group.clone(),
            login: entry.login.name.clone(),
            rede: entry.own_network.then(|| "1".to_owned()),
            ..Self::blank(entry.records)
        };
        match &entry.access {
            ServerAccess::Sru(sru) => {
                typed.url.clone_from(&sru.url);
                sru.version.as_str().clone_into(&mut typed.versao);
                typed.esquema.clone_from(&sru.record_schema);
                typed.others = sru
                    .fields
                    .iter()
                    .map(|(field, index)| (index_field(*field), index.clone()))
                    .collect();
            }
            ServerAccess::Z3950(z3950) => {
                typed.host.clone_from(&z3950.host);
                typed.porta = z3950.port.to_string();
                typed.bases = z3950.databases.join(", ");
                z3950.syntax.as_str().clone_into(&mut typed.sintaxe);
                z3950.charset.as_str().clone_into(&mut typed.caracteres);
                typed.atributos = z3950.query.every.to_string();
                typed.others = z3950
                    .query
                    .fields
                    .iter()
                    .map(|(field, own)| (attributes_field(Some(*field)), own.to_string()))
                    .collect();
            }
        }
        typed
    }

    /// The fields of a server of a file, for the words of its problem.
    pub(super) fn of_cells(cells: &Cells) -> Self {
        let value = |key: &str| cells.get(key).cloned().unwrap_or_default();
        Self {
            nome: value("name"),
            pais: value("country"),
            limite: value("timeout_seconds"),
            tipo: value("records"),
            protocolo: value("kind"),
            host: value("host"),
            porta: value("port"),
            bases: value("database"),
            sintaxe: value("syntax"),
            caracteres: value("encoding"),
            atributos: value("attributes"),
            url: value("url"),
            versao: value("version"),
            esquema: value("record_schema"),
            grupo: value("group"),
            login: value("login"),
            others: cells.clone(),
            ..Self::default()
        }
    }

    /// Why a server of a file cannot enter (item 7b).
    pub(super) fn imported(&self, t: &I18n, problem: &LineProblem) -> String {
        // Each opens the cell, where the form writes them after a colon.
        let own = |problem| sentence(&self.refusal(t, &problem).1);
        match problem {
            LineProblem::Timeout => own(Problem::Timeout),
            LineProblem::Port => own(Problem::Port),
            LineProblem::Entry(problem) => own(Problem::Entry(problem.clone())),
            LineProblem::Choice("kind") if self.protocolo.is_empty() => {
                t.get("sources-import-no-kind")
            }
            LineProblem::Choice(key) => {
                let value = match *key {
                    "kind" => &self.protocolo,
                    "records" => &self.tipo,
                    "version" => &self.versao,
                    "syntax" => &self.sintaxe,
                    "encoding" => &self.caracteres,
                    other => self.others.get(other).map_or("", String::as_str),
                };
                let takes = match *key {
                    "kind" => "z3950, sru",
                    "records" => "bibliographic, authority",
                    "version" => "1.2, 2.0",
                    "syntax" => "usmarc, unimarc",
                    "encoding" => "auto, utf-8, marc-8, iso-5426",
                    _ => "true, false",
                };
                t.get_texts(
                    "sources-import-choice",
                    &[("field", key), ("value", value.trim()), ("takes", takes)],
                )
            }
            LineProblem::OtherProtocol(key) => t.get_texts(
                "sources-import-other-protocol",
                &[
                    ("field", key),
                    ("protocol", protocol_label(self.protocolo.trim())),
                ],
            ),
            LineProblem::Koha(why) => t.get(super::transfer::left_out_key(*why)),
        }
    }

    /// The version the edit started from; zero, which no server has, when it says none.
    pub(super) fn version(&self) -> i64 {
        self.row_version.parse().unwrap_or_default()
    }

    /// The state the server has: the one of the list, or the one the form of a new server
    /// asks for.
    fn state(&self, stored: Option<&SourceServer>) -> ServerState {
        match stored {
            Some(server) => server.entry.state,
            None if self.em_uso.is_some() => ServerState::InUse,
            None => ServerState::Listed,
        }
    }

    /// The password just typed.
    pub(super) fn password(&self) -> Option<ServerPassword> {
        ServerPassword::new(&self.senha.0)
    }

    /// Where the password stands after this form: a blank field keeps the one kept.
    fn password_state(&self, stored: Option<&SourceServer>) -> Result<PasswordState, Problem> {
        if !self.senha.0.is_empty() {
            // It is needed until its file is written.
            return self
                .password()
                .map(|_| PasswordState::Needed)
                .ok_or(Problem::Password);
        }
        Ok(match stored {
            Some(server) if self.sem_senha.is_none() => server.entry.login.password.clone(),
            _ => PasswordState::None,
        })
    }

    /// The same fields over the version kept now (item 6g).
    pub(super) fn over(self, server: &SourceServer) -> Self {
        Self {
            row_version: server.row_version.to_string(),
            ..self
        }
    }

    /// The same form, with the address a server moved to.
    pub(super) fn move_to(&mut self, address: &str) {
        address.clone_into(&mut self.url);
    }

    /// The kind of records chosen.
    pub(super) fn records(&self) -> Option<ServerRecords> {
        ServerRecords::from_name(&self.tipo)
    }

    /// What was typed, as an entry: only the fields of the protocol and of the kind of
    /// records chosen, since the page hides the others.
    pub(super) fn entry(&self, stored: Option<&SourceServer>) -> Result<ServerEntry, Problem> {
        let records = self.records().ok_or(Problem::Choice)?;
        let timeout_seconds = self.limite.trim().parse().map_err(|_| Problem::Timeout)?;
        let access = self.access(records)?;
        let country = self.pais.trim();
        let entry = ServerEntry {
            name: self.nome.clone(),
            records,
            timeout_seconds,
            country: (!country.is_empty()).then(|| country.to_owned()),
            state: self.state(stored),
            login: ServerLogin {
                group: match access {
                    ServerAccess::Z3950(_) => self.grupo.clone(),
                    ServerAccess::Sru(_) => String::new(),
                },
                name: self.login.clone(),
                password: self.password_state(stored)?,
            },
            own_network: self.rede.is_some(),
            access,
        }
        .checked()
        .map_err(Problem::Entry)?;
        // The password kept goes only to the address it was typed for.
        let moved = stored
            .is_some_and(|server| server.entry.password_address() != entry.password_address());
        if moved && matches!(entry.login.password, PasswordState::Kept(_)) {
            return Err(Problem::OtherAddress);
        }
        Ok(entry)
    }

    /// The protocol chosen, with its fields.
    fn access(&self, records: ServerRecords) -> Result<ServerAccess, Problem> {
        Ok(match self.protocolo.as_str() {
            "sru" => ServerAccess::Sru(SruAccess {
                url: self.url.clone(),
                version: chosen(&self.versao, SruVersion::from_name)?,
                record_schema: self.esquema.clone(),
                fields: self
                    .of_fields(records, index_field)
                    .map(|(field, index)| (field, index.to_owned()))
                    .collect(),
            }),
            "z3950" => ServerAccess::Z3950(Z3950Access {
                host: self.host.clone(),
                port: self.porta.trim().parse().map_err(|_| Problem::Port)?,
                databases: self.bases.split(',').map(str::to_owned).collect(),
                syntax: chosen(&self.sintaxe, RecordSyntax::from_name)?,
                charset: chosen(&self.caracteres, RecordCharset::from_name)?,
                query: QuerySettings::read(
                    &self.atributos,
                    self.of_fields(records, |field| attributes_field(Some(field))),
                )
                .map_err(Problem::Entry)?,
            }),
            _ => return Err(Problem::Choice),
        })
    }

    /// What was typed for each search field of `records`, by the name `named` gives it.
    fn of_fields(
        &self,
        records: ServerRecords,
        named: fn(DraftField) -> String,
    ) -> impl Iterator<Item = (DraftField, &str)> {
        let authority = records == ServerRecords::Authority;
        INDEXES
            .into_iter()
            .filter(move |field| *field == DraftField::Any || field.is_authority() == authority)
            .filter_map(move |field| Some((field, self.others.get(&named(field))?.as_str())))
    }

    /// The words of a refusal: the value, the rule and what to do; it also marks the field.
    pub(super) fn refuse(&mut self, t: &I18n, problem: &Problem) -> String {
        let (field, text) = self.refusal(t, problem);
        self.refused = Some(field);
        text
    }

    fn refusal(&self, t: &I18n, problem: &Problem) -> (String, String) {
        let most = |most: usize| u64::try_from(most).unwrap_or(u64::MAX);
        let limit = |field: &str, key: &str, limit: usize| {
            (
                field.to_owned(),
                t.get_numbers(key, &[("limit", most(limit))]),
            )
        };
        let given = |field: &str, key: &str, value: &str| {
            (field.to_owned(), t.get_with(key, "value", value.trim()))
        };
        match problem {
            Problem::Timeout | Problem::Entry(ServerProblem::Timeout(_)) => (
                "limite".to_owned(),
                t.get_texts(
                    "sources-error-timeout",
                    &[
                        ("value", self.limite.trim()),
                        ("limit", &MAX_TIMEOUT_SECONDS.to_string()),
                    ],
                ),
            ),
            Problem::Port | Problem::Entry(ServerProblem::Port) => {
                given("porta", "sources-error-port", &self.porta)
            }
            Problem::Choice => ("tipo".to_owned(), t.get("sources-error-choice")),
            Problem::Word => limit("palavra", "sources-error-word", MAX_WORD_CHARS),
            Problem::Password => limit("senha", "sources-error-password", MAX_LOGIN_CHARS),
            Problem::OtherAddress => ("senha".to_owned(), t.get("sources-error-password-address")),
            Problem::Taken(kind) => (
                "nome".to_owned(),
                t.get_texts(
                    "sources-error-taken",
                    &[
                        ("name", self.nome.trim()),
                        ("protocol", protocol_label(kind)),
                    ],
                ),
            ),
            Problem::Entry(problem) => match problem {
                ServerProblem::Name => limit("nome", "sources-error-name", MAX_NAME_CHARS),
                ServerProblem::Country(_) => given("pais", "sources-error-country", &self.pais),
                ServerProblem::Url(_) => given("url", "sources-error-url", &self.url),
                ServerProblem::LoginInUrl => ("url".to_owned(), t.get("sources-error-url-login")),
                ServerProblem::Schema => {
                    limit("esquema", "sources-error-schema", MAX_ADDRESS_CHARS)
                }
                ServerProblem::LongIndex(field) | ServerProblem::Field { field, .. } => limit(
                    &index_field(*field),
                    "sources-error-index",
                    MAX_ADDRESS_CHARS,
                ),
                ServerProblem::Attributes { field, written } => (
                    attributes_field(*field),
                    t.get_texts(
                        "sources-error-attributes",
                        &[("value", written), ("limit", &MAX_ATTRIBUTES.to_string())],
                    ),
                ),
                ServerProblem::NoUse(field) => (
                    attributes_field(Some(*field)),
                    t.get("sources-error-attributes-use"),
                ),
                ServerProblem::Group => limit("grupo", "sources-error-group", MAX_LOGIN_CHARS),
                ServerProblem::Login => limit("login", "sources-error-login", MAX_LOGIN_CHARS),
                ServerProblem::Host(_) => given("host", "sources-error-host", &self.host),
                ServerProblem::Database => {
                    limit("bases", "sources-error-databases", MAX_DATABASE_CHARS)
                }
                ServerProblem::AuthoritySyntax => (
                    "sintaxe".to_owned(),
                    t.get("sources-error-authority-syntax"),
                ),
                ServerProblem::Charset { syntax, charset } => (
                    "caracteres".to_owned(),
                    t.get_texts(
                        "sources-error-charset",
                        &[
                            ("charset", &charset_label(t, charset.as_str())),
                            ("format", syntax_label(syntax.as_str())),
                        ],
                    ),
                ),
                // Both have their own words above.
                ServerProblem::Timeout(_) | ServerProblem::Port => {
                    ("tipo".to_owned(), t.get("sources-error-choice"))
                }
            },
        }
    }

    /// What was typed for each search field, by the name `named` gives it, and what holds
    /// when it is left blank.
    fn search_fields(
        &self,
        t: &I18n,
        named: fn(DraftField) -> String,
        usual: fn(DraftField) -> String,
    ) -> Vec<ServerIndex> {
        INDEXES
            .into_iter()
            .map(|field| {
                let name = named(field);
                ServerIndex {
                    label: t.get(&format!("sources-index-{}", field.name().replace('_', "-"))),
                    value: self.others.get(&name).cloned().unwrap_or_default(),
                    name,
                    usual: usual(field),
                    records: match field {
                        DraftField::Any => "both",
                        field if field.is_authority() => "authority",
                        _ => "bibliographic",
                    },
                }
            })
            .collect()
    }

    /// The form as the page draws it.
    pub(super) fn form(&self, t: &I18n, stored: Option<&SourceServer>) -> ServerForm {
        let choice = |value: &str, label: String, typed: &str| ServerChoice {
            value: value.to_owned(),
            label,
            chosen: value == typed,
        };
        ServerForm {
            action: stored.map_or_else(
                || format!("{}/novo", super::LIST),
                |server| super::page_of(server.id),
            ),
            row_version: stored.map(|_| self.version()),
            name: self.nome.clone(),
            records: ["bibliographic", "authority"]
                .into_iter()
                .map(|kind| choice(kind, t.get(&format!("sources-records-{kind}")), &self.tipo))
                .collect(),
            protocols: ["z3950", "sru"]
                .into_iter()
                .map(|kind| choice(kind, protocol_label(kind).to_owned(), &self.protocolo))
                .collect(),
            host: self.host.clone(),
            port: self.porta.clone(),
            databases: self.bases.clone(),
            syntaxes: [RecordSyntax::Usmarc, RecordSyntax::Unimarc]
                .into_iter()
                .map(RecordSyntax::as_str)
                .map(|value| choice(value, syntax_label(value).to_owned(), &self.sintaxe))
                .collect(),
            charsets: [
                RecordCharset::Auto,
                RecordCharset::Utf8,
                RecordCharset::Marc8,
                RecordCharset::Iso5426,
            ]
            .into_iter()
            .map(RecordCharset::as_str)
            .map(|value| choice(value, charset_label(t, value), &self.caracteres))
            .collect(),
            url: self.url.clone(),
            versions: [SruVersion::V1_2, SruVersion::V2_0]
                .into_iter()
                .map(SruVersion::as_str)
                .map(|value| choice(value, value.to_owned(), &self.versao))
                .collect(),
            schema: self.esquema.clone(),
            indexes: self.search_fields(t, index_field, |_| String::new()),
            attributes: self.atributos.clone(),
            field_attributes: self.search_fields(
                t,
                |field| attributes_field(Some(field)),
                |field| attributes_text(usual_attributes(field)),
            ),
            timeout: self.limite.clone(),
            country: self.pais.clone(),
            group: self.grupo.clone(),
            login: self.login.clone(),
            password: stored
                .map(|server| &server.entry.login.password)
                .and_then(|password| match password {
                    PasswordState::None => None,
                    PasswordState::Needed => Some("sources-password-needed"),
                    PasswordState::Kept(_) => Some("sources-password-kept"),
                })
                .map(|key| t.get(key)),
            password_again: !self.senha.0.is_empty(),
            no_password: self.sem_senha.is_some(),
            own_network: self.rede.is_some(),
            word: self.palavra.clone(),
            in_use: self.em_uso.is_some(),
            refused: self.refused.clone(),
        }
    }
}

/// Attributes as the form reads them.
fn attributes_text(attributes: &[(u8, u16)]) -> String {
    let words: Vec<String> = attributes
        .iter()
        .map(|(kind, value)| format!("{kind}={value}"))
        .collect();
    words.join(" ")
}

/// `text` starting with a capital letter.
fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The value of a select; empty, as a script may send, is its first choice.
fn chosen<T: Default>(value: &str, read: fn(&str) -> Option<T>) -> Result<T, Problem> {
    if value.is_empty() {
        return Ok(T::default());
    }
    read(value).ok_or(Problem::Choice)
}
