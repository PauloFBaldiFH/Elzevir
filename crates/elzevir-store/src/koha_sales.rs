// SPDX-License-Identifier: GPL-3.0-or-later
//! `koha.bring_sales`: articles and sales of Koha's point of sale
//! (docs/specs/circulation/sales.md, items 23 and 24).

use std::collections::BTreeMap;

use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::koha_migration::{KohaArticle, KohaSale, KohaSalesBatch, KohaSalesMigrated};
use elzevir_app::sales::MAX_ARTICLES;
use rusqlite::{Connection, params};

use crate::cached::CachedStatements;
use crate::koha_accounts::{add_line, add_offsets};
use crate::places::{Coded, by_code};
use crate::{CommandFailed, StoreError, WriteTx};

/// Adds what is not here yet, so that a second run adds nothing.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    batch: &KohaSalesBatch,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let mut done = KohaSalesMigrated::default();
    for article in &batch.articles {
        add_article(tx.connection(), article, &mut done)?;
    }
    for sale in &batch.sales {
        add_sale(tx.connection(), sale, &mut done)?;
    }
    Ok(WriteOutput::KohaSalesBrought(done))
}

/// An article, known by its name. One limited to branches that did not come would be sold
/// everywhere, so it is left out.
fn add_article(
    connection: &Connection,
    article: &KohaArticle,
    done: &mut KohaSalesMigrated,
) -> Result<(), StoreError> {
    let (kept, known): (i64, bool) = connection.query_row(
        "SELECT count(*), coalesce(max(name = ?1), 0) FROM sale_articles",
        [&article.name],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if known {
        return Ok(());
    }
    let mut branches = Vec::new();
    for code in &article.branches {
        branches.extend(by_code(connection, Coded::Branch, code)?);
    }
    if usize::try_from(kept).is_ok_and(|kept| kept >= MAX_ARTICLES)
        || branches.is_empty() && !article.branches.is_empty()
    {
        done.articles_left += 1;
        return Ok(());
    }
    connection.execute_cached(
        "INSERT INTO sale_articles (name, price, is_archived) VALUES (?1, ?2, ?3)",
        params![article.name, article.price.0, article.archived],
    )?;
    let id = connection.last_insert_rowid();
    for branch in branches {
        connection.execute_cached(
            "INSERT OR IGNORE INTO sale_article_branches (article_id, branch_id) VALUES (?1, ?2)",
            [id, branch],
        )?;
    }
    done.articles += 1;
    Ok(())
}

/// A sale with its lines, known by the payment it came from.
fn add_sale(
    connection: &Connection,
    sale: &KohaSale,
    done: &mut KohaSalesMigrated,
) -> Result<(), StoreError> {
    let Some(branch) = by_code(connection, Coded::Branch, &sale.branch)? else {
        done.sales_left += 1;
        return Ok(());
    };
    let added = connection.execute_cached(
        "INSERT INTO sales (branch_id, sold_by, sold_at, send_id)
         SELECT ?1, (SELECT id FROM staff_accounts WHERE login = ?2), ?3, ?4
         WHERE NOT EXISTS (SELECT 1 FROM sales WHERE send_id = ?4)",
        params![
            branch,
            sale.seller,
            sale.at,
            format!("koha-{}", sale.payment)
        ],
    )?;
    if added == 0 {
        done.sales_existing += 1;
        return Ok(());
    }
    let id = connection.last_insert_rowid();
    let mut ids = BTreeMap::new();
    for line in &sale.lines {
        ids.insert(
            line.accountlines_id,
            add_line(connection, (None, Some(id)), line)?,
        );
    }
    add_offsets(connection, &ids, &sale.offsets)?;
    for item in &sale.sold {
        let Some(line) = ids.get(&item.line) else {
            continue;
        };
        connection.execute_cached(
            "INSERT INTO sale_lines (line_id, article_id, name, quantity, unit)
             VALUES (?1, (SELECT id FROM sale_articles WHERE name = ?2), ?2, ?3, ?4)",
            params![line, item.name, item.quantity, item.unit.0],
        )?;
    }
    done.sales += 1;
    Ok(())
}
