// SPDX-License-Identifier: GPL-3.0-or-later
//! The servers records are copied from, under Administration
//! (docs/specs/catalog/copy-cataloging.md, section 1, items 6b to 6h).

use askama::Template;

use crate::{I18n, Notice, TrailChange};

/// One of the two lists: bibliographic or authority servers.
pub struct ServerTab {
    /// Its address.
    pub url: String,
    /// Its name with its count.
    pub label: String,
    /// Whether it is the one shown.
    pub current: bool,
}

/// A choice of a select or of a set of radios.
pub struct ServerChoice {
    /// The value sent.
    pub value: String,
    /// The words shown.
    pub label: String,
    /// Whether it is the chosen one.
    pub chosen: bool,
}

/// A link with its words: a filter to remove, or another page of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerLink {
    /// Where it leads.
    pub url: String,
    /// Its words.
    pub label: String,
}

/// A button of a row.
pub struct ServerAction {
    /// The value sent.
    pub value: &'static str,
    /// The words on the button.
    pub text: String,
    /// The words with the server's name, for who hears the page.
    pub label: String,
    /// Whether the focus starts on it.
    pub focus: bool,
}

/// One server of the list.
pub struct ServerRow {
    /// The address of its page.
    pub url: String,
    /// Its name.
    pub name: String,
    /// Its place in the order of the search, when it is in use.
    pub order: Option<usize>,
    /// Whether its place is past the most servers a search asks.
    pub left_out: bool,
    /// Its state, by its stored name, and in words.
    pub state: (&'static str, String),
    /// Whether no search asks it until somebody types its password.
    pub needs_password: bool,
    /// Why no search asks it now, in a few words.
    pub alone: Option<String>,
    /// Whether it said it moved to another address for good.
    pub moved: bool,
    /// Its address, with the databases.
    pub address: String,
    /// The protocol and the record format asked for.
    pub format: String,
    /// Its country, or empty.
    pub country: String,
    /// Its time limit, in words.
    pub timeout: String,
    /// The words of its **Test** or **Try now** button, alone and with its name; `None`
    /// when there is no test.
    pub test: Option<(String, String)>,
    /// The version a change of state starts from.
    pub row_version: i64,
    /// The changes of state it can go through.
    pub actions: Vec<ServerAction>,
    /// The moves it can make; none where the order is not the one of the search.
    pub moves: Vec<ServerAction>,
}

/// How a server has been answering (docs/specs/catalog/copy-cataloging.md, item 21a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerHealth {
    /// Whether a search asks it, in sentences.
    pub standing: Vec<String>,
    /// Whether it is left alone and can be tried now.
    pub can_try: bool,
    /// The address it said it moved to for good, with the form that has it filled in.
    pub moved: Option<ServerLink>,
    /// What the days say together.
    pub summary: String,
    /// Each day it was asked, the latest first, and then the total: the day, and the count
    /// of each column.
    pub days: Vec<(String, Vec<String>)>,
}

/// `GET /equipe/admin/servidores`.
#[derive(Template)]
#[template(path = "staff_source_servers.html")]
pub struct SourceServersPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last change did, or why it was refused.
    pub notice: Option<Notice>,
    /// Whether the discovery of other servers is offered.
    pub discovery: bool,
    /// How many public servers are new, when any is.
    pub newcomers: Option<String>,
    /// Whether the focus starts on the notice, because no row takes it.
    pub focus_notice: bool,
    /// The two lists.
    pub tabs: Vec<ServerTab>,
    /// The list shown, as the filter form sends it.
    pub kind: &'static str,
    /// The filter by state.
    pub states: Vec<ServerChoice>,
    /// The filter by country; empty when no server names one.
    pub countries: Vec<ServerChoice>,
    /// The words of the name or address looked for.
    pub words: String,
    /// The filters in force, each to be removed.
    pub filters: Vec<ServerLink>,
    /// The orders of the list.
    pub orders: Vec<ServerChoice>,
    /// How many servers are shown, of how many.
    pub count: String,
    /// The hidden ones, when the list leaves some out.
    pub hidden: Option<ServerLink>,
    /// More servers in use than a search asks.
    pub warning: Option<String>,
    /// The ones left alone now: how many, and the list of only them.
    pub alone: Option<ServerLink>,
    /// What to do when the list is empty.
    pub empty: Option<String>,
    /// The rows of this page.
    pub rows: Vec<ServerRow>,
    /// The query that keeps the filters after a change.
    pub query: String,
    /// The pages before and after this one, and which one it is.
    pub previous: Option<String>,
    /// The next page.
    pub next: Option<String>,
    /// "Page 2 of 3", when there is more than one.
    pub page: Option<String>,
}

