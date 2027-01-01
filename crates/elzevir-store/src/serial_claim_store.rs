// SPDX-License-Identifier: GPL-3.0-or-later
//! Claims of late and missing issues (docs/specs/serials/late-issues.md, items 10 to 16):
//! the vendors and issues the claims page lists, and the record of a claim whose e-mail
//! went.

use std::collections::BTreeSet;

use elzevir_app::serial_claims::{
    ClaimLine, ClaimRecord, ClaimRecorded, ClaimRefusal, ClaimVendor, MAX_CLAIMED, SerialClaims,
};
use elzevir_app::serial_issues::{IssueId, IssueRefusal, IssuesError};
use elzevir_app::serials::PatternId;
use elzevir_app::subscriptions::{SubscriptionId, SubscriptionLanguage};
use elzevir_app::vendors::VendorId;
use elzevir_domain::notice_text::{NoticeText, NoticeTextKind};
use elzevir_domain::serial::numbering::FactoryPattern;
use elzevir_domain::serial::receiving::{IssueState, is_claimable, makes_next};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use super::{
    Failed, ISSUE_COLUMNS, Receiving, issue, optional_date, refused, storage, unavailable,
};
use crate::ElzevirStore;
use crate::subscription_reads::{date, issns_of};

/// The issues that may be claimable: of open subscriptions that name a vendor, in a state
/// item 10 may accept, by title, then planned date, then number. `is_claimable` then
/// checks an expected issue's date.
///
/// Koha: `C4::Serials::GetLateOrMissingIssues`, `GetSuppliersWithLateIssues`
const CANDIDATES: &str = "SELECT i.id, v.vendor_id
     FROM serial_issues i
     JOIN subscriptions s ON s.id = i.subscription_id
     JOIN subscription_vendors v ON v.subscription_id = s.id
     JOIN instances n ON n.id = s.instance_id
     JOIN works w ON w.id = n.work_id
     WHERE s.closed = 0
       AND i.status IN ('expected', 'late', 'claimed', 'missing', 'missing_never_received',
                        'missing_sold_out', 'missing_damaged', 'missing_lost')
       AND (?1 IS NULL OR v.vendor_id = ?1)
     ORDER BY w.sort_key, n.title COLLATE NAMES, i.planned IS NULL, i.planned, i.id";

/// One candidate issue with what the page shows of it and its subscription.
fn line(connection: &Connection, id: IssueId) -> rusqlite::Result<ClaimLine> {
    let stored = connection.query_row(&format!("{ISSUE_COLUMNS} WHERE id = ?1"), [id.0], issue)?;
    connection.query_row(
        "SELECT i.subscription_id, s.pattern_id, s.language, n.title, b.name, i.claims,
                i.claimed_on, s.instance_id, s.first_issue
         FROM serial_issues i
         JOIN subscriptions s ON s.id = i.subscription_id
         JOIN instances n ON n.id = s.instance_id
         JOIN branches b ON b.id = s.branch_id
         WHERE i.id = ?1",
        [id.0],
        |row| {
            let language: Option<String> = row.get(2)?;
            Ok(ClaimLine {
                issue: stored.clone(),
                subscription: SubscriptionId(row.get(0)?),
                pattern: PatternId(row.get(1)?),
                language: language.as_deref().and_then(SubscriptionLanguage::from_tag),
                first_issue: date(row, 8)?,
                title: row.get(3)?,
                issns: issns_of(connection, elzevir_domain::catalog::InstanceId(row.get(7)?))?,
                branch: row.get(4)?,
                claims: row.get(5)?,
                claimed_on: optional_date(row, 6)?,
            })
        },
    )
}

