// SPDX-License-Identifier: GPL-3.0-or-later
//! Overdue notice rules, the queue of notices and what the sender reads from it
//! (docs/specs/circulation/notices.md).

use elzevir_app::registries::BranchContact;
use elzevir_domain::account::PaymentKind;
use elzevir_domain::booking::BookedPeriod;
use elzevir_domain::booking_notices::BookingNotice;
use elzevir_domain::policy::CirculationPolicy;
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use elzevir_app::account_messages::PaymentAbout;
use elzevir_app::circulation_rules::{CirculationOutput, NoticeRules, OverdueNoticeRule};
use elzevir_app::circulation_settings::Impact;
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::holds::PatronTold;
use elzevir_app::notice_center::{DailyRun, NoticeAsk, NoticesPage};
use elzevir_app::notices::{
    BookingAbout, CancelledHoldAbout, LoanNoteAbout, NoticeAbout, NoticeId, NoticeItem,
    NoticeOutcome, NoticeQueue, NoticeQueueError, OverdueReport, PassedOnReport, PendingNotice,
    PlacedHoldAbout, PostponedNotice, RequestAbout, SerialIssueAbout, SuggestionAbout,
    SuggestionHold, WorkAbout,
};
use elzevir_app::staff::StaffId;
use elzevir_app::tasks::{Task, Unread};
use elzevir_domain::auto_renewal::AutoRenewal;
use elzevir_domain::calendar::Calendar;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::due_notice::Transports as MessageBy;
use elzevir_domain::interlibrary_notices::RequestNotice;
use elzevir_domain::language::Language;
use elzevir_domain::notice::{
    NoticeLevel, NoticeSettings, OtherLoan, OverdueLevel, OverdueNoticeOf, OverdueRestrictionEnd,
    RestrictionEndFacts, Transport, Transports, checked_levels, ends_overdue_restriction,
    first_day_to_look_at, reached, transports,
};
use elzevir_domain::notice_text::{NoticeText, NoticeTextKind, checked_short_text, checked_text};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_domain::suspension::RestrictingNotice;
use elzevir_domain::suspension::RestrictionKind;
use elzevir_domain::work_notices::WorkNotice;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::account_messages::payment;
use crate::calendar::read_calendar;
use crate::circulation_rules::scope_exists;
use crate::hold_reminders::STILL_WAITS;
use crate::left_unread::LeftUnread;
use crate::notice_destinations::destinations;
use crate::restrictions::{lift, restrict_for_failed_notice, restrict_for_overdues};
use crate::{CommandFailed, ElzevirStore, StoreError};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Applies `circ.set_overdue_notice_rules`: the levels of the scope are replaced, and no
/// level removes the rule.
///
/// Koha: `tools/overduerules.pl`.
pub(crate) fn set_rule(connection: &Connection, rule: &OverdueNoticeRule) -> Applied {
    let levels = checked_levels(rule.levels.clone())
        .map_err(|error| CommandFailed::Rejected(WriteRefusal::Circulation(error.into())))?;
    scope_exists(
        connection,
        &RuleScopeKey {
            branch: rule.branch,
            category: Some(rule.category),
            policy: None,
        },
    )?;
    let branch = rule.branch.map(|id| id.0);
    connection
        .execute(
            "DELETE FROM overdue_notice_rules WHERE branch_id IS ?1 AND category_id = ?2",
            params![branch, rule.category.0],
        )
        .map_err(storage)?;
    for level in levels {
        connection
            .execute(
                "INSERT INTO overdue_notice_rules
                     (branch_id, category_id, level, delay, email, print, restricts)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    branch,
                    rule.category.0,
                    level.level.number(),
                    level.delay,
                    level.transports.email,
                    level.transports.print,
                    level.restrict
                ],
            )
            .map_err(storage)?;
    }
    Ok(WriteOutput::Circulation(
        CirculationOutput::OverdueNoticeRuleSet,
    ))
}

/// The name of the overdue notices' run in `daily_runs`.
pub(crate) const DAILY_RUN: &str = Task::OverdueNotices.as_str();

/// The levels of every rule, by branch (`None` for any branch) and patron category.
pub(crate) type Rules = HashMap<(Option<i64>, i64), Vec<OverdueLevel>>;

pub(crate) fn read_rules(connection: &Connection) -> rusqlite::Result<Rules> {
    let mut statement = connection.prepare(
        "SELECT branch_id, category_id, level, delay, email, print, restricts
         FROM overdue_notice_rules ORDER BY level",
    )?;
    let rows = statement.query_map([], |row| {
        let level = NoticeLevel::from_number(row.get(2)?).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(2, Type::Integer, "no such level".into())
        })?;
        let scope = (row.get(0)?, row.get(1)?);
        let level = OverdueLevel {
            level,
            delay: row.get(3)?,
            transports: Transports {
                email: row.get(4)?,
                print: row.get(5)?,
            },
            restrict: row.get(6)?,
        };
        Ok((scope, level))
    })?;
    let mut rules = Rules::new();
    for row in rows {
        let (scope, level) = row?;
        rules.entry(scope).or_default().push(level);
    }
    Ok(rules)
}

/// The library's text of each notice that has one.
pub(crate) fn notice_texts(
    connection: &Connection,
) -> rusqlite::Result<BTreeMap<NoticeTextKind, NoticeText>> {
    let mut statement = connection.prepare("SELECT kind, subject, body FROM notice_texts")?;
    statement
        .query_map([], |row| {
            let kind: String = row.get(0)?;
            let kind = NoticeTextKind::from_name(&kind).ok_or_else(|| {
                rusqlite::Error::FromSqlConversionFailure(0, Type::Text, "no such kind".into())
            })?;
            Ok((
                kind,
                NoticeText {
                    subject: row.get(1)?,
                    body: row.get(2)?,
                },
            ))
        })?
        .collect()
}

