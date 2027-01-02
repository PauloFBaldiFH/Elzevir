// SPDX-License-Identifier: GPL-3.0-or-later
//! The copies of articles of Koha, written once each
//! (docs/specs/circulation/article-copies.md, item 26).

use elzevir_app::koha_migration::KohaCopy;
use elzevir_domain::account::DebitType;
use elzevir_domain::interlibrary::{Direction, RequestKind};
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::StoreError;
use crate::cached::CachedStatements;
use crate::koha_circulation::{branch, instance, item, patron};

/// Adds the copy, unless a former run did (`false`); `None` when its patron, its title or its
/// branch is not here.
pub(super) fn bring(connection: &Connection, koha: &KohaCopy) -> Result<Option<bool>, StoreError> {
    let (Ok(patron), Ok(instance), Ok(branch)) = (
        patron(connection, koha.borrowernumber)?,
        instance(connection, koha.biblionumber)?,
        branch(connection, &koha.branch)?,
    ) else {
        return Ok(None);
    };
    let known = connection
        .query_row_cached(
            "SELECT 1 FROM koha_article_copy_keys WHERE request_id = ?1",
            params![koha.number],
            |_| Ok(()),
        )
        .optional()?;
    if known.is_some() {
        return Ok(Some(false));
    }
    let record: String = connection.query_row_cached(
        "SELECT title FROM instances WHERE id = ?1",
        params![instance],
        |row| row.get(0),
    )?;
    let mut work = koha.work.clone();
    work.container.clone_from(&record);
    if work.title.is_empty() {
        work.title.clone_from(&record);
    }
    connection.execute_cached(
        "INSERT INTO interlibrary_requests
             (direction, kind, state, patron_id, branch_id, title, author, year, container,
              volume, issue, pages, searched, note, patron_note, asked_on, finished_on, reason,
              shelf)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18,
                 1)",
        params![
            Direction::Ours.as_str(),
            RequestKind::Copy.as_str(),
            koha.state.as_str(),
            patron,
            branch,
            work.title,
            work.author,
            work.year,
            work.container,
            work.volume,
            work.issue,
            work.pages,
            work.searched(),
            koha.note,
            koha.patron_note,
            koha.asked_on.to_string(),
            koha.finished_on.map(|day| day.to_string()),
            koha.reason
        ],
    )?;
    let request = connection.last_insert_rowid();
    let chosen = match &koha.item {
        Some(koha) => item(connection, koha)?.ok(),
        None => None,
    };
    connection.execute_cached(
        "INSERT INTO article_copies
             (request_id, instance_id, title, item_id, format, chapters, contents_only, files)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            request,
            instance,
            record,
            chosen,
            koha.format.as_str(),
            koha.chapters,
            koha.contents_only,
            koha.files
        ],
    )?;
    connection.execute_cached(
        "INSERT INTO koha_article_copy_keys (request_id, local_id) VALUES (?1, ?2)",
        params![koha.number, request],
    )?;
    // The accounts came before, and keep none of Koha's numbers: the patron, the moment and the
    // amount tell the line.
    if let Some((at, amount)) = &koha.charged {
        connection.execute_cached(
            "INSERT INTO interlibrary_charges (line_id, request_id)
             SELECT a.id, ?1 FROM account_lines a
             WHERE a.patron_id = ?2 AND a.debit_type = ?3 AND a.created_at = ?4 AND a.amount = ?5
               AND NOT EXISTS (SELECT 1 FROM interlibrary_charges c WHERE c.line_id = a.id)
             ORDER BY a.id LIMIT 1",
            params![
                request,
                patron,
                DebitType::ArticleRequest.code(),
                at,
                amount.0
            ],
        )?;
    }
    Ok(Some(true))
}