/// The claimable issues `today`, of `vendor` or of every vendor, with each one's vendor.
fn claimable_lines(
    connection: &Connection,
    vendor: Option<VendorId>,
    today: Date,
) -> rusqlite::Result<Vec<(VendorId, ClaimLine)>> {
    let mut statement = connection.prepare_cached(CANDIDATES)?;
    let ids = statement
        .query_map([vendor.map(|vendor| vendor.0)], |row| {
            Ok((IssueId(row.get(0)?), VendorId(row.get(1)?)))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut lines = Vec::with_capacity(ids.len());
    for (id, vendor) in ids {
        let line = line(connection, id)?;
        if is_claimable(line.issue.state, line.issue.planned, today) {
            lines.push((vendor, line));
        }
    }
    Ok(lines)
}

/// The vendors with claimable issues `today`, by name, with how many (item 11).
fn claim_vendors(connection: &Connection, today: Date) -> rusqlite::Result<Vec<ClaimVendor>> {
    let lines = claimable_lines(connection, None, today)?;
    let mut statement = connection
        .prepare_cached("SELECT id, name FROM vendors ORDER BY name COLLATE NAMES, id")?;
    let vendors = statement
        .query_map([], |row| {
            Ok((VendorId(row.get(0)?), row.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(vendors
        .into_iter()
        .filter_map(|(vendor, name)| {
            let issues = lines.iter().filter(|(of, _)| *of == vendor).count();
            (issues > 0).then_some(ClaimVendor {
                vendor,
                name,
                issues,
            })
        })
        .collect())
}

impl SerialClaims for ElzevirStore {
    fn claim_vendors(&self, today: Date) -> Result<Vec<ClaimVendor>, IssuesError> {
        self.readers()
            .read(|connection| claim_vendors(connection, today))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn claimable(&self, vendor: VendorId, today: Date) -> Result<Vec<ClaimLine>, IssuesError> {
        self.readers()
            .read(|connection| {
                claimable_lines(connection, Some(vendor), today)
                    .map(|lines| lines.into_iter().map(|(_, line)| line).collect())
            })
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn claim_text(&self) -> Result<Option<NoticeText>, IssuesError> {
        self.readers()
            .read(|connection| {
                connection
                    .query_row(
                        "SELECT subject, body FROM notice_texts WHERE kind = ?1",
                        [NoticeTextKind::Claim.as_str()],
                        |row| {
                            Ok(NoticeText {
                                subject: row.get(0)?,
                                body: row.get(1)?,
                            })
                        },
                    )
                    .optional()
            })
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }
}

/// Where an issue of the claim belongs: its subscription, whether it is closed, and the
/// subscription's language and factory pattern, to read numbers staff did not type.
struct Owner {
    subscription: SubscriptionId,
    closed: bool,
    language: Option<SubscriptionLanguage>,
    factory: Option<FactoryPattern>,
}

/// Checks the claim's list and finds each issue's subscription; refuses an unknown
/// vendor or issue, an issue of another vendor, an empty, repeated or too long list
/// (item 16).
fn owners(connection: &Connection, record: &ClaimRecord) -> Result<Vec<Owner>, Failed> {
    if record.issues.is_empty() {
        return Err(refused(IssueRefusal::Empty));
    }
    if record.issues.len() > MAX_CLAIMED {
        return Err(refused(IssueRefusal::Claim(ClaimRefusal::TooMany)));
    }
    let known: Option<i64> = connection
        .query_row(
            "SELECT id FROM vendors WHERE id = ?1",
            [record.vendor.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    if known.is_none() {
        return Err(refused(IssueRefusal::Claim(ClaimRefusal::UnknownVendor)));
    }
    let mut seen = BTreeSet::new();
    let mut owners = Vec::with_capacity(record.issues.len());
    for id in &record.issues {
        if !seen.insert(*id) {
            return Err(refused(IssueRefusal::Repeated(*id)));
        }
        let found = connection
            .query_row(
                "SELECT i.subscription_id, v.vendor_id, s.closed, s.language, p.factory,
                        p.formula IS NULL
                 FROM serial_issues i
                 JOIN subscriptions s ON s.id = i.subscription_id
                 JOIN serial_patterns p ON p.id = s.pattern_id
                 LEFT JOIN subscription_vendors v ON v.subscription_id = s.id
                 WHERE i.id = ?1",
                [id.0],
                |row| {
                    let language: Option<String> = row.get(3)?;
                    let factory: Option<String> = row.get(4)?;
                    let factory_formula: bool = row.get(5)?;
                    Ok((
                        row.get::<_, Option<i64>>(1)?,
                        Owner {
                            subscription: SubscriptionId(row.get(0)?),
                            closed: row.get(2)?,
                            language: language.as_deref().and_then(SubscriptionLanguage::from_tag),
                            factory: factory
                                .as_deref()
                                .and_then(FactoryPattern::from_key)
                                .filter(|_| factory_formula),
                        },
                    ))
                },
            )
            .optional()
            .map_err(storage)?;
        let Some((vendor, owner)) = found else {
            return Err(refused(IssueRefusal::UnknownIssue(*id)));
        };
        if vendor != Some(record.vendor.0) {
            return Err(refused(IssueRefusal::Claim(ClaimRefusal::OtherVendor(*id))));
        }
        owners.push(owner);
    }
    Ok(owners)
}

/// Counts, dates and marks claimed issue `id` when it is still claimable; `false` when it
/// is not, so it is left as it was (items 13 and 14).
///
/// Koha: `C4::Serials::updateClaim`, `ModSerialStatus`
fn claim_one(
    connection: &Connection,
    id: IssueId,
    owner: &Owner,
    record: &ClaimRecord,
) -> Result<bool, Failed> {
    if owner.closed {
        return Ok(false);
    }
    let receiving = Receiving::open(connection, owner.subscription)?;
    let stored = receiving.stored(id)?;
    if !is_claimable(stored.state, stored.planned, record.today) {
        return Ok(false);
    }
    let numbering = record.numbering.numbering(owner.language, owner.factory);
    let shown = numbering.pattern(&receiving.pattern);
    let number = receiving.number_of(&stored, &shown, &numbering);
    let lists = receiving
        .lists()?
        .after_change(&number, stored.state, IssueState::Claimed);
    connection
        .execute(
            "UPDATE serial_issues SET status = 'claimed', claims = claims + 1,
                 claimed_on = ?2, row_version = row_version + 1
             WHERE id = ?1",
            params![id.0, record.today.to_string()],
        )
        .map_err(storage)?;
    if makes_next(stored.state, IssueState::Claimed, false) {
        let note = stored.note.as_deref().filter(|_| record.carry_notes);
        receiving.add_next(stored.published, 0, note)?;
    }
    receiving.write_lists(&lists)?;
    Ok(true)
}

/// Records a claim whose e-mail went (items 13 and 14).
pub(super) fn record(
    connection: &Connection,
    record: &ClaimRecord,
) -> Result<ClaimRecorded, Failed> {
    let owners = owners(connection, record)?;
    let mut recorded = ClaimRecorded::default();
    for (id, owner) in record.issues.iter().zip(&owners) {
        if claim_one(connection, *id, owner, record)? {
            recorded.claimed.push(*id);
        } else {
            recorded.kept.push(*id);
        }
    }
    Ok(recorded)
}
