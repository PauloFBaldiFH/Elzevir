// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's requests to other libraries, read for the migration
//! (docs/specs/circulation/interlibrary-loan.md, section 10): the patrons of the category
//! `ILLPartnerCode` as partner libraries, the batches, and each row of `illrequests` with
//! its attributes and comments.

mod batches;
mod copies;
mod terms;

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::acquisitions::vendor::is_email;
use elzevir_domain::catalog::Money;
use elzevir_domain::interlibrary::{RequestKind, RequestState};
use elzevir_domain::interlibrary_labels::Label;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::transfer_limits::preference;
use super::{KohaPatron, KohaPlan, date, koha_millionths, number, text};
use crate::authority_duplicates::folded;
use crate::interlibrary::partners::{PartnerDetails, PartnerField};
use crate::interlibrary::requests::{RequestField, WorkAsked};

pub use batches::KohaRequestBatch;
pub use copies::KohaCopy;
pub use terms::KohaTerms;

/// The category of the partners when Koha says none (`installer/data/mysql/mandatory/sysprefs.sql`).
const PARTNER_CATEGORY: &str = "IL";

/// The attributes that say what was asked for, which come as the description where it has a
/// field for them.
const DESCRIBED: &[&str] = &[
    "title",
    "article_title",
    "chapter",
    "paper_title",
    "author",
    "article_author",
    "chapter_author",
    "paper_author",
    "publisher",
    "year",
    "published_date",
    "part_edition",
    "isbn",
    "issn",
    "eissn",
    "doi",
    "pmid",
    "volume",
    "issue",
    "pages",
    "pagination",
    "type",
];

/// Requests of one command.
pub const REQUESTS_PER_COMMAND: usize = 500;

/// Who asked in Koha.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KohaAsker {
    /// A patron, by `borrowernumber`; none once Koha deleted them.
    Patron(Option<u64>),
    /// A partner, by its code.
    Partner(String),
}

/// What one command brings: the partners first, for the requests name them by their code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KohaInterlibraryBatch {
    /// Partner libraries.
    Partners(Vec<PartnerDetails>),
    /// Batches of requests, before the requests that are in them.
    Batches(Vec<KohaRequestBatch>),
    /// Requests.
    Requests(Vec<KohaRequest>),
    /// Copies of articles from the library's own shelves, after the accounts.
    Copies(Vec<KohaCopy>),
}

impl KohaInterlibraryBatch {
    /// How many things it brings.
    #[must_use]
    pub const fn len(&self) -> usize {
        match self {
            Self::Partners(partners) => partners.len(),
            Self::Batches(batches) => batches.len(),
            Self::Requests(requests) => requests.len(),
            Self::Copies(copies) => copies.len(),
        }
    }

    /// Whether it brings nothing.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A line about a request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaRequestComment {
    /// The day.
    pub on: Date,
    /// The login of who wrote it, for one of the staff who has an account.
    pub by: Option<String>,
    /// What it says.
    pub text: String,
}

/// A request of Koha, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaRequest {
    /// `illrequest_id`, which it keeps.
    pub number: i64,
    /// Who asked.
    pub asker: KohaAsker,
    /// The kind.
    pub kind: RequestKind,
    /// Where it stands.
    pub state: RequestState,
    /// `status_alias`, the library's own name for it.
    #[serde(default)]
    pub label: Label,
    /// `QUEUED`: over the limit of requests.
    pub over_limit: bool,
    /// `CANCREQ`: the patron asked to give it up.
    pub cancel_asked: bool,
    /// `branchcode`.
    pub branch: String,
    /// What was asked for.
    pub work: WorkAsked,
    /// `notesopac`.
    pub note: String,
    /// `orderid`, the number the other side gave.
    pub reference: String,
    /// `placed`, or the day of the last change.
    pub asked_on: Date,
    /// When it ended, for one that did.
    pub finished_on: Option<Date>,
    /// The partners asked, by their code; `None` for one Koha does not name.
    pub asked: Vec<Option<String>>,
    /// `due_date`.
    pub wanted_back: Option<Date>,
    /// `cost`.
    pub cost: Option<Money>,
    /// `price_paid`.
    pub paid: Option<Money>,
    /// `batch_id`.
    #[serde(default)]
    pub batch: Option<i64>,
    /// The comments, after what of Koha has no field here.
    pub comments: Vec<KohaRequestComment>,
}

