// SPDX-License-Identifier: GPL-3.0-or-later
//! Copies of articles from our own shelves, on `SQLite`
//! (docs/specs/circulation/article-copies.md).

use std::collections::HashSet;

use elzevir_app::accounts::{AccountLineId, SendId};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::interlibrary::copies::{
    ArticleCopies, CopyAsked, CopyCommand, CopyItem, CopyOffer, CopyPage, CopyQuery, CopyQueue,
    CopyRefusal, CopyStep, OwnCopy, files_of,
};
use elzevir_app::interlibrary::requests::{
    Asker, RequestDetails, RequestError, RequestField, RequestId, RequestRefusal,
};
use elzevir_app::interlibrary::{InterlibraryCommand, InterlibraryOutput, InterlibraryRefusal};
use elzevir_app::staff::StaffId;
use elzevir_data::RuleKind;
use elzevir_domain::account::{DebitType, Reduction, RefundTo};
use elzevir_domain::article_copies::{
    CopyField, CopyFields, CopyLink, MayCopy, counts, fee, limit_reached, of_record, of_title,
    rule_says,
};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, Money, PolicyId};
use elzevir_domain::circulation_rules::CirculationRule;
use elzevir_domain::expired_patron::OwnAction;
use elzevir_domain::interlibrary::{
    Direction, RequestKind, RequestState, Step, after, first_state,
};
use elzevir_domain::interlibrary_limits::AskBar;
use elzevir_domain::interlibrary_notices::RequestNotice;
use elzevir_domain::opac_policy::OpacPolicy;
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::rule_branch::ItemPlaces;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::copy_reads;
use super::own::portal;
use super::request_reads::{day_at, state_at};
use super::requests::{Failed, New, at_step, insert, now_is, refused, storage};
use crate::account_reductions::{Giving, Handed, post, reducible};
use crate::accounts::{Fee, add_fee};
use crate::circulation_rules::read_rules;
use crate::{CommandFailed, ElzevirStore, SubmitError, WriteTx};

fn not_copied(refusal: CopyRefusal) -> Failed {
    refused(RequestRefusal::Copy(refusal))
}

/// What the rules are asked with.
struct Looked<'a> {
    connection: &'a Connection,
    rules: &'a [CirculationRule],
    policy: &'a CirculationPolicy,
    choices: &'a OpacPolicy,
}

/// The patron a copy is for.
struct Who {
    category: PatronCategoryId,
    branch: BranchId,
    expires: Option<Date>,
}

fn who(connection: &Connection, patron: PatronId) -> rusqlite::Result<Option<Who>> {
    connection
        .prepare_cached(
            "SELECT category_id, branch_id, expires FROM patrons
             WHERE id = ?1 AND anonymized_at IS NULL",
        )?
        .query_row([patron.0], |row| {
            Ok(Who {
                category: PatronCategoryId(row.get(0)?),
                branch: BranchId(row.get(1)?),
                expires: day_at(row, 2)?,
            })
        })
        .optional()
}

/// How many copies of `patron` count against the limit on `today` (item 5).
fn counted(connection: &Connection, patron: PatronId, today: Date) -> rusqlite::Result<u32> {
    let mut found = connection.prepare_cached(
        "SELECT state, finished_on FROM interlibrary_requests WHERE patron_id = ?1 AND shelf = 1",
    )?;
    let mut rows = found.query([patron.0])?;
    let mut count = 0;
    while let Some(row) = rows.next()? {
        if counts(state_at(row, 0)?, day_at(row, 1)? == Some(today)) {
            count += 1;
        }
    }
    Ok(count)
}

/// An Item of a record, with what its rule answers and whether it may be chosen at all.
struct Shelved {
    item: CopyItem,
    may: Option<MayCopy>,
    there: bool,
}