/// What a server uses for one search field: its index in SRU, its attributes in Z39.50.
pub struct ServerIndex {
    /// The name of the field sent.
    pub name: String,
    /// The search field, in words.
    pub label: String,
    /// The server's index or attributes.
    pub value: String,
    /// What holds when it is left blank; empty when the page says it in words.
    pub usual: String,
    /// The kind of records it belongs to: `bibliographic`, `authority` or `both`.
    pub records: &'static str,
}

/// The fields of the form, as typed.
#[derive(Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a box of the form, ticked on its own"
)]
pub struct ServerForm {
    /// Where it is sent.
    pub action: String,
    /// The version the edit starts from; `None` for a new server.
    pub row_version: Option<i64>,
    /// The name.
    pub name: String,
    /// What it answers with.
    pub records: Vec<ServerChoice>,
    /// The protocol.
    pub protocols: Vec<ServerChoice>,
    /// The Z39.50 host.
    pub host: String,
    /// The Z39.50 port.
    pub port: String,
    /// The Z39.50 databases, with commas between them.
    pub databases: String,
    /// The Z39.50 record syntaxes.
    pub syntaxes: Vec<ServerChoice>,
    /// The Z39.50 character sets.
    pub charsets: Vec<ServerChoice>,
    /// The SRU address.
    pub url: String,
    /// The SRU versions.
    pub versions: Vec<ServerChoice>,
    /// The SRU record schema.
    pub schema: String,
    /// The SRU indexes.
    pub indexes: Vec<ServerIndex>,
    /// The Bib-1 attributes of every term of a Z39.50 search.
    pub attributes: String,
    /// The Bib-1 attributes of each search field.
    pub field_attributes: Vec<ServerIndex>,
    /// The Z39.50 group.
    pub group: String,
    /// The login.
    pub login: String,
    /// Where its password stands; `None` for a server without one. No page has the password.
    pub password: Option<String>,
    /// Whether a password was typed and has to be typed again.
    pub password_again: bool,
    /// Whether the password kept is to be erased.
    pub no_password: bool,
    /// Whether the server may be on the library's own network.
    pub own_network: bool,
    /// The time limit.
    pub timeout: String,
    /// The country.
    pub country: String,
    /// The word a test looks for; empty for the usual one.
    pub word: String,
    /// Whether a new server is asked from the start.
    pub in_use: bool,
    /// The field a refusal is about, by its name in the form.
    pub refused: Option<String>,
}

impl ServerForm {
    /// Whether the refusal is about `field`.
    #[must_use]
    pub fn wrong(&self, field: &str) -> bool {
        self.refused.as_deref() == Some(field)
    }

    /// Whether the Z39.50 attributes start in view: some are set, or one is refused.
    #[must_use]
    pub fn shows_attributes(&self) -> bool {
        !self.attributes.is_empty()
            || self
                .field_attributes
                .iter()
                .any(|own| !own.value.is_empty())
            || self
                .refused
                .as_deref()
                .is_some_and(|field| field.starts_with("atributos"))
    }
}

/// What somebody else saved meanwhile (item 6g).
pub struct ServerConflict {
    /// Who saved and when, and what to do.
    pub text: String,
    /// What differs: kept now, and typed here.
    pub changes: Vec<TrailChange>,
    /// Where the version kept opens.
    pub theirs: String,
}

/// One step of a test.
pub struct ServerTestStep {
    /// Its name.
    pub name: String,
    /// How long it took.
    pub time: String,
    /// Whether the test stopped at it.
    pub failed: bool,
}

/// What a test of the server found (item 5b).
pub struct ServerTestResult {
    /// Whether a step failed.
    pub failed: bool,
    /// What happened, and what to do.
    pub text: String,
    /// Whether what was tested is not what the list keeps.
    pub unsaved: bool,
    /// The steps that ran.
    pub steps: Vec<ServerTestStep>,
}

/// `GET /equipe/admin/servidores/novo` and `GET /equipe/admin/servidores/{id}`.
#[derive(Template)]
#[template(path = "staff_source_server.html")]
pub struct SourceServerPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The heading.
    pub heading: String,
    /// The list the page came from.
    pub back: String,
    /// Its History, when it is on the list.
    pub history: Option<String>,
    /// Its state in words, when it is on the list.
    pub state: Option<String>,
    /// How it has been answering, when it is on the list.
    pub health: Option<ServerHealth>,
    /// Why the last save was refused.
    pub refused: Option<String>,
    /// What somebody else saved meanwhile.
    pub conflict: Option<ServerConflict>,
    /// What the test found.
    pub tested: Option<ServerTestResult>,
    /// Whether the server can be tested.
    pub can_test: bool,
    /// The fields.
    pub form: ServerForm,
    /// Whether the form holds what was not saved.
    pub unsaved: bool,
    /// Where the removal is sent, when it is on the list.
    pub remove: Option<String>,
}

/// The place of one server's answer in a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceSlot {
    /// Which server.
    pub server: i64,
    /// The server's name.
    pub name: String,
}