/// What a write of partners and requests did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KohaRequestsMigrated {
    /// Partners added.
    pub partners: usize,
    /// Requests added.
    pub requests: usize,
    /// Batches of requests added.
    pub batches: usize,
    /// Batches of no branch that came, left out.
    pub batches_without_branch: usize,
    /// Requests whose branch did not come, left out.
    pub without_branch: usize,
    /// Requests whose patron did not come, which name nobody.
    pub without_patron: usize,
    /// Books of partners that are here, told from ours.
    pub books: usize,
    /// Copies of articles added.
    pub copies: usize,
    /// Copies whose branch, title or patron did not come, left out.
    pub copies_left: usize,
}

impl KohaRequestsMigrated {
    /// Adds what another write did.
    pub const fn add(&mut self, other: Self) {
        self.partners += other.partners;
        self.requests += other.requests;
        self.batches += other.batches;
        self.batches_without_branch += other.batches_without_branch;
        self.without_branch += other.without_branch;
        self.without_patron += other.without_patron;
        self.books += other.books;
        self.copies += other.copies;
        self.copies_left += other.copies_left;
    }
}

/// The interlibrary loans of a Koha, and what reading them found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaInterlibrary {
    /// Whether the module is on after the switch: `ILLModule` is.
    pub used: bool,
    /// The partners.
    pub partners: Vec<PartnerDetails>,
    /// Partners that also come as patrons, for they have loans, holds or an account.
    pub also_patrons: usize,
    /// The requests, in Koha's order.
    pub requests: Vec<KohaRequest>,
    /// The batches of requests, in Koha's order.
    pub in_batches: Vec<KohaRequestBatch>,
    /// Batches of a patron with no request, whose patron is said nowhere (item 109).
    pub batches_of_nobody: usize,
    /// Requests without a number or a day.
    pub requests_left: usize,
    /// Requests with a status of another program, which start again from the approval.
    pub other_status: usize,
    /// Requests for which Koha made a record, which it leaves in the catalog when they end.
    pub records: usize,
    /// What whoever asks has to accept (item 94).
    pub terms: KohaTerms,
    /// Whether the module of the copies is on after the switch: `ArticleRequests` is.
    pub copies_used: bool,
    /// The copies of articles, in Koha's order.
    pub copies: Vec<KohaCopy>,
    /// Copies without a patron, a title, a branch or a day.
    pub copies_left: usize,
    /// Texts longer than here, cut.
    pub cut: usize,
}

impl KohaInterlibrary {
    /// Whether there is a partner, a batch, a request or a copy to bring.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.partners.is_empty()
            && self.requests.is_empty()
            && self.in_batches.is_empty()
            && self.copies.is_empty()
    }

    /// The commands that bring them, in order.
    pub fn batches(&self) -> impl Iterator<Item = KohaInterlibraryBatch> {
        let partners = (!self.partners.is_empty())
            .then(|| KohaInterlibraryBatch::Partners(self.partners.clone()));
        let batches = self.in_batches.chunks(REQUESTS_PER_COMMAND);
        let requests = self.requests.chunks(REQUESTS_PER_COMMAND);
        let copies = self.copies.chunks(REQUESTS_PER_COMMAND);
        partners
            .into_iter()
            .chain(batches.map(|some| KohaInterlibraryBatch::Batches(some.to_vec())))
            .chain(requests.map(|some| KohaInterlibraryBatch::Requests(some.to_vec())))
            .chain(copies.map(|some| KohaInterlibraryBatch::Copies(some.to_vec())))
    }
}

/// Reads the partners and the requests into the plan, and takes from the patrons those that
/// were only partners (item 86).
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let mut read = KohaInterlibrary {
        used: preference(tables, "ILLModule").as_deref() == Some("1"),
        copies_used: preference(tables, "ArticleRequests").as_deref() == Some("1"),
        terms: terms::read(tables),
        ..KohaInterlibrary::default()
    };
    let names = Names {
        partners: partners(tables, plan, &mut read),
        logins: (plan.staff_accounts.accounts.iter())
            .map(|staff| (staff.borrowernumber, staff.login.clone()))
            .collect(),
    };
    requests(tables, names, &mut read);
    batches::read(tables, &mut read);
    copies::read(tables, plan, &mut read);
    plan.interlibrary = read;
}