/// The Items of `instance`, without those the OPAC hides when `public`. One that is lost or
/// withdrawn answers for the title and is not offered (item 4).
fn shelved(
    looked: &Looked<'_>,
    instance: InstanceId,
    category: PatronCategoryId,
    public: bool,
) -> rusqlite::Result<Vec<Shelved>> {
    let which = looked.policy.item_branch().value;
    looked
        .connection
        .prepare_cached(
            "SELECT i.id, coalesce(i.barcode, ''), coalesce(i.call_number, ''),
                    coalesce(v.volume, ''), b.name, i.home_branch, i.holding_branch, i.policy_id,
                    i.lost = 0 AND i.withdrawn = 0
             FROM items i
             JOIN branches b ON b.id = i.holding_branch
             LEFT JOIN item_volumes v ON v.item_id = i.id
             WHERE i.instance_id = ?1
               AND (NOT ?2 OR NOT EXISTS (SELECT 1 FROM opac_hidden_items h WHERE h.id = i.id))
             ORDER BY v.key, b.name COLLATE NAMES, i.call_number, i.id",
        )?
        .query_map(params![instance.0, public], |row| {
            let places = ItemPlaces {
                home: BranchId(row.get(5)?),
                holding: BranchId(row.get(6)?),
            };
            let at = (category, places.branch(which));
            Ok(Shelved {
                item: CopyItem {
                    id: ItemId(row.get(0)?),
                    barcode: row.get(1)?,
                    call_number: row.get(2)?,
                    volume: row.get(3)?,
                    branch: row.get(4)?,
                },
                may: rule_says(looked.rules, at, PolicyId(row.get(7)?)),
                there: row.get(8)?,
            })
        })?
        .collect()
}

/// Every category of patrons.
fn categories(connection: &Connection) -> rusqlite::Result<Vec<PatronCategoryId>> {
    connection
        .prepare_cached("SELECT id FROM patron_categories ORDER BY id")?
        .query_map([], |row| row.get(0).map(PatronCategoryId))?
        .collect()
}

/// Those of `instances` from which somebody of one of `categories` may ask for a copy, or
/// from the record each is in when the library follows it (items 3, 13 and 14).
///
/// Koha: `Koha::Biblio::can_article_request` with `ArticleRequestsLinkControl`, and
/// `Koha::CirculationRules::guess_article_requestable_itemtypes`.
fn leading(
    looked: &Looked<'_>,
    categories: &[PatronCategoryId],
    instances: &[InstanceId],
) -> rusqlite::Result<HashSet<InstanceId>> {
    // With no rule that lets anybody ask, no Item is read.
    let any = (looked.rules.iter()).any(|rule| rule.kind == RuleKind::ArticleRequests);
    let mut found = HashSet::new();
    if !any {
        return Ok(found);
    }
    for instance in instances {
        let host = if looked.choices.copies_follow_host().value {
            copy_reads::host(looked.connection, *instance)?
        } else {
            None
        };
        let of = host.unwrap_or(*instance);
        for category in categories {
            let answers: Vec<Option<MayCopy>> = shelved(looked, of, *category, true)?
                .iter()
                .map(|shelved| shelved.may)
                .collect();
            if of_title(of_record(looked.rules, *category), &answers) != MayCopy::No {
                found.insert(*instance);
                break;
            }
        }
    }
    Ok(found)
}

