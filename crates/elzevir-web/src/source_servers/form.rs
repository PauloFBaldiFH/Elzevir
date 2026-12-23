// SPDX-License-Identifier: GPL-3.0-or-later
//! The fields of a server as typed, what they say, and why they may be refused
//! (docs/specs/catalog/copy-cataloging.md, items 6e and 6f).

use std::collections::BTreeMap;

use elzevir_app::drafts::DraftField;
use elzevir_app::server_test::MAX_WORD_CHARS;
use elzevir_app::source_servers::{
    Cells, DEFAULT_TIMEOUT_SECONDS, DEFAULT_Z3950_PORT, LineProblem, MAX_ADDRESS_CHARS,
    MAX_ATTRIBUTES, MAX_DATABASE_CHARS, MAX_NAME_CHARS, MAX_TIMEOUT_SECONDS, QuerySettings,
    RecordCharset, RecordSyntax, ServerAccess, ServerEntry, ServerProblem, ServerRecords,
    ServerState, SourceServer, SruAccess, SruVersion, Z3950Access, usual_attributes,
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
                    _ => &self.caracteres,
                };
                let takes = match *key {
                    "kind" => "z3950, sru",
                    "records" => "bibliographic, authority",
                    "version" => "1.2, 2.0",
                    "syntax" => "usmarc, unimarc",
                    _ => "auto, utf-8, marc-8, iso-5426",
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
    pub(super) fn state(&self, stored: Option<&SourceServer>) -> ServerState {
        match stored {
            Some(server) => server.entry.state,
            None if self.em_uso.is_some() => ServerState::InUse,
            None => ServerState::Listed,
        }
    }

    /// The same fields over the version kept now (item 6g).
    pub(super) fn over(self, server: &SourceServer) -> Self {
        Self {
            row_version: server.row_version.to_string(),
            ..self
        }
    }

    /// The kind of records chosen.
    pub(super) fn records(&self) -> Option<ServerRecords> {
        ServerRecords::from_name(&self.tipo)
    }

    /// What was typed, as an entry: only the fields of the protocol and of the kind of
    /// records chosen, since the page hides the others.
    pub(super) fn entry(&self, state: ServerState) -> Result<ServerEntry, Problem> {
        let records = self.records().ok_or(Problem::Choice)?;
        let timeout_seconds = self.limite.trim().parse().map_err(|_| Problem::Timeout)?;
        let access = match self.protocolo.as_str() {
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
        };
        let country = self.pais.trim();
        ServerEntry {
            name: self.nome.clone(),
            records,
            access,
            timeout_seconds,
            country: (!country.is_empty()).then(|| country.to_owned()),
            state,
        }
        .checked()
        .map_err(Problem::Entry)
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