/// Who the rows of the requests name, by `borrowernumber`.
struct Names {
    /// The code of each partner.
    partners: BTreeMap<u64, String>,
    /// The login of each of the staff who has an account.
    logins: BTreeMap<u64, String>,
}

/// Reads the partners, and gives the code of each by its `borrowernumber`.
fn partners(
    tables: &BTreeMap<Table, Vec<Row>>,
    plan: &mut KohaPlan,
    read: &mut KohaInterlibrary,
) -> BTreeMap<u64, String> {
    let mut codes = BTreeMap::new();
    let category =
        preference(tables, "ILLPartnerCode").unwrap_or_else(|| PARTNER_CATEGORY.to_owned());
    let is_partner = |patron: &KohaPatron| patron.category == category;
    let mut taken = BTreeSet::new();
    for patron in plan.patrons.iter().filter(|patron| is_partner(patron)) {
        let details = partner(patron, &mut taken, &mut read.cut);
        codes.insert(patron.borrowernumber, details.code.clone());
        read.partners.push(details);
    }
    if read.partners.is_empty() {
        return codes;
    }
    let tied: BTreeSet<u64> = [
        Table::Issues,
        Table::OldIssues,
        Table::Reserves,
        Table::OldReserves,
        Table::AccountLines,
    ]
    .iter()
    .filter_map(|table| tables.get(table))
    .flatten()
    .filter_map(|row| number(text(row, "borrowernumber").as_deref()))
    .chain(
        (tables.get(&Table::Recalls).into_iter().flatten())
            .filter_map(|row| number(text(row, "patron_id").as_deref())),
    )
    .collect();
    let staff: BTreeSet<u64> = (plan.staff_accounts.accounts.iter())
        .map(|staff| staff.borrowernumber)
        .collect();
    let stays = |patron: &KohaPatron| {
        tied.contains(&patron.borrowernumber) || staff.contains(&patron.borrowernumber)
    };
    plan.patrons
        .retain(|patron| !is_partner(patron) || stays(patron));
    read.also_patrons = plan.patrons.iter().filter(|p| is_partner(p)).count();
    codes
}

/// The partner a patron of Koha stands for. Koha says neither what it lends nor for how
/// many days, so it lends books and sends copies until somebody says otherwise.
fn partner(patron: &KohaPatron, taken: &mut BTreeSet<String>, cut: &mut usize) -> PartnerDetails {
    let named = [patron.first_name.as_deref(), Some(patron.surname.as_str())];
    let name = named.into_iter().flatten().collect::<Vec<_>>().join(" ");
    let mut fit = |text: &str, field: PartnerField, lines| fitted(text, field.most(), lines, cut);
    let mut name = fit(&name, PartnerField::Name, false);
    // Two of the same name are told apart by the card, which Koha never repeats.
    if !taken.insert(folded(&name)) {
        name = format!("{name} ({})", patron.cardnumber);
        taken.insert(folded(&name));
    }
    PartnerDetails {
        name,
        code: fit(&patron.cardnumber, PartnerField::Code, false),
        contact: String::new(),
        email: patron
            .email
            .clone()
            .filter(|email| is_email(email))
            .unwrap_or_default(),
        phone: fit(
            patron.phone.as_deref().unwrap_or_default(),
            PartnerField::Phone,
            false,
        ),
        address: fit(
            patron.address.as_deref().unwrap_or_default(),
            PartnerField::Address,
            true,
        ),
        lends_books: true,
        sends_copies: true,
        loan_days: None,
        borrow_days: None,
        note: fit(
            patron.staff_note.as_deref().unwrap_or_default(),
            PartnerField::Note,
            true,
        ),
        in_use: true,
    }
}

/// The text without control characters, cut to `most`; `cut` counts it. `lines` keeps the
/// line breaks.
pub(super) fn fitted(value: &str, most: usize, lines: bool, cut: &mut usize) -> String {
    let clean: String = (value.trim().replace("\r\n", "\n").chars())
        .map(|c| {
            if c.is_control() && !(lines && c == '\n') {
                ' '
            } else {
                c
            }
        })
        .collect();
    if clean.chars().count() <= most {
        return clean;
    }
    *cut += 1;
    let short: String = clean.chars().take(most).collect();
    short.trim_end().to_owned()
}