/// One box of the choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChosenServer {
    /// Which server.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Whether this operator's search asks it.
    pub asked: bool,
    /// Whether it is past the most servers a search asks.
    pub left_out: bool,
}

/// Which servers this operator's search asks
/// (docs/specs/catalog/copy-cataloging.md, items 4c to 4f).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceChoice {
    /// The kind of records, by its stored name.
    pub records: &'static str,
    /// How many are asked, of how many.
    pub summary: String,
    /// The servers that can be chosen, in the library's order.
    pub servers: Vec<ChosenServer>,
    /// Whether the choice is not the library's.
    pub differs: bool,
    /// Whether no server is asked.
    pub none: bool,
    /// What the last change could not do.
    pub said: Option<String>,
}

/// The servers a search asks, and the choice of them when the library keeps a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StationSources {
    /// The servers asked, in order.
    pub slots: Vec<SourceSlot>,
    /// The choice.
    pub choice: Option<SourceChoice>,
}

/// The places of the answers of a search that starts.
#[derive(Template)]
#[template(path = "staff_searched_servers.html")]
pub struct SearchedServers {
    /// Its servers, in the order of the list.
    pub slots: Vec<SourceSlot>,
}

/// `POST /equipe/acervo/servidores-da-busca`.
#[derive(Template)]
#[template(path = "staff_source_choice_answer.html")]
pub struct SourceChoiceAnswer<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What is kept now.
    pub sources: StationSources,
}

/// A server of a file that can enter the list.
pub struct ImportedServer {
    /// Its place in the list the confirmation carries.
    pub place: usize,
    /// The words of its box.
    pub label: String,
    /// The name it gets.
    pub name: String,
    /// What it answers with, in words.
    pub records: String,
    /// The protocol and the record format asked for.
    pub format: String,
    /// Its address, with the databases.
    pub address: String,
    /// Its country, or empty.
    pub country: String,
    /// What changes or gets lost.
    pub notes: Vec<String>,
}

/// A server of a file that does not enter.
pub struct KeptServer {
    /// Its place in the file.
    pub number: usize,
    /// Its name in the file.
    pub name: String,
    /// Why.
    pub why: String,
}

/// What a file would bring.
pub struct ServerPreview {
    /// How many of each.
    pub summary: String,
    /// The fields of the file that were not read.
    pub unread: Option<String>,
    /// The servers that can enter.
    pub new: Vec<ImportedServer>,
    /// The servers already in the list, or twice in the file.
    pub here: Vec<KeptServer>,
    /// The servers with a problem.
    pub problems: Vec<KeptServer>,
    /// The servers that can enter, as the confirmation sends them.
    pub list: String,
    /// Whether the new ones come ticked. Those that come with Elzevir do not.
    pub ticked: bool,
}

/// What the discovery can be told to do.
pub struct DiscoveryAction {
    /// The value sent.
    pub value: &'static str,
    /// The words of the button.
    pub text: String,
}

/// One kind of result of a discovery.
pub struct DiscoveryTab {
    /// Its name, with how many servers.
    pub label: String,
    /// Its address.
    pub url: String,
    /// Whether it is shown.
    pub current: bool,
}

/// A server that was found and cannot enter the list.
pub struct LeftOutServer {
    /// Its name.
    pub name: String,
    /// Its address, with the databases.
    pub address: String,
    /// The day of the test.
    pub day: String,
    /// Why, and what to do.
    pub why: String,
}

/// One page of the servers a discovery found.
pub struct DiscoveredServers {
    /// How many there are, and the page.
    pub count: String,
    /// The servers to choose from.
    pub choose: Vec<ImportedServer>,
    /// The servers to choose from, as the confirmation sends them.
    pub list: String,
    /// The servers that cannot enter.
    pub left_out: Vec<LeftOutServer>,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}

/// `GET /equipe/admin/servidores/descobrir`.
#[derive(Template)]
#[template(path = "staff_server_discovery.html")]
pub struct ServerDiscoveryPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Why nothing started.
    pub refused: Option<String>,
    /// The countries typed, or those of the last discovery.
    pub countries: String,
    /// How far the last discovery went; none when there was none.
    pub lines: Vec<String>,
    /// What it can be told to do now.
    pub action: Option<DiscoveryAction>,
    /// Whether it is going on.
    pub running: bool,
    /// The kinds of result.
    pub tabs: Vec<DiscoveryTab>,
    /// The results of the kind shown.
    pub results: Option<DiscoveredServers>,
}

/// `GET /equipe/admin/servidores/importar`.
#[derive(Template)]
#[template(path = "staff_source_import.html")]
pub struct ServerImportPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Why nothing was read or entered.
    pub refused: Option<String>,
    /// Whether the latest list of public servers can be read.
    pub latest: bool,
    /// What the file sent would bring.
    pub preview: Option<ServerPreview>,
}