/// Every overdue notice rule, "any branch" first, the texts and the categories' message
/// preferences, for the notices screen.
pub(crate) fn notice_rules(connection: &Connection) -> rusqlite::Result<NoticeRules> {
    let mut overdue: Vec<OverdueNoticeRule> = read_rules(connection)?
        .into_iter()
        .map(|((branch, category), levels)| OverdueNoticeRule {
            branch: branch.map(BranchId),
            category: PatronCategoryId(category),
            levels,
            read: None,
        })
        .collect();
    overdue.sort_by_key(|rule| (rule.branch, rule.category));
    let texts = notice_texts(connection)?.into_iter().collect();
    let mut statement = connection.prepare("SELECT kind, body FROM notice_short_texts")?;
    let mut short_texts: Vec<(NoticeTextKind, String)> = statement
        .query_map([], |row| {
            let kind: String = row.get(0)?;
            let kind = NoticeTextKind::from_name(&kind).ok_or_else(|| {
                rusqlite::Error::FromSqlConversionFailure(0, Type::Text, "no such kind".into())
            })?;
            Ok((kind, row.get(1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    short_texts.sort_by_key(|(kind, _)| *kind);
    Ok(NoticeRules {
        overdue,
        texts,
        short_texts,
        other_texts: crate::notice_languages::texts(connection)?,
        other_short_texts: crate::notice_languages::short_texts(connection)?,
        branch_texts: crate::branch_notice_texts::texts(connection)?,
        branch_short_texts: crate::branch_notice_texts::short_texts(connection)?,
        due: crate::due_notices::of_categories(connection)?,
    })
}

/// Applies `circ.set_notice_text`: the library's text of a notice, or none for the built-in
/// one.
///
/// Koha: `tools/letter.pl`, which edits the `ODUE`, `ODUE2`, `ODUE3` and `HOLD` letters.
pub(crate) fn set_text(
    connection: &Connection,
    kind: NoticeTextKind,
    text: Option<NoticeText>,
) -> Applied {
    let text = text
        .map(|text| checked_text(kind, &text))
        .transpose()
        .map_err(|error| CommandFailed::Rejected(WriteRefusal::Circulation(error.into())))?;
    connection
        .execute("DELETE FROM notice_texts WHERE kind = ?1", [kind.as_str()])
        .map_err(storage)?;
    if let Some(text) = text {
        connection
            .execute(
                "INSERT INTO notice_texts (kind, subject, body) VALUES (?1, ?2, ?3)",
                params![kind.as_str(), text.subject, text.body],
            )
            .map_err(storage)?;
    }
    Ok(WriteOutput::Circulation(CirculationOutput::NoticeTextSet))
}

/// Applies `circ.migrate_koha_notice_texts`: each text from Koha's letters, for a notice
/// without library text; a notice that has one keeps it, so a second switch changes nothing
/// (docs/specs/migration/koha-cutover.md, item 9d).
pub(crate) fn migrate_koha_texts(
    connection: &Connection,
    texts: &[(NoticeTextKind, NoticeText)],
) -> Applied {
    let mut set = Vec::new();
    let mut kept = Vec::new();
    for (kind, text) in texts {
        let text = checked_text(*kind, text)
            .map_err(|error| CommandFailed::Rejected(WriteRefusal::Circulation(error.into())))?;
        let added = connection
            .execute(
                "INSERT INTO notice_texts (kind, subject, body) VALUES (?1, ?2, ?3)
                 ON CONFLICT (kind) DO NOTHING",
                params![kind.as_str(), text.subject, text.body],
            )
            .map_err(storage)?;
        if added == 0 {
            kept.push(*kind);
        } else {
            set.push(*kind);
        }
    }
    Ok(WriteOutput::Circulation(
        CirculationOutput::NoticeTextsSwitched { set, kept },
    ))
}

/// Applies `circ.set_short_notice_text`: the library's short text of a notice for the
/// phone, or none for the built-in one (docs/specs/circulation/message-preferences.md,
/// item 23).
pub(crate) fn set_short_text(
    connection: &Connection,
    kind: NoticeTextKind,
    text: Option<&str>,
) -> Applied {
    let text = text
        .map(|text| checked_short_text(kind, text))
        .transpose()
        .map_err(|error| CommandFailed::Rejected(WriteRefusal::Circulation(error.into())))?;
    connection
        .execute(
            "DELETE FROM notice_short_texts WHERE kind = ?1",
            [kind.as_str()],
        )
        .map_err(storage)?;
    if let Some(text) = text {
        connection
            .execute(
                "INSERT INTO notice_short_texts (kind, body) VALUES (?1, ?2)",
                params![kind.as_str(), text],
            )
            .map_err(storage)?;
    }
    Ok(WriteOutput::Circulation(CirculationOutput::NoticeTextSet))
}

/// The levels for a patron category at a branch: the branch's rules, or the rules of any
/// branch when the branch has none for any category.
///
/// Koha: `overdue_notices.pl` falls back on the default rules only when the branch has no
/// rule at all.
pub(crate) fn levels_for(rules: &Rules, branch: i64, category: i64) -> Option<&Vec<OverdueLevel>> {
    rules.get(&(deciding_branch(rules, branch), category))
}

/// Whose overdue rules count at `branch`: its own when it has any, otherwise those of any
/// branch.
fn deciding_branch(rules: &Rules, branch: i64) -> Option<i64> {
    rules
        .keys()
        .any(|(id, _)| *id == Some(branch))
        .then_some(branch)
}

/// A loan out whose Item is not lost.
struct LoanOut {
    patron: i64,
    /// The one its notice is of.
    branch: i64,
    category: i64,
    email: Option<String>,
    item: i64,
    due: Zoned,
}

/// The moment in column `index`.
fn moment(row: &Row<'_>, index: usize) -> rusqlite::Result<Zoned> {
    crate::renewals::zoned(&row.get::<_, String>(index)?, index)
}

/// Every loan out whose Item is not lost, with the branch its notice is of.
fn loans_out(
    connection: &Connection,
    of: OverdueNoticeOf,
    left: &mut LeftUnread,
) -> rusqlite::Result<Vec<LoanOut>> {
    let choice = crate::notice_destinations::notice_email(connection)?;
    let mut statement = connection.prepare(
        "SELECT l.patron_id,
                CASE ?1 WHEN 'item-homebranch' THEN i.home_branch
                        WHEN 'patron-homebranch' THEN p.branch_id
                        ELSE l.branch_id END,
                p.category_id, p.email, l.item_id, l.due, p.second_email, l.id
         FROM loans l JOIN items i ON i.id = l.item_id JOIN patrons p ON p.id = l.patron_id
         WHERE i.lost = 0
         ORDER BY l.patron_id, 2, l.id",
    )?;
    let read = |row: &Row<'_>| {
        let due = moment(row, 5)?;
        let (first, second): (Option<String>, Option<String>) = (row.get(3)?, row.get(6)?);
        Ok(LoanOut {
            patron: row.get(0)?,
            branch: row.get(1)?,
            category: row.get(2)?,
            email: choice.of(
                connection,
                PatronId(row.get(0)?),
                (first.as_deref(), second.as_deref()),
            )?,
            item: row.get(4)?,
            due,
        })
    };
    let mut rows = statement.query([of.koha_name()])?;
    let mut loans = Vec::new();
    while let Some(row) = rows.next()? {
        loans.extend(left.skip(Unread::Loan(row.get(7)?), read(row))?);
    }
    Ok(loans)
}

/// The Items of one notice, with their due dates, by patron, branch and level.
type Due = BTreeMap<(i64, i64, NoticeLevel), Vec<(i64, String)>>;

/// What one patron owes notices for: the category and the e-mail address.
type Patrons = HashMap<i64, (i64, Option<String>)>;

/// The highest level that restricts, by patron and branch of the notice.
type Restricting = BTreeMap<(i64, i64), NoticeLevel>;

/// What the run found to send.
#[derive(Default)]
struct Found {
    due: Due,
    patrons: Patrons,
    restricting: Restricting,
}

/// The loans of each patron, by the branch of the notice, that reached a level today or on a
/// day since `since` that no run looked at.
fn due_today(
    connection: &Connection,
    rules: &Rules,
    (since, today): (Date, Date),
    policy: &CirculationPolicy,
    left: &mut LeftUnread,
) -> rusqlite::Result<Found> {
    let settings: NoticeSettings = policy.notice();
    let mut calendars: HashMap<i64, Calendar> = HashMap::new();
    let mut found = Found::default();
    for loan in loans_out(connection, policy.overdue_notice_of().value, left)? {
        let Some(levels) = levels_for(rules, loan.branch, loan.category) else {
            continue;
        };
        let calendar = match calendars.entry(loan.branch) {
            Entry::Occupied(found) => found.into_mut(),
            Entry::Vacant(empty) => empty.insert(read_calendar(connection, loan.branch)?),
        };
        let days = (loan.due.date(), since, today);
        let Some(reached) = reached(levels, days, calendar, settings) else {
            continue;
        };
        let whose = (loan.patron, loan.branch);
        if let Some(level) = reached.restricts {
            let kept = found.restricting.entry(whose).or_insert(level);
            *kept = level.max(*kept);
        }
        found
            .patrons
            .insert(loan.patron, (loan.category, loan.email));
        found
            .due
            .entry((whose.0, whose.1, reached.level))
            .or_default()
            .push((loan.item, loan.due.to_string()));
    }
    Ok(found)
}

/// The day of the latest run of `name`, before today's is recorded. A day the store wrote is
/// always readable; anything else counts as no run.
pub(crate) fn last_run(connection: &Connection, name: &str) -> rusqlite::Result<Option<Date>> {
    let day: Option<String> = connection
        .query_row(
            "SELECT day FROM daily_runs WHERE name = ?1",
            [name],
            |row| row.get(0),
        )
        .optional()?;
    Ok(day.and_then(|day| day.parse().ok()))
}

/// Records that the daily run of `name` went through `today`; `false` when it already had.
///
/// Koha runs `overdue_notices.pl` once a day from cron; the server runs every hour, so a
/// restriction the staff lift during the day is not put back by the next run.
pub(crate) fn first_run_today(
    connection: &Connection,
    name: &str,
    today: Date,
) -> rusqlite::Result<bool> {
    let changed = connection.execute(
        "INSERT INTO daily_runs (name, day) VALUES (?1, ?2)
         ON CONFLICT (name) DO UPDATE SET day = excluded.day WHERE day <> excluded.day",
        params![name, today.to_string()],
    )?;
    Ok(changed > 0)
}

/// Applies `circ.queue_overdue_notices`, once a day: every patron with a loan exactly as
/// many days overdue as a level of the rule for the patron's category at the notice's branch
/// gets that level's notices, listing the loans of that branch as late, and is restricted
/// when the level says so. The days since the last run count too, one notice for each loan
/// (docs/specs/circulation/notices.md, item 10a). The library chooses which branch a notice is
/// of.
///
/// Koha: `misc/cronjobs/overdue_notices.pl -t`, with `OverdueNoticeFrom`.
pub(crate) fn queue_overdue_notices(
    connection: &Connection,
    at: &Zoned,
    policy: &CirculationPolicy,
) -> Applied {
    let today = at.date();
    let created_at = at.to_string();
    let mut queued = 0;
    let since = last_run(connection, DAILY_RUN).map_err(storage)?;
    if !first_run_today(connection, DAILY_RUN, today).map_err(storage)? {
        return Ok(WriteOutput::Circulation(
            CirculationOutput::OverdueNoticesQueued {
                queued,
                unread: Vec::new(),
            },
        ));
    }
    let mut left = LeftUnread::default();
    let rules = read_rules(connection).map_err(storage)?;
    let days = (first_day_to_look_at(today, since), today);
    let found = due_today(connection, &rules, days, policy, &mut left).map_err(storage)?;
    for ((patron, branch), level) in &found.restricting {
        let Some((category, _)) = found.patrons.get(patron) else {
            continue;
        };
        let by = RestrictingNotice {
            level: *level,
            rule: RuleScopeKey {
                branch: deciding_branch(&rules, *branch).map(BranchId),
                category: Some(PatronCategoryId(*category)),
                policy: None,
            },
        };
        restrict_for_overdues(connection, PatronId(*patron), by, &created_at).map_err(storage)?;
    }
    for ((patron, branch, level), items) in &found.due {
        let Some((category, email)) = found.patrons.get(patron) else {
            continue;
        };
        let email = email.as_deref();
        let Some(wanted) = levels_for(&rules, *branch, *category)
            .and_then(|levels| levels.iter().find(|found| found.level == *level))
        else {
            continue;
        };
        for transport in transports(wanted.transports, email.is_some()) {
            let notice = Notice {
                patron: *patron,
                branch: *branch,
                level: *level,
                transport: transport.as_str(),
                address: (transport == Transport::Email).then_some(email).flatten(),
            };
            if enqueue(connection, &notice, today, &created_at, items).map_err(storage)? {
                queued += 1;
            }
        }
    }
    Ok(WriteOutput::Circulation(
        CirculationOutput::OverdueNoticesQueued {
            queued,
            unread: left.into_vec(),
        },
    ))
}

/// Ends the restriction an overdue notice made when the library's choice says that the end
/// of a loan of `patron`, of `category`, ends it (docs/specs/circulation/notices.md, item 17a).
/// Each loan left counts by the rule that restricts at its own branch and by that branch's
/// calendar. Where only what would restrict keeps the restriction, a lost Item does not, one the
/// patron says was returned included: the notices leave it alone.
///
/// Koha: `C4::Circulation::MarkIssueReturned` with `AutoRemoveOverduesRestrictions`.
pub(crate) fn end_overdue_restriction(
    connection: &Connection,
    (patron, category): (i64, i64),
    now: &Zoned,
    policy: &CirculationPolicy,
) -> rusqlite::Result<()> {
    let choice = policy.overdue_restriction_end().value;
    let restricted: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM patron_restrictions
                         WHERE patron_id = ?1 AND kind = 'OVERDUES')",
        [patron],
        |row| row.get(0),
    )?;
    if choice == OverdueRestrictionEnd::Staff || !restricted {
        return Ok(());
    }
    let others = connection
        .prepare_cached(
            "SELECT l.due, l.branch_id FROM loans l JOIN items i ON i.id = l.item_id
             WHERE l.patron_id = ?1 AND (i.lost = 0 OR NOT ?2)",
        )?
        .query_map(
            params![patron, choice == OverdueRestrictionEnd::NothingRestricting],
            |row| Ok((moment(row, 0)?, row.get::<_, i64>(1)?)),
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let rules = read_rules(connection)?;
    let mut calendars: HashMap<i64, Calendar> = HashMap::new();
    for (_, branch) in &others {
        if let Entry::Vacant(empty) = calendars.entry(*branch) {
            empty.insert(read_calendar(connection, *branch)?);
        }
    }
    let others: Vec<OtherLoan<'_>> = others
        .iter()
        .filter_map(|(due, branch)| {
            Some(OtherLoan {
                due,
                levels: levels_for(&rules, *branch, category).map(Vec::as_slice),
                calendar: calendars.get(branch)?,
            })
        })
        .collect();
    let facts = RestrictionEndFacts {
        others: &others,
        now,
    };
    if ends_overdue_restriction(choice, &facts, policy.notice()) {
        lift(connection, PatronId(patron), RestrictionKind::Overdues)?;
    }
    Ok(())
}

/// One notice to queue.
struct Notice<'a> {
    patron: i64,
    branch: i64,
    level: NoticeLevel,
    transport: &'static str,
    address: Option<&'a str>,
}

/// Queues the notice with its Items, unless it is already queued today; whether it was.
fn enqueue(
    connection: &Connection,
    notice: &Notice<'_>,
    today: Date,
    created_at: &str,
    items: &[(i64, String)],
) -> rusqlite::Result<bool> {
    let inserted = connection.execute(
        "INSERT OR IGNORE INTO notices
             (patron_id, kind, level, branch_id, transport, to_address, day, created_at)
         VALUES (?1, 'OVERDUE', ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            notice.patron,
            notice.level.number(),
            notice.branch,
            notice.transport,
            notice.address,
            today.to_string(),
            created_at
        ],
    )?;
    if inserted == 0 {
        return Ok(false);
    }
    let id = connection.last_insert_rowid();
    for (item, due) in items {
        connection.execute(
            "INSERT INTO notice_items (notice_id, item_id, due) VALUES (?1, ?2, ?3)",
            params![id, item, due],
        )?;
    }
    Ok(true)
}

/// Applies `circ.mark_notice`: a pending notice becomes sent or failed. The reason of a
/// failure stays in the logged command (notices.md, item 44). One refused for now stays
/// pending, and `sent_at` keeps when that first happened (item 21b).
///
/// Koha: `C4::Letters::_set_message_status`.
pub(crate) fn mark(
    connection: &Connection,
    notice: NoticeId,
    outcome: NoticeOutcome,
    at: &Zoned,
) -> Applied {
    let marked: Option<(String, i64, String)> = connection
        .query_row(
            "UPDATE notices
                SET status = ?2,
                    sent_at = CASE ?2 WHEN 'pending' THEN coalesce(sent_at, ?3) ELSE ?3 END
             WHERE id = ?1 AND status = 'pending'
             RETURNING kind, patron_id, transport",
            params![notice.0, outcome.as_str(), at.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(storage)?;
    if let Some(copies) = outcome.copies() {
        if let Some((_, patron, _)) = marked.as_ref().filter(|(kind, _, transport)| {
            transport == Transport::Email.as_str() && goes_to_guarantors(kind)
        }) {
            crate::notice_destinations::record_guarantors(
                connection,
                notice.0,
                PatronId(*patron),
                copies,
            )
            .map_err(storage)?;
        }
        crate::hold_cancellation_notice::forget_sent(connection, notice).map_err(storage)?;
    }
    // The message to the library tells nothing about the patron's own address.
    let undelivered = marked
        .filter(|(kind, _, _)| {
            !NoticeTextKind::from_name(kind).is_some_and(NoticeTextKind::to_library)
        })
        .filter(|_| outcome.as_str() == "failed")
        .map(|(_, patron, _)| PatronId(patron));
    if let Some(patron) = undelivered.filter(|_| outcome.is_about_the_address()) {
        restrict_for_failed_notice(connection, patron, &at.to_string()).map_err(storage)?;
    }
    Ok(WriteOutput::Circulation(CirculationOutput::NoticeMarked {
        undelivered,
    }))
}

/// Whether a message of `kind` goes to the patron's guarantors too: one to a branch of the
/// library does not (docs/specs/circulation/guarantors.md, item 23).
fn goes_to_guarantors(kind: &str) -> bool {
    !NoticeTextKind::from_name(kind).is_some_and(NoticeTextKind::to_library)
}

/// SQL that says whether the notice `n` is still worth sending: a loan it lists is open with
/// the same due date, a loan asked back still is, the hold still waits, and its day has not
/// passed. Every other notice
/// tells what already happened, which stays so (docs/specs/circulation/notices.md, item 21a).
///
/// The day is the one of the latest run of the notices of the due date, which goes first
/// thing every day, so that no query reads the clock.
pub(crate) static STILL_TRUE: LazyLock<String> = LazyLock::new(|| {
    let today = format!(
        "coalesce((SELECT day FROM daily_runs WHERE name = '{}'), '')",
        Task::DueNotices.as_str()
    );
    format!(
        "(CASE
            WHEN n.kind = 'DUE' AND n.day < {today} THEN 0
            WHEN n.kind IN ('OVERDUE', 'ADVANCE', 'DUE') THEN EXISTS (
                SELECT 1 FROM notice_items x WHERE x.notice_id = n.id AND {LOAN_STILL_OUT}
                   AND (n.kind <> 'ADVANCE' OR substr(x.due, 1, 10) > {today}))
            WHEN n.kind = 'RETURN_RECALLED_ITEM' THEN EXISTS (
                SELECT 1 FROM notice_items x JOIN loans l ON l.item_id = x.item_id
                 WHERE x.notice_id = n.id AND l.patron_id = n.patron_id AND l.due = x.due
                   AND {})
            WHEN n.kind = 'HOLD' THEN coalesce(n.hold_until, '9999') >= {today} AND EXISTS (
                SELECT 1 FROM notice_items x JOIN holds h ON h.item_id = x.item_id
                 WHERE x.notice_id = n.id AND h.found = 'W' AND h.patron_id = n.patron_id
                   AND h.pickup_id = n.branch_id)
            WHEN n.kind = 'HOLD_REMINDER' THEN EXISTS (
                SELECT 1 FROM notice_items x JOIN holds h ON {STILL_WAITS}
                 WHERE x.notice_id = n.id)
            ELSE 1
         END)",
        crate::recalls::ASKED_BACK
    )
});

/// SQL that says whether the patron of the notice `n` still has the Item `x`, with the due
/// date the notice tells.
const LOAN_STILL_OUT: &str = "EXISTS (SELECT 1 FROM loans l
     WHERE l.item_id = x.item_id AND l.patron_id = n.patron_id AND l.due = x.due)";

/// Whether `notice` still tells something true, for the staff who send it again.
pub(crate) fn still_true(connection: &Connection, notice: NoticeId) -> rusqlite::Result<bool> {
    // Only the constant goes into the text; every value is bound.
    connection
        .prepare_cached(&format!(
            "SELECT {} FROM notices n WHERE n.id = ?1",
            *STILL_TRUE
        ))?
        .query_row([notice.0], |row| row.get(0))
}

/// The query of [`pending`].
fn pending_sql() -> String {
    let still_true = &*STILL_TRUE;
    // Only the constant goes into the text; every value is bound.
    format!(
        "SELECT n.id, n.to_address, coalesce(p.preferred_name, p.first_name), p.surname, b.name, b.email, n.level,
                n.hold_until, p.address, coalesce(bt.subject, t.subject, ''),
                coalesce(bt.body, t.body, bs.body, s.body), n.kind,
                coalesce(bt.kind, t.kind, bs.kind, s.kind) IS NOT NULL, l.chat_id, g.title, g.author,
                g.reason, a.title, a.issue, a.published, a.branch, n.expires,
                c.title, c.reason, p.cardnumber, q.title, q.pickup, o.title, o.barcode, o.note,
                coalesce(nullif(trim(p.email), ''), p.second_email), g.hold,
                p.notice_language, coalesce(bv.subject, v.subject, ''),
                coalesce(bv.body, v.body, bw.body, w.body), b.address, b.phone, b.url,
                u.request_id, u.title, u.author, u.said, n.patron_id,
                k.title, k.starts, k.ends, k.reason, wk.title, wk.said, wk.opens
         FROM notices n
         JOIN patrons p ON p.id = n.patron_id
         JOIN branches b ON b.id = n.branch_id
         LEFT JOIN notice_suggestions g ON g.notice_id = n.id
         LEFT JOIN notice_serial_issues a ON a.notice_id = n.id
         LEFT JOIN notice_cancelled_holds c ON c.notice_id = n.id
         LEFT JOIN notice_placed_holds q ON q.notice_id = n.id
         LEFT JOIN notice_loan_notes o ON o.notice_id = n.id
         LEFT JOIN notice_requests u ON u.notice_id = n.id
         LEFT JOIN notice_bookings k ON k.notice_id = n.id
         LEFT JOIN notice_works wk ON wk.notice_id = n.id
         LEFT JOIN notice_texts t
             ON n.transport <> 'mobile'
            AND t.kind = CASE n.kind WHEN 'OVERDUE' THEN 'OVERDUE' || n.level ELSE n.kind END
         LEFT JOIN telegram_links l
             ON n.transport = 'mobile' AND l.patron_id = n.patron_id AND l.number = n.to_address
         LEFT JOIN notice_short_texts s
             ON n.transport = 'mobile'
            AND s.kind = CASE n.kind WHEN 'OVERDUE' THEN 'OVERDUE' || n.level ELSE n.kind END
         LEFT JOIN notice_text_translations v
             ON n.transport <> 'mobile' AND v.language = p.notice_language
            AND v.kind = CASE n.kind WHEN 'OVERDUE' THEN 'OVERDUE' || n.level ELSE n.kind END
         LEFT JOIN notice_short_text_translations w
             ON n.transport = 'mobile' AND w.language = p.notice_language
            AND w.kind = CASE n.kind WHEN 'OVERDUE' THEN 'OVERDUE' || n.level ELSE n.kind END
         LEFT JOIN branch_notice_texts bt
             ON n.transport <> 'mobile' AND bt.branch_id = n.branch_id AND bt.language = ''
            AND bt.kind = CASE n.kind WHEN 'OVERDUE' THEN 'OVERDUE' || n.level ELSE n.kind END
         LEFT JOIN branch_notice_texts bv
             ON n.transport <> 'mobile' AND bv.branch_id = n.branch_id
            AND bv.language = p.notice_language
            AND bv.kind = CASE n.kind WHEN 'OVERDUE' THEN 'OVERDUE' || n.level ELSE n.kind END
         LEFT JOIN branch_notice_short_texts bs
             ON n.transport = 'mobile' AND bs.branch_id = n.branch_id AND bs.language = ''
            AND bs.kind = CASE n.kind WHEN 'OVERDUE' THEN 'OVERDUE' || n.level ELSE n.kind END
         LEFT JOIN branch_notice_short_texts bw
             ON n.transport = 'mobile' AND bw.branch_id = n.branch_id
            AND bw.language = p.notice_language
            AND bw.kind = CASE n.kind WHEN 'OVERDUE' THEN 'OVERDUE' || n.level ELSE n.kind END
         WHERE n.status = 'pending' AND n.transport = ?2
           AND (n.transport = 'print' OR n.to_address IS NOT NULL)
           AND {still_true}
           AND (?3 IS NULL OR p.branch_id IN (SELECT value FROM json_each(?3)))
           AND n.id > ?4 AND (?5 IS NULL OR (n.sent_at IS NOT NULL) = ?5)
         ORDER BY n.id LIMIT ?1"
    )
}

/// Which of the notices that wait [`pending`] reads.
#[derive(Clone, Copy)]
struct Waiting {
    /// Only those after this one.
    after: NoticeId,
    /// Only those refused for now already, or only the others; `None` for both.
    postponed: Option<bool>,
}

impl Waiting {
    /// Every one of them.
    const ALL: Self = Self {
        after: NoticeId(0),
        postponed: None,
    };
}

/// The oldest notices still pending by `transport`, at most `limit`, with their Items; an
/// e-mail notice only with its address, and each one only while what it tells is true
/// ([`STILL_TRUE`]).
fn pending(
    connection: &Connection,
    transport: Transport,
    sight: Option<&str>,
    waiting: Waiting,
    limit: usize,
) -> rusqlite::Result<Vec<PendingNotice>> {
    let mut statement = connection.prepare_cached(&pending_sql())?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let offered = crate::notice_languages::offered(connection)?;
    let addresses = crate::notice_destinations::notice_email(connection)?;
    let notices = statement
        .query_map(
            params![
                limit,
                transport.as_str(),
                sight,
                waiting.after.0,
                waiting.postponed
            ],
            |row| {
                let first: Option<String> = row.get(2)?;
                let surname: String = row.get(3)?;
                let kind: String = row.get(11)?;
                let kept = kept(connection, row, &kind)?;
                let (language, translation) = in_the_patrons_language(row, &kind, &offered)?;
                let about = about(&kind, row.get(6)?, row.get(7)?, kept).ok_or_else(|| {
                    rusqlite::Error::FromSqlConversionFailure(
                        6,
                        Type::Integer,
                        "no such notice".into(),
                    )
                })?;
                let to: Option<String> = row.get(1)?;
                let copies = if transport == Transport::Email && goes_to_guarantors(&kind) {
                    addresses.copies(connection, PatronId(row.get(42)?), to.as_deref())?
                } else {
                    Vec::new()
                };
                Ok(PendingNotice {
                    id: NoticeId(row.get(0)?),
                    to,
                    copies,
                    address: row
                        .get::<_, Option<String>>(8)?
                        .filter(|address| !address.trim().is_empty()),
                    name: first
                        .map_or_else(|| surname.clone(), |first| format!("{first} {surname}")),
                    library: row.get(4)?,
                    contact: BranchContact {
                        address: row.get(35)?,
                        phone: row.get(36)?,
                        email: row.get(5)?,
                        url: row.get(37)?,
                    },
                    // The branch answers the patron who wrote the note (loan-notes.md, item 9).
                    reply_to: row
                        .get::<_, Option<String>>(if kind == NoticeTextKind::LoanNote.as_str() {
                            30
                        } else {
                            5
                        })?
                        .filter(|email| !email.trim().is_empty()),
                    about,
                    items: Vec::new(),
                    left_out: 0,
                    chat: row.get(13)?,
                    // A notice to the phone carries the library's short text in the body.
                    text: if row.get(12)? {
                        Some(NoticeText {
                            subject: row.get(9)?,
                            body: row.get(10)?,
                        })
                    } else {
                        None
                    },
                    language,
                    translation,
                })
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    notices
        .into_iter()
        .map(|mut notice| {
            notice.items = notice_items(connection, notice.id)?;
            Ok(notice)
        })
        .collect()
}

/// What a notice keeps of what it is about, as it was when queued: a decision notice its
/// suggestion's title, author, reason and what it says of the hold, an alert its serial issue, the notice of an
/// enrolment that ends its last day, that of a cancelled hold its title and reason, that
/// of a hold placed its title and pickup branch, that of a note its loan and text, and a
/// receipt its payment; `None` for other notices. The card number is the patron's of now.
struct Kept {
    suggestion: (Option<String>, Option<String>, Option<String>),
    hold: Option<SuggestionHold>,
    serial: Option<SerialIssueAbout>,
    expires: Option<String>,
    cancelled: (Option<String>, Option<String>),
    placed: (Option<String>, Option<String>),
    loan_note: (Option<String>, Option<String>, Option<String>),
    request: Option<RequestAbout>,
    booking: Option<BookingAbout>,
    work: Option<WorkAbout>,
    card: String,
    payment: Option<PaymentAbout>,
}

/// What the notice of `row` keeps, for [`pending`].
fn kept(connection: &Connection, row: &Row<'_>, kind: &str) -> rusqlite::Result<Kept> {
    Ok(Kept {
        suggestion: (row.get(14)?, row.get(15)?, row.get(16)?),
        hold: row
            .get::<_, Option<String>>(31)?
            .as_deref()
            .and_then(SuggestionHold::from_name),
        serial: serial_issue(row.get(17)?, row.get(18)?, row.get(19)?, row.get(20)?),
        expires: row.get(21)?,
        cancelled: (row.get(22)?, row.get(23)?),
        card: row.get(24)?,
        placed: (row.get(25)?, row.get(26)?),
        loan_note: (row.get(27)?, row.get(28)?, row.get(29)?),
        request: match NoticeTextKind::from_name(kind) {
            Some(NoticeTextKind::Request(notice)) => request(row, notice)?,
            _ => None,
        },
        booking: match NoticeTextKind::from_name(kind) {
            Some(NoticeTextKind::Booking(notice)) => booking(row, notice)?,
            _ => None,
        },
        work: match NoticeTextKind::from_name(kind) {
            Some(NoticeTextKind::Work(notice)) => work(row, notice)?,
            _ => None,
        },
        payment: match NoticeTextKind::from_name(kind) {
            Some(NoticeTextKind::Payment) => {
                payment(connection, row.get(0)?, PaymentKind::Payment)?
            }
            Some(NoticeTextKind::Writeoff) => {
                payment(connection, row.get(0)?, PaymentKind::Writeoff)?
            }
            _ => None,
        },
    })
}

/// The request between libraries the message of `row` is about.
fn request(row: &Row<'_>, notice: RequestNotice) -> rusqlite::Result<Option<RequestAbout>> {
    let Some(number) = row.get(38)? else {
        return Ok(None);
    };
    Ok(Some(RequestAbout {
        notice,
        number,
        title: row.get(39)?,
        author: row.get(40)?,
        said: row.get(41)?,
        card: row.get(24)?,
    }))
}

/// The booking the message of `row` is about.
fn booking(row: &Row<'_>, notice: BookingNotice) -> rusqlite::Result<Option<BookingAbout>> {
    let Some(title) = row.get(43)? else {
        return Ok(None);
    };
    let moment = |at: usize| {
        row.get::<_, String>(at)?
            .parse()
            .map_err(|error: jiff::Error| {
                rusqlite::Error::FromSqlConversionFailure(at, Type::Text, error.into())
            })
    };
    Ok(Some(BookingAbout {
        notice,
        title,
        period: BookedPeriod {
            from: moment(44)?,
            to: moment(45)?,
        },
        reason: row.get(46)?,
    }))
}

/// The work sent to the repository the message of `row` is about.
fn work(row: &Row<'_>, notice: WorkNotice) -> rusqlite::Result<Option<WorkAbout>> {
    let Some(title) = row.get(47)? else {
        return Ok(None);
    };
    Ok(Some(WorkAbout {
        notice,
        title,
        said: row.get(48)?,
        // A day the store wrote is always readable.
        opens: row
            .get::<_, Option<String>>(49)?
            .and_then(|day| day.parse().ok()),
    }))
}

/// The language the patron of `row` reads their notices in, when the library still offers
/// it, and the library's text of this notice in it (notice-language.md, items 2 and 3).
fn in_the_patrons_language(
    row: &Row<'_>,
    kind: &str,
    offered: &[Language],
) -> rusqlite::Result<(Option<Language>, Option<NoticeText>)> {
    // What goes to the library is in the library's language.
    if NoticeTextKind::from_name(kind).is_some_and(NoticeTextKind::to_library) {
        return Ok((None, None));
    }
    let language = row
        .get::<_, Option<String>>(32)?
        .and_then(|tag| Language::from_tag(&tag))
        .filter(|language| offered.contains(language));
    let translated: Option<String> = row.get(34)?;
    let translation = match translated.filter(|_| language.is_some()) {
        Some(body) => Some(NoticeText {
            subject: row.get(33)?,
            body,
        }),
        None => None,
    };
    Ok((language, translation))
}

/// The serial issue an alert keeps, when the notice has one.
fn serial_issue(
    title: Option<String>,
    issue: Option<String>,
    published: Option<String>,
    branch: Option<String>,
) -> Option<SerialIssueAbout> {
    Some(SerialIssueAbout {
        title: title?,
        issue: issue?,
        // A day the store wrote is always readable; anything else counts as unknown.
        published: published.and_then(|day| day.parse().ok()),
        branch: branch?,
    })
}

/// What a stored notice is about: an overdue level, the last day of a waiting hold, loans
/// due soon or today, a decision on a purchase suggestion, or a new serial issue.
fn about(
    kind: &str,
    level: Option<i64>,
    hold_until: Option<String>,
    kept: Kept,
) -> Option<NoticeAbout> {
    match NoticeTextKind::from_name(kind) {
        Some(NoticeTextKind::Suggestion(decision)) => {
            let (title, author, reason) = kept.suggestion;
            return Some(NoticeAbout::Suggestion(SuggestionAbout {
                decision,
                title: title?,
                author,
                reason,
                hold: kept.hold,
            }));
        }
        Some(NoticeTextKind::SerialAlert) => return kept.serial.map(NoticeAbout::SerialIssue),
        Some(NoticeTextKind::EnrolmentEnding) => {
            let last_day = kept.expires?.parse().ok()?;
            return Some(NoticeAbout::EnrolmentEnding(last_day));
        }
        Some(NoticeTextKind::EnrolmentRenewed) => {
            let last_day = kept.expires?.parse().ok()?;
            return Some(NoticeAbout::EnrolmentRenewed(last_day));
        }
        Some(NoticeTextKind::HoldCancelled) => {
            let (title, reason) = kept.cancelled;
            return Some(NoticeAbout::HoldCancelled(CancelledHoldAbout {
                title: title?,
                reason: reason?,
            }));
        }
        Some(kind @ (NoticeTextKind::HoldPlaced | NoticeTextKind::HoldPlacedToLibrary)) => {
            let (title, pickup) = kept.placed;
            return Some(NoticeAbout::HoldPlaced(PlacedHoldAbout {
                to_library: kind == NoticeTextKind::HoldPlacedToLibrary,
                title: title?,
                pickup: pickup?,
                card: kept.card,
            }));
        }
        Some(NoticeTextKind::LoanNote) => {
            let (title, barcode, note) = kept.loan_note;
            return Some(NoticeAbout::LoanNote(LoanNoteAbout {
                title: title?,
                barcode: barcode?,
                note: note?,
            }));
        }
        Some(NoticeTextKind::Request(_)) => return kept.request.map(NoticeAbout::Request),
        Some(NoticeTextKind::Booking(_)) => return kept.booking.map(NoticeAbout::Booking),
        Some(NoticeTextKind::Work(_)) => return kept.work.map(NoticeAbout::Work),
        Some(NoticeTextKind::Renewed) => return Some(NoticeAbout::Renewed),
        Some(NoticeTextKind::AskedBack) => return Some(NoticeAbout::AskedBack),
        Some(NoticeTextKind::Welcome) => return Some(NoticeAbout::Welcome(kept.card)),
        Some(NoticeTextKind::PasswordChange) => return Some(NoticeAbout::PasswordChange),
        Some(NoticeTextKind::Payment | NoticeTextKind::Writeoff) => {
            return kept.payment.map(NoticeAbout::Payment);
        }
        _ => {}
    }
    match (kind, level, hold_until) {
        ("OVERDUE", Some(level), None) => NoticeLevel::from_number(level).map(NoticeAbout::Overdue),
        ("HOLD", None, Some(until)) => until.parse().ok().map(NoticeAbout::HoldWaiting),
        ("HOLD_REMINDER", None, Some(until)) => until.parse().ok().map(NoticeAbout::HoldReminder),
        ("ADVANCE", None, None) => Some(NoticeAbout::Advance),
        ("DUE", None, None) => Some(NoticeAbout::Due),
        ("RENEWAL", None, None) => Some(NoticeAbout::AutoRenewal),
        ("CHECKOUT", None, None) => Some(NoticeAbout::Checkout),
        ("CHECKIN", None, None) => Some(NoticeAbout::Checkin),
        _ => None,
    }
}

/// Cuts a printed overdue notice to `most` Items, the longest overdue staying, and says how
/// many were left out; zero keeps them all, and other notices are not cut
/// (docs/specs/circulation/notices.md, items 33a and 33b).
///
/// Koha: `misc/cronjobs/overdue_notices.pl`, `PrintNoticesMaxLines`.
fn shorten(notice: &mut PendingNotice, most: u32) {
    let most = usize::try_from(most).unwrap_or(usize::MAX);
    if most == 0 || !matches!(notice.about, NoticeAbout::Overdue(_)) {
        return;
    }
    let left_out = notice.items.len().saturating_sub(most);
    notice.items.truncate(most);
    notice.left_out = u64::try_from(left_out).unwrap_or(u64::MAX);
}

/// The printed overdue notices still pending, and how many list more than `most` Items.
pub(crate) fn prints_shortened(connection: &Connection, most: u32) -> rusqlite::Result<Impact> {
    connection.query_row(
        "SELECT count(*), count(*) FILTER (WHERE ?1 > 0 AND items > ?1)
           FROM (SELECT (SELECT count(*) FROM notice_items x WHERE x.notice_id = n.id) AS items
                   FROM notices n
                  WHERE n.status = 'pending' AND n.transport = 'print' AND n.kind = 'OVERDUE')",
        [most],
        |row| {
            Ok(Impact::PrintsShortened {
                waiting: row.get::<_, u32>(0)?.into(),
                shortened: row.get::<_, u32>(1)?.into(),
            })
        },
    )
}

/// The Items of a notice; of a hold reminder, those whose hold still waits as it tells, and of
/// a notice of the due date, those the patron still has.
fn notice_items(connection: &Connection, notice: NoticeId) -> rusqlite::Result<Vec<NoticeItem>> {
    let mut statement = connection.prepare_cached(&format!(
        "SELECT coalesce(i.barcode, ''), t.title, x.due, x.renewal,
                (SELECT k.name FROM holds h JOIN branch_desks k ON k.id = h.branch_desk_id
                 WHERE n.kind IN ('HOLD', 'HOLD_REMINDER') AND h.item_id = x.item_id
                   AND h.found = 'W' AND h.patron_id = n.patron_id)
         FROM notice_items x
         JOIN notices n ON n.id = x.notice_id
         JOIN items i ON i.id = x.item_id
         JOIN instances t ON t.id = i.instance_id
         WHERE x.notice_id = ?1
           AND (n.kind <> 'HOLD_REMINDER' OR EXISTS (SELECT 1 FROM holds h WHERE {STILL_WAITS}))
           AND (n.kind NOT IN ('OVERDUE', 'ADVANCE', 'DUE') OR {LOAN_STILL_OUT})
         ORDER BY x.due, i.barcode"
    ))?;
    statement
        .query_map([notice.0], |row| {
            let due: Option<String> = row.get(2)?;
            let due = due
                .map(|due| elzevir_domain::moment::stored(&due))
                .transpose()
                .map_err(|error: jiff::Error| {
                    rusqlite::Error::FromSqlConversionFailure(2, Type::Text, error.into())
                })?;
            let renewal: Option<String> = row.get(3)?;
            let renewal = renewal
                .map(|code| {
                    AutoRenewal::from_code(&code).ok_or_else(|| {
                        rusqlite::Error::FromSqlConversionFailure(
                            3,
                            Type::Text,
                            format!("no such renewal result: {code}").into(),
                        )
                    })
                })
                .transpose()?;
            Ok(NoticeItem {
                barcode: row.get(0)?,
                title: row.get(1)?,
                due,
                renewal,
                desk: row.get(4)?,
            })
        })?
        .collect()
}

/// The notices by `transport` that were refused for now, with what [`NoticeQueue::postponed`]
/// says of each.
fn postponed(
    connection: &Connection,
    transport: Transport,
    after: NoticeId,
    limit: usize,
) -> rusqlite::Result<Vec<PostponedNotice>> {
    let which = Waiting {
        after,
        postponed: Some(true),
    };
    let notices = pending(connection, transport, None, which, limit)?;
    if notices.is_empty() {
        return Ok(Vec::new());
    }
    let last_sent: Option<String> = connection
        .prepare_cached(LAST_SENT)?
        .query_row([transport.as_str()], |row| row.get(0))?;
    let mut first_refused =
        connection.prepare_cached("SELECT sent_at FROM notices WHERE id = ?1")?;
    notices
        .into_iter()
        .map(|notice| {
            let since: String = first_refused.query_row([notice.id.0], |row| row.get(0))?;
            Ok(PostponedNotice {
                others_went: last_sent.as_ref().is_some_and(|last| *last > since),
                since: elzevir_domain::moment::stored(&since).map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(0, Type::Text, error.into())
                })?,
                notice,
            })
        })
        .collect()
}

/// When a notice of the transport `?1` last went out. Every moment is written in the
/// library's time zone, so that the text compares as the time does.
pub(crate) const LAST_SENT: &str =
    "SELECT max(sent_at) FROM notices WHERE transport = ?1 AND status = 'sent'";

impl NoticeQueue for ElzevirStore {
    fn fresh(
        &self,
        transport: Transport,
        after: NoticeId,
        limit: usize,
    ) -> Result<Vec<PendingNotice>, NoticeQueueError> {
        let which = Waiting {
            after,
            postponed: Some(false),
        };
        self.readers()
            .read(|c| pending(c, transport, None, which, limit))
            .map_err(|error| NoticeQueueError(error.to_string()))
    }

    fn postponed(
        &self,
        transport: Transport,
        after: NoticeId,
        limit: usize,
    ) -> Result<Vec<PostponedNotice>, NoticeQueueError> {
        self.readers()
            .read(|c| postponed(c, transport, after, limit))
            .map_err(|error| NoticeQueueError(error.to_string()))
    }

    fn times_sent_again(&self, notice: NoticeId) -> Result<u64, NoticeQueueError> {
        self.readers()
            .read(|c| crate::notice_center::times_sent_again(c, notice))
            .map_err(|error: rusqlite::Error| NoticeQueueError(error.to_string()))
    }

    fn failed_by_the_library(
        &self,
        actor: StaffId,
        ask: &NoticeAsk,
        since: Date,
    ) -> Result<Vec<NoticeId>, NoticeQueueError> {
        self.readers()
            .read(|c| {
                let sight = crate::patron_sight::seen_by(c, actor)?;
                let failed =
                    crate::notice_center::failed_by_the_library(c, sight.as_deref(), ask, since)?;
                Ok(failed)
            })
            .map_err(|error: StoreError| NoticeQueueError(error.to_string()))
    }

    fn pending_emails(&self, limit: usize) -> Result<Vec<PendingNotice>, NoticeQueueError> {
        self.readers()
            .read(|c| pending(c, Transport::Email, None, Waiting::ALL, limit))
            .map_err(|error| NoticeQueueError(error.to_string()))
    }

    fn pending_prints(
        &self,
        actor: StaffId,
        limit: usize,
    ) -> Result<Vec<PendingNotice>, NoticeQueueError> {
        self.readers()
            .read(|c| {
                let most = crate::policy::circulation_policy(c, &self.circulation)?
                    .print_notices_max_lines()
                    .value;
                let sight = crate::patron_sight::seen_by(c, actor)?;
                let mut notices =
                    pending(c, Transport::Print, sight.as_deref(), Waiting::ALL, limit)?;
                for notice in &mut notices {
                    shorten(notice, most);
                }
                Ok::<_, StoreError>(notices)
            })
            .map_err(|error| NoticeQueueError(error.to_string()))
    }

    fn overdue_reports(&self, today: Date) -> Result<Vec<OverdueReport>, NoticeQueueError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::overdue_reports::waiting(c, &policy, today)
            })
            .map_err(|error: rusqlite::Error| NoticeQueueError(error.to_string()))
    }

    fn passed_on_reports(&self) -> Result<Vec<PassedOnReport>, NoticeQueueError> {
        self.readers()
            .read(crate::waiting_holds::passed_on_to_tell)
            .map_err(|error: rusqlite::Error| NoticeQueueError(error.to_string()))
    }

    fn pending_mobiles(&self, limit: usize) -> Result<Vec<PendingNotice>, NoticeQueueError> {
        self.readers()
            .read(|c| pending(c, Transport::Mobile, None, Waiting::ALL, limit))
            .map_err(|error| NoticeQueueError(error.to_string()))
    }

    fn telegram_offset(&self) -> Result<i64, NoticeQueueError> {
        self.readers()
            .read(crate::telegram::next_update)
            .map_err(|error| NoticeQueueError(error.to_string()))
    }

    fn center(&self, actor: StaffId, ask: &NoticeAsk) -> Result<NoticesPage, NoticeQueueError> {
        self.readers()
            .read(|c| {
                let sight = crate::patron_sight::seen_by(c, actor)?;
                Ok(crate::notice_center::center(c, sight.as_deref(), ask)?)
            })
            .map_err(|error: StoreError| NoticeQueueError(error.to_string()))
    }

    fn runs(&self) -> Result<Vec<DailyRun>, NoticeQueueError> {
        self.readers()
            .read(crate::notice_center::runs)
            .map_err(|error| NoticeQueueError(error.to_string()))
    }
}