/// What stands beside the rows of `illrequests`, by `illrequest_id`.
struct Beside {
    attributes: BTreeMap<u64, BTreeMap<String, String>>,
    comments: BTreeMap<u64, Vec<KohaRequestComment>>,
    /// The numbers of the batches there are.
    batches: BTreeSet<i64>,
    /// The names of `ILL_STATUS_ALIAS`.
    aliases: BTreeMap<String, Label>,
    /// `ILLHiddenRequestStatuses`, those the library takes as ended.
    ended: BTreeSet<String>,
    /// The partners by e-mail, as Koha writes whom it asked.
    by_email: BTreeMap<String, String>,
    names: Names,
}

impl Beside {
    fn read(tables: &BTreeMap<Table, Vec<Row>>, names: Names, read: &mut KohaInterlibrary) -> Self {
        let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
        let id = |row: &Row, column| number(text(row, column).as_deref());
        let mut attributes: BTreeMap<u64, BTreeMap<String, String>> = BTreeMap::new();
        for row in rows(Table::RequestAttributes) {
            if let (Some(of), Some(name), Some(value)) = (
                id(row, "illrequest_id"),
                text(row, "type"),
                text(row, "value"),
            ) {
                attributes.entry(of).or_default().insert(name, value);
            }
        }
        let mut comments: BTreeMap<u64, Vec<KohaRequestComment>> = BTreeMap::new();
        for row in rows(Table::RequestComments) {
            if let (Some(of), Some(said), Some(on)) = (
                id(row, "illrequest_id"),
                text(row, "comment"),
                date(text(row, "timestamp").as_deref()),
            ) {
                let most = RequestField::Comment.most();
                comments.entry(of).or_default().push(KohaRequestComment {
                    on,
                    by: id(row, "borrowernumber").and_then(|who| names.logins.get(&who).cloned()),
                    text: fitted(&said, most, true, &mut read.cut),
                });
            }
        }
        Self {
            attributes,
            comments,
            batches: rows(Table::RequestBatches)
                .iter()
                .filter_map(batches::number_of)
                .collect(),
            aliases: terms::own_names(tables).into_iter().collect(),
            ended: preference(tables, "ILLHiddenRequestStatuses")
                .unwrap_or_default()
                .split([',', '|'])
                .map(|status| status.trim().to_owned())
                .collect(),
            by_email: (read.partners.iter())
                .filter(|partner| !partner.email.is_empty())
                .map(|one| (one.email.to_lowercase(), one.code.clone()))
                .collect(),
            names,
        }
    }
}

fn requests(tables: &BTreeMap<Table, Vec<Row>>, names: Names, read: &mut KohaInterlibrary) {
    let Some(rows) = tables.get(&Table::Requests) else {
        return;
    };
    let mut beside = Beside::read(tables, names, read);
    for row in rows {
        match request(row, &mut beside, read) {
            Some(request) => {
                read.records += usize::from(text(row, "biblio_id").is_some());
                read.requests.push(request);
            }
            None => read.requests_left += 1,
        }
    }
}

/// Where a request with a status of Koha stands here (item 88); `None` for a status of
/// another program.
///
/// Koha: `Koha::ILL::Request::_core_status_graph`.
fn state_of(status: &str, asks_us: bool, kind: RequestKind) -> Option<RequestState> {
    let ended = match (asks_us, kind) {
        (_, RequestKind::Copy) => RequestState::Delivered,
        (true, RequestKind::Loan) => RequestState::CameBack,
        (false, RequestKind::Loan) => RequestState::SentBack,
    };
    Some(match (status, asks_us) {
        // From somebody the library has not registered.
        ("NEW" | "QUEUED" | "UNAUTH", _) => RequestState::Asked,
        ("COMP", _) => ended,
        ("REQREV" | "REQ" | "GENREQ" | "CANCREQ" | "CHK" | "RET", true)
        | ("REQREV" | "CANCREQ", false) => RequestState::Approved,
        ("REQ" | "GENREQ", false) => RequestState::Sent,
        // A copy is of nobody's shelf, so one that was lent was delivered.
        ("CHK" | "RET", false) => match kind {
            RequestKind::Loan => RequestState::Received,
            RequestKind::Copy => RequestState::Delivered,
        },
        _ => return None,
    })
}