/// The title and the number of a record that is there, and for who asks.
fn record(
    connection: &Connection,
    instance: InstanceId,
    public: bool,
) -> rusqlite::Result<Option<(String, String)>> {
    connection
        .prepare_cached(
            "SELECT n.title,
                    coalesce((SELECT value FROM instance_identifiers
                              WHERE instance_id = n.id AND kind IN ('issn', 'isbn')
                              ORDER BY kind = 'isbn', rowid LIMIT 1), '')
             FROM instances n
             WHERE n.id = ?1
               AND (NOT ?2 OR NOT EXISTS (SELECT 1 FROM opac_hidden_instances h
                                          WHERE h.id = n.id))",
        )?
        .query_row(params![instance.0, public], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()
}

/// The text of a request that `field` asks for.
const fn text_of(field: CopyField) -> RequestField {
    match field {
        CopyField::Title => RequestField::Title,
        CopyField::Author => RequestField::Author,
        CopyField::Volume => RequestField::Volume,
        CopyField::Issue => RequestField::Issue,
        CopyField::Date => RequestField::Year,
        CopyField::Pages => RequestField::Pages,
        CopyField::Chapters => RequestField::Chapters,
    }
}

fn wanted(choices: &OpacPolicy, may: MayCopy) -> CopyFields {
    match may {
        MayCopy::No => CopyFields::NONE,
        MayCopy::Either => choices.copies_wanted().value,
        MayCopy::Title => choices.copies_wanted_of_title().value,
        MayCopy::Item => choices.copies_wanted_of_item().value,
    }
}

/// What `patron` may ask for of `instance`.
///
/// Koha: `Koha::Biblio::can_article_request`, `Koha::Patron::can_request_article` and
/// `Koha::Patron::article_request_fee`.
fn offer(
    looked: &Looked<'_>,
    (patron, who): (PatronId, &Who),
    instance: InstanceId,
    (desk, today): (Option<BranchId>, Date),
) -> rusqlite::Result<Option<CopyOffer>> {
    let public = desk.is_none();
    let Some((title, number)) = record(looked.connection, instance, public)? else {
        return Ok(None);
    };
    let items = shelved(looked, instance, who.category, public)?;
    let answers: Vec<Option<MayCopy>> = items.iter().map(|shelved| shelved.may).collect();
    // The title is of no branch (Koha: `Koha::Biblio::article_request_type_for_bib`).
    let of_all = of_record(looked.rules, who.category);
    let may = of_title(of_all, &answers);
    let choosable = matches!(may, MayCopy::Either | MayCopy::Item);
    let items = items
        .into_iter()
        .filter(|one| choosable && one.there && one.may.is_some_and(MayCopy::offers_item))
        .map(|one| one.item)
        .collect();
    let at = (who.category, desk.unwrap_or(who.branch));
    let count = counted(looked.connection, patron, today)?;
    Ok(Some(CopyOffer {
        title,
        number,
        may,
        items,
        fee: fee(looked.rules, at),
        reached: limit_reached(looked.rules, at, count),
        branch: who.branch,
        wanted: wanted(looked.choices, may).iter().map(text_of).collect(),
        formats: looked.choices.copies_formats().value.iter().collect(),
    }))
}

/// Applies one command.
pub(super) fn apply(tx: &WriteTx<'_>, command: &CopyCommand) -> Result<InterlibraryOutput, Failed> {
    let request = match command {
        CopyCommand::Ask {
            patron,
            desk,
            asked,
            fee,
            past_limit,
            terms,
            at,
        } => {
            let patron = patron.ok_or_else(|| refused(RequestRefusal::UnknownPatron))?;
            let new = New {
                asker: Asker::Patron(Some(patron)),
                kind: RequestKind::Copy,
                state: first_state(Direction::Shelf),
                portal: desk.is_none().then_some(false),
                terms: terms.as_ref(),
            };
            let read = (*fee, *past_limit && desk.is_some());
            ask(tx, (patron, *desk), (asked, &new), read, at)
        }
        CopyCommand::Take {
            request,
            row_version,
            step,
            at,
        } => take(tx, (*request, *row_version), step, at),
        CopyCommand::Change {
            request,
            row_version,
            details,
            chapters,
            contents_only,
        } => change(
            tx,
            (*request, *row_version),
            details,
            (chapters, *contents_only),
        ),
        CopyCommand::Comment { request, text, on } => {
            super::requests::comment(tx, *request, (text, false), *on).map(|(kept, _)| kept.id)
        }
        CopyCommand::GiveUp {
            patron,
            request,
            at,
        } => give_up(tx, *patron, *request, at),
    }?;
    Ok(InterlibraryOutput::Copy(request))
}

/// Asks for a copy, and charges it.
///
/// Koha: `Koha::ArticleRequest::request` and `Koha::Patron::add_article_request_fee_if_needed`.
fn ask(
    tx: &WriteTx<'_>,
    (patron, desk): (PatronId, Option<BranchId>),
    (asked, new): (&CopyAsked, &New<'_>),
    (read, past_limit): (Option<Money>, bool),
    at: &Zoned,
) -> Result<RequestId, Failed> {
    let connection = tx.connection();
    let policy = tx.circulation_policy()?;
    let rules = read_rules(connection).map_err(storage)?;
    let choices = portal(connection).map_err(storage)?;
    let looked = Looked {
        connection,
        rules: &rules,
        policy: &policy,
        choices: &choices,
    };
    let today = at.date();
    let who = who(connection, patron)
        .map_err(storage)?
        .ok_or_else(|| refused(RequestRefusal::UnknownPatron))?;
    let closed = policy.expired_patron_may_not().value;
    if let Some(day) = who.expires.filter(|day| *day < today)
        && desk.is_none()
        && closed.contains(OwnAction::AskElsewhere)
    {
        return Err(refused(RequestRefusal::MayNotAsk(AskBar::Expired(day))));
    }
    let offer = offer(&looked, (patron, &who), asked.instance, (desk, today))
        .map_err(storage)?
        .ok_or_else(|| not_copied(CopyRefusal::UnknownTitle))?;
    fits(&offer, asked, past_limit).map_err(refused)?;
    if offer.fee != read {
        return Err(not_copied(CopyRefusal::FeeNow(offer.fee)));
    }
    let chapters = RequestField::Chapters
        .checked(&asked.chapters)
        .map_err(refused)?;
    let mut details = asked.details.clone();
    // The record is what the article is in, and its title is that of a request with none of its
    // own (item 9).
    let record =
        |field: RequestField| -> String { offer.title.chars().take(field.most()).collect() };
    details.work.container = record(RequestField::Container);
    if details.work.title.trim().is_empty() {
        details.work.title = record(RequestField::Title);
    }
    if details.work.number.trim().is_empty() {
        details.work.number.clone_from(&offer.number);
    }
    let request = insert(tx, new, &details, today)?;
    keep(connection, (request, &offer.title), asked, &chapters).map_err(storage)?;
    if let Some(amount) = offer.fee {
        let fee = Fee {
            patron,
            kind: DebitType::ArticleRequest,
            amount,
            item: None,
            branch: Some(desk.unwrap_or(who.branch)),
            note: Some(details.work.title.trim().to_owned()),
        };
        charge(connection, request, &fee, at).map_err(storage)?;
    }
    let told = (RequestNotice::CopyAsked, "");
    super::notices::tell_patron(connection, (request, patron), told, at).map_err(storage)?;
    Ok(request)
}

/// Whether what was asked is what may be asked, as the library wants it written.
fn fits(offer: &CopyOffer, asked: &CopyAsked, past_limit: bool) -> Result<(), RequestRefusal> {
    match (offer.may, asked.item) {
        (MayCopy::No, _) => return Err(CopyRefusal::NotOfThis.into()),
        (MayCopy::Item, None) => return Err(CopyRefusal::ChooseItem.into()),
        (MayCopy::Title, Some(_)) => return Err(CopyRefusal::TitleAlone.into()),
        (_, Some(item)) if !offer.items.iter().any(|one| one.id == item) => {
            return Err(CopyRefusal::NotThisItem.into());
        }
        (MayCopy::Either | MayCopy::Title | MayCopy::Item, _) => {}
    }
    if let Some(limit) = offer.reached.filter(|_| !past_limit) {
        return Err(CopyRefusal::OverLimit(limit).into());
    }
    if !offer.formats.contains(&asked.format) {
        return Err(CopyRefusal::NotThisWay(asked.format).into());
    }
    let work = &asked.details.work;
    for field in &offer.wanted {
        let text = match field {
            RequestField::Title => &work.title,
            RequestField::Author => &work.author,
            RequestField::Volume => &work.volume,
            RequestField::Issue => &work.issue,
            RequestField::Year => &work.year,
            RequestField::Pages => &work.pages,
            RequestField::Chapters => &asked.chapters,
            _ => continue,
        };
        if text.trim().is_empty() {
            return Err(CopyRefusal::Wanted(*field).into());
        }
    }
    Ok(())
}

/// Writes what only a copy has, and that the request is one.
fn keep(
    connection: &Connection,
    (request, title): (RequestId, &str),
    asked: &CopyAsked,
    chapters: &str,
) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE interlibrary_requests SET shelf = 1 WHERE id = ?1",
        [request.0],
    )?;
    connection
        .execute(
            "INSERT INTO article_copies
                 (request_id, instance_id, title, item_id, format, chapters, contents_only)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                request.0,
                asked.instance.0,
                title,
                asked.item.map(|item| item.0),
                asked.format.as_str(),
                chapters,
                asked.contents_only
            ],
        )
        .map(drop)
}

