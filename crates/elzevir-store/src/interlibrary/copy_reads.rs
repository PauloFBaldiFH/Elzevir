// SPDX-License-Identifier: GPL-3.0-or-later
//! What the pages read of the copies from our own shelves
//! (docs/specs/circulation/article-copies.md, items 17, 20 and 21).

use elzevir_app::authority_duplicates::folded;
use elzevir_app::interlibrary::copies::{
    CopyKept, CopyPage, CopyQuery, CopyQueue, CopyRow, CopyShow, OwnCopy,
};
use elzevir_app::interlibrary::requests::{
    AskerSeen, REQUESTS_PAGE_SIZE, RequestDetails, RequestId, WorkAsked,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::article_copies::CopyFormat;
use elzevir_domain::catalog::{BranchId, InstanceId, Money};
use elzevir_domain::patron::PatronId;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use super::request_reads::{a_day_at, comments, day_at, patron_at, reach, state_at, unknown};
use crate::StoreError;
use crate::items_apart::kept_to_actor;
use crate::patron_sight::{branches, sight};

/// What [`row_at`] reads. `?1` is the branches whose patrons the account sees; the columns 6 to
/// 10 are those of [`patron_at`].
const ROW: &str = "SELECT r.id, r.state, r.title, r.author, b.name, r.asked_on, r.patron_id,
            coalesce(p.preferred_name, p.first_name), p.surname, p.cardnumber,
            ?1 IS NULL OR p.branch_id IN (SELECT value FROM json_each(?1)),
            c.instance_id, c.title, i.barcode, coalesce(i.call_number, ''), c.format,
            c.chapters, c.contents_only, c.files
     FROM interlibrary_requests r
     JOIN article_copies c ON c.request_id = r.id
     JOIN branches b ON b.id = r.branch_id
     LEFT JOIN items i ON i.id = c.item_id
     LEFT JOIN patrons p ON p.id = r.patron_id";

fn row_at(row: &Row<'_>) -> rusqlite::Result<CopyRow> {
    let format: String = row.get(15)?;
    let files: String = row.get(18)?;
    Ok(CopyRow {
        id: RequestId(row.get(0)?),
        state: state_at(row, 1)?,
        title: row.get(2)?,
        author: row.get(3)?,
        asker: patron_at(row)?,
        branch: row.get(4)?,
        asked_on: a_day_at(row, 5)?,
        kept: CopyKept {
            instance: row.get::<_, Option<i64>>(11)?.map(InstanceId),
            title: row.get(12)?,
            item: row.get::<_, Option<String>>(13)?.zip(row.get(14)?),
            format: CopyFormat::from_name(&format).ok_or_else(|| unknown(15, &format))?,
            chapters: row.get(16)?,
            contents_only: row.get(17)?,
            files: files.lines().map(ToOwned::to_owned).collect(),
        },
    })
}

/// The place of [`CopyShow`] a copy is at, as [`CopyShow::of`] says; a test compares the two.
const SHOW: &str = "CASE
        WHEN r.finished_on IS NOT NULL THEN 3
        WHEN r.state = 'asked' THEN 0
        WHEN r.state = 'approved' THEN 1
        ELSE 2 END";

/// Those of the words (`?2`, a JSON list), number (`?3`) or card (`?4`), branch (`?5`) and
/// branches of the account (`?6`) asked for. The card finds only who the account sees (`?1`).
/// The words are of the article and of the record.
const FILTERED: &str = "r.shelf = 1
     AND (NOT EXISTS (SELECT 1 FROM json_each(?2) w
                      WHERE instr(r.searched, w.value) = 0)
          OR r.id = ?3
          OR r.patron_id = (SELECT p.id FROM patrons p
              WHERE p.cardnumber = ?4 AND p.anonymized_at IS NULL
                AND (?1 IS NULL OR p.branch_id IN (SELECT value FROM json_each(?1)))))
     AND (?5 IS NULL OR r.branch_id = ?5)
     AND (?6 IS NULL OR r.branch_id IN (SELECT value FROM json_each(?6)))";

pub(super) fn queue(connection: &Connection, query: &CopyQuery) -> Result<CopyQueue, StoreError> {
    let actor = query.asked_by.0;
    let asked = query.words.trim();
    let words: Vec<String> = folded(asked)
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let words = serde_json::Value::from(words).to_string();
    let number: Option<i64> = asked.parse().ok();
    let card = (!asked.is_empty()).then_some(asked);
    let branch = query.branch.map(|branch| branch.0);
    let kept = branches(&kept_to_actor(connection, actor)?);
    let seen = branches(&sight(connection, actor)?);

    // `FILTERED`, `SHOW` and `ROW` are constants of this module, never external text.
    let mut counts = [0_u64; CopyShow::ALL.len()];
    let mut counted = connection.prepare_cached(&format!(
        "SELECT {SHOW}, count(*) FROM interlibrary_requests r WHERE {FILTERED} GROUP BY 1"
    ))?;
    for found in counted.query_map(params![seen, words, number, card, branch, kept], |row| {
        Ok((row.get::<_, i64>(0)?, super::count_at(row, 1)?))
    })? {
        let (place, count) = found?;
        if let Some(slot) = usize::try_from(place)
            .ok()
            .and_then(|at| counts.get_mut(at))
        {
            *slot = count;
        }
    }
    let place = query
        .show
        .and_then(|show| (0_i64..).zip(CopyShow::ALL).find(|(_, of)| *of == show))
        .map(|(place, _)| place);
    let page = |count: usize| i64::try_from(count).unwrap_or(i64::MAX);
    let rows = connection
        .prepare_cached(&format!(
            "{ROW} WHERE {FILTERED} AND CASE WHEN ?7 IS NULL THEN {SHOW} < 3 ELSE {SHOW} = ?7 END
             ORDER BY r.finished_on DESC, r.asked_on, r.id LIMIT ?8 OFFSET ?9"
        ))?
        .query_map(
            params![
                seen,
                words,
                number,
                card,
                branch,
                kept,
                place,
                page(REQUESTS_PAGE_SIZE),
                page(query.offset)
            ],
            row_at,
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(CopyQueue { counts, rows })
}

/// What a patron or the staff may write of a copy, and how it ended.
struct Written {
    details: RequestDetails,
    patron_note: String,
    reason: String,
    finished_on: Option<jiff::civil::Date>,
    from_portal: bool,
    row_version: i64,
}

fn written(connection: &Connection, request: RequestId) -> rusqlite::Result<Written> {
    connection
        .prepare_cached(
            "SELECT title, author, publisher, year, edition, number, container, volume, issue,
                    pages, branch_id, needed_by, note, patron_note, reason, finished_on,
                    from_portal, row_version
             FROM interlibrary_requests WHERE id = ?1",
        )?
        .query_row([request.0], |row| {
            Ok(Written {
                details: RequestDetails {
                    work: WorkAsked {
                        title: row.get(0)?,
                        author: row.get(1)?,
                        publisher: row.get(2)?,
                        year: row.get(3)?,
                        edition: row.get(4)?,
                        number: row.get(5)?,
                        container: row.get(6)?,
                        volume: row.get(7)?,
                        issue: row.get(8)?,
                        pages: row.get(9)?,
                    },
                    branch: BranchId(row.get(10)?),
                    needed_by: day_at(row, 11)?,
                    note: row.get(12)?,
                },
                patron_note: row.get(13)?,
                reason: row.get(14)?,
                finished_on: day_at(row, 15)?,
                from_portal: row.get(16)?,
                row_version: row.get(17)?,
            })
        })
}

pub(super) fn one(
    connection: &Connection,
    actor: StaffId,
    request: RequestId,
) -> Result<Option<CopyPage>, StoreError> {
    let seen = branches(&sight(connection, actor.0)?);
    let row = connection
        .prepare_cached(&format!("{ROW} WHERE r.id = ?2 AND r.shelf = 1"))?
        .query_row(params![seen, request.0], row_at)
        .optional()?;
    let Some(row) = row else {
        return Ok(None);
    };
    let written = written(connection, request)?;
    if !kept_to_actor(connection, actor.0)?.covers(written.details.branch) {
        return Ok(None);
    }
    // What was charged is of the account of a patron: for who sees them.
    let charges = if matches!(row.asker, AskerSeen::Patron { .. }) {
        super::costs::charges(connection, request)?
    } else {
        Vec::new()
    };
    Ok(Some(CopyPage {
        row,
        details: written.details,
        patron_note: written.patron_note,
        reason: written.reason,
        finished_on: written.finished_on,
        from_portal: written.from_portal,
        comments: comments(connection, request)?,
        terms: super::costs::terms(connection, request)?,
        charges,
        reach: reach(connection, request)?,
        row_version: written.row_version,
    }))
}

pub(super) fn own(connection: &Connection, patron: PatronId) -> rusqlite::Result<Vec<OwnCopy>> {
    let rows: Vec<CopyRow> = connection
        .prepare_cached(&format!(
            "{ROW} WHERE r.patron_id = ?2 AND r.shelf = 1
             ORDER BY r.finished_on IS NOT NULL, r.asked_on DESC, r.id DESC"
        ))?
        .query_map(params![rusqlite::types::Null, patron.0], row_at)?
        .collect::<rusqlite::Result<_>>()?;
    rows.into_iter()
        .map(|row| {
            let Written {
                mut details,
                patron_note,
                reason,
                ..
            } = written(connection, row.id)?;
            details.note = patron_note;
            let charges = super::costs::charges(connection, row.id)?;
            let sum = |part: fn(&_) -> Money| Money(charges.iter().map(|one| part(one).0).sum());
            Ok(OwnCopy {
                row,
                details,
                reason,
                charged: (!charges.is_empty())
                    .then(|| (sum(|charge| charge.amount), sum(|charge| charge.owed))),
            })
        })
        .collect()
}

/// The only record `instance` is a part of, when it has no Item of its own.
///
/// Koha: `Koha::Biblio::host_record`, and `opac-request-article.pl` with
/// `ArticleRequestsOpacHostRedirection`.
pub(super) fn host(
    connection: &Connection,
    instance: InstanceId,
) -> rusqlite::Result<Option<InstanceId>> {
    let hosts: Vec<i64> = connection
        .prepare_cached(
            "SELECT host_id FROM instance_hosts
             WHERE part_id = ?1 AND NOT EXISTS (SELECT 1 FROM items WHERE instance_id = ?1)
             UNION SELECT host_id FROM instance_parts
             WHERE part_id = ?1 AND NOT EXISTS (SELECT 1 FROM items WHERE instance_id = ?1)
             LIMIT 2",
        )?
        .query_map([instance.0], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(match hosts[..] {
        [host] => Some(InstanceId(host)),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_domain::interlibrary::{Direction, RequestKind, RequestState, Step, steps};

    #[test]
    fn a_copy_is_where_the_page_says_it_is() {
        let connection = Connection::open_in_memory().unwrap();
        for state in RequestState::ALL {
            let of_a_copy = state == RequestState::Asked
                || steps((Direction::Shelf, RequestKind::Copy), state).any(|s| s == Step::Cancel)
                || !state.is_open();
            if !of_a_copy {
                continue;
            }
            let ended = (!state.is_open()).then_some("2026-12-01");
            let at: i64 = connection
                .query_row(
                    &format!("SELECT {SHOW} FROM (SELECT ?1 AS state, ?2 AS finished_on) r"),
                    params![state.as_str(), ended],
                    |row| row.get(0),
                )
                .unwrap();
            let at = usize::try_from(at).unwrap();
            assert_eq!(CopyShow::ALL[at], CopyShow::of(state), "{state:?}");
        }
    }
}