fn request(row: &Row, beside: &mut Beside, read: &mut KohaInterlibrary) -> Option<KohaRequest> {
    let number_of = |column| number(text(row, column).as_deref());
    let day = |column| date(text(row, column).as_deref());
    let id = number_of("illrequest_id")?;
    let changed = day("updated");
    let asked_on = day("placed").or(changed)?;
    let mut said = beside.attributes.remove(&id).unwrap_or_default();
    let medium = text(row, "medium");
    let kind = kind_of(medium.as_deref().or(said.get("type").map(String::as_str)));
    let who = number_of("borrowernumber");
    let asker = match who.and_then(|who| beside.names.partners.get(&who)) {
        Some(code) => KohaAsker::Partner(code.clone()),
        None => KohaAsker::Patron(who),
    };
    let asks_us = matches!(asker, KohaAsker::Partner(_));
    let status = text(row, "status").unwrap_or_default();
    let partners = asked(&mut said, beside);
    let known = state_of(&status, asks_us, kind);
    read.other_status += usize::from(known.is_none());
    let state = known.unwrap_or_else(|| {
        let over = day("completed").is_some() || beside.ended.contains(&status);
        let ended = state_of("COMP", asks_us, kind).filter(|_| over);
        ended.unwrap_or(RequestState::Approved)
    });
    let past_the_ask = matches!(
        state,
        RequestState::Sent | RequestState::Received | RequestState::SentBack
    );
    let partners = if asks_us {
        Vec::new()
    } else if partners.is_empty() && past_the_ask {
        vec![None]
    } else {
        partners
    };
    let work = work(&said, kind, id, &mut read.cut);
    let [cost, paid] = ["cost", "price_paid"].map(|column| amount(text(row, column)));
    let mut comments = vec![];
    let lines = unplaced(row, (&status, &said, &work), (cost, paid), beside);
    for text in in_comments(&lines, &mut read.cut) {
        comments.push(KohaRequestComment {
            on: changed.unwrap_or(asked_on),
            by: None,
            text,
        });
    }
    comments.extend(beside.comments.remove(&id).unwrap_or_default());
    let mut fit = |column, field: RequestField, lines| {
        let value = text(row, column).unwrap_or_default();
        fitted(&value, field.most(), lines, &mut read.cut)
    };
    Some(KohaRequest {
        number: i64::try_from(id).ok()?,
        asker,
        kind,
        state,
        label: text(row, "status_alias")
            .and_then(|alias| beside.aliases.get(&alias).cloned())
            .unwrap_or_default(),
        over_limit: status == "QUEUED",
        cancel_asked: status == "CANCREQ" && !asks_us,
        branch: text(row, "branchcode")?,
        work,
        note: fit("notesopac", RequestField::Note, true),
        // Koha writes its own number there when a request is sent by hand.
        reference: Some(fit("orderid", RequestField::Reference, false))
            .filter(|order| *order != id.to_string())
            .unwrap_or_default(),
        asked_on,
        finished_on: (!state.is_open()).then(|| day("completed").or(changed).unwrap_or(asked_on)),
        asked: partners,
        wanted_back: day("due_date"),
        cost,
        paid,
        batch: number_of("batch_id")
            .and_then(|batch| i64::try_from(batch).ok())
            .filter(|batch| beside.batches.contains(batch)),
        comments,
    })
}

/// Whether Koha's type is a copy: what is part of something else is not lent.
fn kind_of(medium: Option<&str>) -> RequestKind {
    match medium {
        Some("article" | "chapter" | "conference") => RequestKind::Copy,
        _ => RequestKind::Loan,
    }
}

/// An amount in cents; `None` when the text is not one.
fn amount(value: Option<String>) -> Option<Money> {
    koha_millionths(&value?)
        .filter(|millionths| *millionths >= 0 && millionths % 10_000 == 0)
        .map(|millionths| Money(millionths / 10_000))
}