/// A hold now waiting at its pickup branch, for its notice.
pub(crate) struct WaitingHold {
    /// Whose it is.
    pub(crate) patron: PatronId,
    /// Where it waits.
    pub(crate) pickup: BranchId,
    /// The Item set aside.
    pub(crate) item: i64,
    /// Its last day to be picked up.
    pub(crate) until: Date,
}

/// Queues the notice of a hold that has just started waiting, by the patron's "hold
/// waiting" preference: each transport the patron can get, and one printed notice in place
/// of those the patron cannot (docs/specs/circulation/message-preferences.md, item 7).
///
/// Koha: `C4::Reserves::_koha_notify_reserve`, called by `ModReserveAffect` unless the hold
/// was already waiting.
///
/// How the patron is told: not at all when the patron takes no "hold waiting" notice.
pub(crate) fn queue_hold_notice(
    connection: &Connection,
    hold: &WaitingHold,
    at: &Zoned,
) -> rusqlite::Result<PatronTold> {
    let wanted: Option<(bool, bool)> = connection
        .query_row(
            "SELECT email, sms FROM due_notice_preferences
             WHERE patron_id = ?1 AND kind = 'HOLD'",
            [hold.patron.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((email, sms)) = wanted else {
        return Ok(PatronTold::Nothing);
    };
    let mut printed = false;
    let mut told = PatronTold::Nothing;
    for (transport, to) in destinations(connection, hold.patron, MessageBy { email, sms })? {
        let transport = match to {
            Some(_) => transport,
            None if !printed => {
                printed = true;
                Transport::Print
            }
            None => continue,
        };
        connection.execute(
            "INSERT INTO notices (patron_id, kind, branch_id, transport, to_address, day,
                                  created_at, hold_until)
             VALUES (?1, 'HOLD', ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                hold.patron.0,
                hold.pickup.0,
                transport.as_str(),
                to,
                at.date().to_string(),
                at.to_string(),
                hold.until.to_string()
            ],
        )?;
        connection.execute(
            "INSERT INTO notice_items (notice_id, item_id, due) VALUES (?1, ?2, NULL)",
            params![connection.last_insert_rowid(), hold.item],
        )?;
        told = match (transport, told) {
            (Transport::Print, PatronTold::Nothing) => PatronTold::Paper,
            (Transport::Print, before) => before,
            _ => PatronTold::Message,
        };
    }
    Ok(told)
}