/// Charges the fee, tied to its request.
fn charge(
    connection: &Connection,
    request: RequestId,
    fee: &Fee,
    at: &Zoned,
) -> rusqlite::Result<()> {
    let line = add_fee(connection, fee, &at.to_string())?;
    connection
        .execute(
            "INSERT INTO interlibrary_charges (line_id, request_id) VALUES (?1, ?2)",
            params![line, request.0],
        )
        .map(drop)
}

/// Undoes the fee of a copy that will not be made: what is owed of it goes, and what was paid
/// becomes a credit of the patron (item 18).
///
/// Koha: `Koha::ArticleRequest::cancel`.
fn give_back(tx: &WriteTx<'_>, request: RequestId, at: &Zoned) -> Result<(), Failed> {
    let connection = tx.connection();
    let policy = tx.circulation_policy()?;
    let charged: Vec<(i64, Option<i64>, Option<i64>)> = connection
        .prepare_cached(
            "SELECT a.id, a.patron_id, a.branch_id
             FROM interlibrary_charges c JOIN account_lines a ON a.id = c.line_id
             WHERE c.request_id = ?1 AND a.debit_type = ?2 ORDER BY a.id",
        )
        .and_then(|mut found| {
            found
                .query_map(
                    params![request.0, DebitType::ArticleRequest.code()],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?
                .collect()
        })
        .map_err(storage)?;
    for (line, patron, branch) in charged {
        let (line, patron) = (AccountLineId(line), patron.map(PatronId));
        let read = || reducible(connection, patron, line).map_err(storage);
        let Some(whole) = read()? else { continue };
        // Read before what is owed goes, which is also a refund.
        let paid = whole.most(Reduction::Refund(RefundTo::Credit));
        for (amount, part) in [(whole.outstanding, "owed"), (paid, "paid")] {
            let Some(charge) = read()?.filter(|_| amount.0 > 0) else {
                continue;
            };
            let number = [request.0.to_string(), line.0.to_string()];
            let [request, charged] = &number;
            let giving = Giving {
                line,
                reduction: Reduction::Refund(RefundTo::Credit),
                amount,
                reason: "",
                desk: BranchId(branch.unwrap_or_default()),
                at,
                send: &SendId::of_terminal(&["article-copy", request, charged, part]),
            };
            post(connection, &giving, (charge, Handed::default()), &policy).map_err(storage)?;
        }
    }
    Ok(())
}

/// Takes a step of the staff (item 15).
fn take(
    tx: &WriteTx<'_>,
    read: (RequestId, i64),
    step: &CopyStep,
    at: &Zoned,
) -> Result<RequestId, Failed> {
    let connection = tx.connection();
    let moved = at_step(tx, read, step.step())?;
    let (kept, next) = (&moved.0, moved.1);
    if !kept.is_from_shelf() {
        return Err(refused(RequestRefusal::NotNow {
            step: step.step(),
            state: kept.state,
        }));
    }
    let reason = step
        .reason()
        .map(|reason| RequestField::Reason.said(reason))
        .transpose()
        .map_err(refused)?
        .unwrap_or_default();
    let mut said = reason.clone();
    if let CopyStep::Deliver { files } = step {
        said = delivered(connection, kept.id, files)?;
    }
    if matches!(next, RequestState::Refused | RequestState::Cancelled) {
        give_back(tx, kept.id, at)?;
    }
    now_is(connection, &moved, &reason, at.date())?;
    if let Some(patron) = moved.0.patron() {
        let told = (step.notice(), said.as_str());
        super::notices::tell_patron(connection, (moved.0.id, patron), told, at).map_err(storage)?;
    }
    Ok(moved.0.id)
}

/// Corrects what was described. The record it is in stays its own.
fn change(
    tx: &WriteTx<'_>,
    read: (RequestId, i64),
    details: &RequestDetails,
    (chapters, contents_only): (&str, bool),
) -> Result<RequestId, Failed> {
    let chapters = RequestField::Chapters.checked(chapters).map_err(refused)?;
    let request = super::requests::change(tx, read, details)?;
    tx.connection()
        .execute(
            "UPDATE article_copies SET chapters = ?2, contents_only = ?3 WHERE request_id = ?1",
            params![request.0, chapters, contents_only],
        )
        .map_err(storage)?;
    Ok(request)
}

/// Keeps where the files of a copy are, and gives them one in each line (item 16). One on
/// paper has none.
fn delivered(
    connection: &Connection,
    request: RequestId,
    files: &[String],
) -> Result<String, Failed> {
    let files = files_of(&files.join("\n")).map_err(not_copied)?.join("\n");
    connection
        .execute(
            "UPDATE article_copies SET files = ?2 WHERE request_id = ?1 AND format = 'file'",
            params![request.0, files],
        )
        .map(|kept| if kept > 0 { files } else { String::new() })
        .map_err(storage)
}

/// The patron wants it no more, which ends it at once (item 17).
fn give_up(
    tx: &WriteTx<'_>,
    patron: Option<PatronId>,
    request: RequestId,
    at: &Zoned,
) -> Result<RequestId, Failed> {
    let connection = tx.connection();
    let state = connection
        .prepare_cached(
            "SELECT state FROM interlibrary_requests
             WHERE id = ?1 AND patron_id = ?2 AND shelf = 1",
        )
        .and_then(|mut found| {
            found
                .query_row(params![request.0, patron.map(|patron| patron.0)], |row| {
                    state_at(row, 0)
                })
                .optional()
        })
        .map_err(storage)?
        .ok_or_else(|| refused(RequestRefusal::Unknown))?;
    let step = Step::Cancel;
    let what = (Direction::Shelf, RequestKind::Copy);
    let next =
        after(what, state, step).ok_or_else(|| refused(RequestRefusal::NotNow { step, state }))?;
    give_back(tx, request, at)?;
    let today = at.date().to_string();
    connection
        .execute(
            "UPDATE interlibrary_requests
             SET cancel_asked_on = ?2, state = ?3, finished_on = ?2, label = '',
                 public_label = '', row_version = row_version + 1
             WHERE id = ?1",
            params![request.0, today, next.as_str()],
        )
        .map_err(storage)?;
    Ok(request)
}

/// How many copies are open, for the page of the modules.
pub(super) fn open(connection: &Connection) -> rusqlite::Result<u64> {
    connection.query_row(
        "SELECT count(*) FROM interlibrary_requests WHERE finished_on IS NULL AND shelf = 1",
        [],
        |row| super::count_at(row, 0),
    )
}

fn unavailable(error: impl std::fmt::Display) -> RequestError {
    RequestError::Unavailable(error.to_string())
}

impl ArticleCopies for ElzevirStore {
    fn copy_queue(&self, query: &CopyQuery) -> Result<CopyQueue, RequestError> {
        self.readers()
            .read(|connection| copy_reads::queue(connection, query))
            .map_err(unavailable)
    }

    fn copy(&self, actor: StaffId, request: RequestId) -> Result<Option<CopyPage>, RequestError> {
        self.readers()
            .read(|connection| copy_reads::one(connection, actor, request))
            .map_err(unavailable)
    }

    fn own_copies(&self, patron: PatronId) -> Result<Vec<OwnCopy>, RequestError> {
        self.readers()
            .read(|connection| copy_reads::own(connection, patron))
            .map_err(|error: rusqlite::Error| unavailable(error))
    }

    fn copy_patron(&self, actor: StaffId, card: &str) -> Result<Option<PatronId>, RequestError> {
        self.readers()
            .read(|connection| super::request_reads::patron_of_card(connection, actor, card))
            .map_err(unavailable)
    }

    fn copy_host(&self, instance: InstanceId) -> Result<Option<InstanceId>, RequestError> {
        self.readers()
            .read(|connection| {
                if portal(connection)?.copies_follow_host().value {
                    copy_reads::host(connection, instance)
                } else {
                    Ok(None)
                }
            })
            .map_err(|error: rusqlite::Error| unavailable(error))
    }

    fn copy_links(
        &self,
        patron: Option<PatronId>,
        instances: &[InstanceId],
        in_results: bool,
    ) -> Result<HashSet<InstanceId>, RequestError> {
        self.readers()
            .read(|connection| {
                let choices = portal(connection)?;
                if in_results && choices.copies_link().value == CopyLink::Always {
                    return Ok(instances.iter().copied().collect());
                }
                let looked = Looked {
                    connection,
                    rules: &read_rules(connection)?,
                    policy: &crate::policy::circulation_policy(connection, &self.circulation)?,
                    choices: &choices,
                };
                let categories = match patron {
                    Some(patron) => who(connection, patron)?
                        .map(|who| who.category)
                        .into_iter()
                        .collect(),
                    None => categories(connection)?,
                };
                leading(&looked, &categories, instances)
            })
            .map_err(|error: rusqlite::Error| unavailable(error))
    }

    fn copy_offer(
        &self,
        patron: PatronId,
        instance: InstanceId,
        desk: Option<BranchId>,
        today: Date,
    ) -> Result<Option<CopyOffer>, RequestError> {
        self.readers()
            .read(|connection| {
                let Some(who) = who(connection, patron)? else {
                    return Ok(None);
                };
                let looked = Looked {
                    connection,
                    rules: &read_rules(connection)?,
                    policy: &crate::policy::circulation_policy(connection, &self.circulation)?,
                    choices: &portal(connection)?,
                };
                offer(&looked, (patron, &who), instance, (desk, today))
            })
            .map_err(|error: rusqlite::Error| unavailable(error))
    }

    fn write_copy(
        &self,
        actor: Option<StaffId>,
        command: CopyCommand,
    ) -> Result<RequestId, RequestError> {
        let command = WriteCommand::Interlibrary(InterlibraryCommand::Copy(command));
        let pending = match actor {
            Some(actor) => self.submit_as(actor.0, command),
            None => self.submit(command),
        }
        .map_err(|error| match error {
            SubmitError::Busy => RequestError::Busy,
            SubmitError::Closed => unavailable(error),
        })?;
        match pending.wait() {
            Ok(WriteOutput::Interlibrary(InterlibraryOutput::Copy(request))) => Ok(request),
            Ok(_) => Err(unavailable("another command's answer")),
            Err(CommandFailed::Rejected(WriteRefusal::Interlibrary(
                InterlibraryRefusal::Request(refusal),
            ))) => Err(refusal.into()),
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => {
                Err(RequestError::Denied)
            }
            Err(failure) => Err(unavailable(failure)),
        }
    }
}