/// Whom Koha says it asked, each partner once. An address of nobody here is one it does not
/// name.
///
/// Koha: `Koha::ILL::Backend::Standard::set_requested_partners`, addresses with `; ` between.
fn asked(said: &mut BTreeMap<String, String>, beside: &Beside) -> Vec<Option<String>> {
    let mut partners: Vec<Option<String>> = Vec::new();
    let addresses = said.get("requested_partners").cloned().unwrap_or_default();
    let mut all_known = true;
    for address in addresses.split(';').map(str::trim) {
        if address.is_empty() {
            continue;
        }
        let who = beside.by_email.get(&address.to_lowercase()).cloned();
        all_known &= who.is_some();
        if !partners.contains(&who) {
            partners.push(who);
        }
    }
    if all_known {
        said.remove("requested_partners");
    }
    partners
}

fn work(said: &BTreeMap<String, String>, kind: RequestKind, id: u64, cut: &mut usize) -> WorkAsked {
    let mut first = |names: &[&str], field: RequestField| {
        let value = names.iter().find_map(|name| said.get(*name));
        fitted(
            value.map(String::as_str).unwrap_or_default(),
            field.most(),
            false,
            cut,
        )
    };
    let mut work = match kind {
        RequestKind::Copy => WorkAsked {
            title: first(
                &["article_title", "chapter", "paper_title", "title"],
                RequestField::Title,
            ),
            author: first(
                &["article_author", "chapter_author", "paper_author", "author"],
                RequestField::Author,
            ),
            container: first(&["title"], RequestField::Container),
            issue: first(&["issue"], RequestField::Issue),
            pages: first(&["pages", "pagination"], RequestField::Pages),
            ..WorkAsked::default()
        },
        RequestKind::Loan => WorkAsked {
            title: first(&["title"], RequestField::Title),
            author: first(&["author"], RequestField::Author),
            ..WorkAsked::default()
        },
    };
    work.publisher = first(&["publisher"], RequestField::Publisher);
    work.year = first(&["year", "published_date"], RequestField::Year);
    work.edition = first(&["part_edition"], RequestField::Edition);
    work.number = first(
        &["isbn", "issn", "eissn", "doi", "pmid"],
        RequestField::Number,
    );
    work.volume = first(&["volume"], RequestField::Volume);
    if work.title == work.container {
        work.container = String::new();
    }
    if work.title.is_empty() {
        work.title = format!("Koha {id}");
    }
    work
}

/// What Koha says of the request and has no field here, one thing in each line, with the
/// names Koha gives them.
fn unplaced(
    row: &Row,
    (status, said, work): (&str, &BTreeMap<String, String>, &WorkAsked),
    (cost, paid): (Option<Money>, Option<Money>),
    beside: &Beside,
) -> Vec<String> {
    let mut lines = vec![format!("Koha: {status}")];
    // One that left the list, which Koha does not show either.
    if let Some(alias) = text(row, "status_alias").filter(|one| !beside.aliases.contains_key(one)) {
        lines.push(format!("status_alias: {alias}"));
    }
    let kept = [
        ("backend", false),
        ("medium", false),
        ("accessurl", false),
        ("cost", cost.is_some()),
        ("price_paid", paid.is_some()),
        ("notesstaff", false),
    ];
    for (column, placed) in kept {
        if let Some(value) = text(row, column).filter(|_| !placed) {
            lines.push(format!("{column}: {value}"));
        }
    }
    let placed = [
        &work.title,
        &work.author,
        &work.publisher,
        &work.year,
        &work.edition,
        &work.number,
        &work.container,
        &work.volume,
        &work.issue,
        &work.pages,
    ];
    let medium = text(row, "medium");
    for (name, value) in said {
        let described = DESCRIBED.contains(&name.as_str())
            && (placed.contains(&value) || medium.as_ref() == Some(value));
        if !described {
            lines.push(format!("{name}: {value}"));
        }
    }
    lines
}

/// The lines in as many comments as they need.
fn in_comments(lines: &[String], cut: &mut usize) -> Vec<String> {
    let most = RequestField::Comment.most();
    let mut comments: Vec<String> = Vec::new();
    for line in lines {
        let line = fitted(line, most, true, cut);
        match comments.last_mut() {
            Some(last) if last.chars().count() + 1 + line.chars().count() <= most => {
                last.push('\n');
                last.push_str(&line);
            }
            _ => comments.push(line),
        }
    }
    comments
}

#[cfg(test)]
mod tests;
