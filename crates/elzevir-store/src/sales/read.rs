// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading the articles and the sales.

use elzevir_app::accounts::AccountLineId;
use elzevir_app::sales::{
    Article, ArticleDetails, ArticleId, SALES_PAGE_SIZE, Sale, SaleId, SaleRow, SalesPage, SoldItem,
};
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

/// The branches of an article, by name.
fn branches(
    connection: &Connection,
    article: ArticleId,
) -> rusqlite::Result<(Vec<BranchId>, Vec<String>)> {
    let mut statement = connection.prepare_cached(
        "SELECT b.id, b.name FROM sale_article_branches a JOIN branches b ON b.id = a.branch_id
         WHERE a.article_id = ?1 ORDER BY b.name COLLATE NAMES, b.id",
    )?;
    let found = statement.query_map([article.0], |row| {
        Ok((BranchId(row.get(0)?), row.get::<_, String>(1)?))
    })?;
    let found = found.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(found.into_iter().unzip())
}

/// An article but for its branches.
fn article(row: &Row<'_>) -> rusqlite::Result<Article> {
    Ok(Article {
        id: ArticleId(row.get(0)?),
        row_version: row.get(1)?,
        details: ArticleDetails {
            name: row.get(2)?,
            price: Money(row.get(3)?),
            branches: Vec::new(),
        },
        branch_names: Vec::new(),
        archived: row.get(4)?,
    })
}

/// The article with this number.
pub(crate) fn article_of(
    connection: &Connection,
    id: ArticleId,
) -> rusqlite::Result<Option<Article>> {
    let found = connection
        .prepare_cached(
            "SELECT id, row_version, name, price, is_archived FROM sale_articles WHERE id = ?1",
        )?
        .query_row([id.0], article)
        .optional()?;
    found
        .map(|found| with_branches(connection, found))
        .transpose()
}

fn with_branches(connection: &Connection, mut article: Article) -> rusqlite::Result<Article> {
    (article.details.branches, article.branch_names) = branches(connection, article.id)?;
    article.details.branches.sort_unstable();
    Ok(article)
}

/// Every article, by name, those in use first.
pub(super) fn articles(connection: &Connection) -> Result<Vec<Article>, crate::StoreError> {
    let mut statement = connection.prepare_cached(
        "SELECT id, row_version, name, price, is_archived FROM sale_articles
         ORDER BY is_archived, name COLLATE NAMES, id",
    )?;
    let found = statement
        .query_map([], article)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(found
        .into_iter()
        .map(|found| with_branches(connection, found))
        .collect::<rusqlite::Result<Vec<_>>>()?)
}

/// What was given back of a charge `l`: the payouts its refunds paid. A void refund gave
/// nothing (account.md, item 48a).
const REFUNDED: &str = "coalesce((SELECT -sum(c.amount) FROM account_lines c
     WHERE c.credit_type = 'REFUND' AND coalesce(c.status, '') <> 'VOID'
       AND l.line_id = (SELECT o.debit_id FROM account_offsets o
                        WHERE o.credit_id = c.id AND o.kind = 'APPLY' ORDER BY o.id LIMIT 1)
       AND c.sale_id = a.sale_id), 0)";

/// A sale with what it sold.
pub(super) fn sale(connection: &Connection, id: SaleId) -> Result<Option<Sale>, crate::StoreError> {
    let found = connection
        .prepare_cached(
            "SELECT s.id, s.branch_id, b.name, s.sold_at, u.login,
                    p.patron_id, p.payment_method, p.receipt_number
             FROM sales s JOIN branches b ON b.id = s.branch_id
             LEFT JOIN staff_accounts u ON u.id = s.sold_by
             LEFT JOIN account_lines p ON p.sale_id = s.id AND p.credit_type = 'PURCHASE'
             WHERE s.id = ?1",
        )?
        .query_row([id.0], |row| {
            Ok(Sale {
                id: SaleId(row.get(0)?),
                branch: BranchId(row.get(1)?),
                branch_name: row.get(2)?,
                at: row.get(3)?,
                seller: row.get(4)?,
                patron: row.get::<_, Option<i64>>(5)?.map(PatronId),
                method: row.get(6)?,
                receipt: row.get(7)?,
                items: Vec::new(),
            })
        })
        .optional()?;
    let Some(mut sale) = found else {
        return Ok(None);
    };
    let mut statement = connection.prepare_cached(&format!(
        "SELECT l.line_id, l.name, l.quantity, l.unit, a.amount, {REFUNDED}
         FROM account_lines a JOIN sale_lines l ON l.line_id = a.id
         WHERE a.sale_id = ?1 ORDER BY a.id"
    ))?;
    sale.items = statement
        .query_map([id.0], |row| {
            Ok(SoldItem {
                line: AccountLineId(row.get(0)?),
                name: row.get(1)?,
                quantity: row.get(2)?,
                unit: Money(row.get(3)?),
                amount: Money(row.get(4)?),
                refunded: Money(row.get(5)?),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(sale))
}

/// A page of the sales of a branch, of one day or of every day.
pub(super) fn sales(
    connection: &Connection,
    (branch, day): (BranchId, Option<Date>),
    offset: usize,
) -> Result<SalesPage, crate::StoreError> {
    let day = day.map(|day| day.to_string());
    let total: i64 = connection
        .prepare_cached(
            "SELECT count(*) FROM sales s
             WHERE s.branch_id = ?1 AND (?2 IS NULL OR substr(s.sold_at, 1, 10) = ?2)",
        )?
        .query_row(params![branch.0, day], |row| row.get(0))?;
    let bound = |number: usize| i64::try_from(number).unwrap_or(i64::MAX);
    let mut statement = connection.prepare_cached(&format!(
        "SELECT s.id, s.sold_at, u.login, count(l.line_id),
                coalesce(sum(a.amount), 0), coalesce(sum({REFUNDED}), 0)
         FROM sales s
         LEFT JOIN staff_accounts u ON u.id = s.sold_by
         LEFT JOIN account_lines a ON a.sale_id = s.id AND a.debit_type = 'SALE'
         LEFT JOIN sale_lines l ON l.line_id = a.id
         WHERE s.branch_id = ?1 AND (?2 IS NULL OR substr(s.sold_at, 1, 10) = ?2)
         GROUP BY s.id ORDER BY s.id DESC LIMIT ?3 OFFSET ?4"
    ))?;
    let rows = statement
        .query_map(
            params![branch.0, day, bound(SALES_PAGE_SIZE), bound(offset)],
            |row| {
                Ok(SaleRow {
                    id: SaleId(row.get(0)?),
                    at: row.get(1)?,
                    seller: row.get(2)?,
                    articles: usize::try_from(row.get::<_, i64>(3)?).unwrap_or_default(),
                    total: Money(row.get(4)?),
                    refunded: Money(row.get(5)?),
                })
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(SalesPage {
        rows,
        total: usize::try_from(total).unwrap_or_default(),
    })
}

/// How many articles are in use.
pub(crate) fn in_use(connection: &Connection) -> rusqlite::Result<u64> {
    connection.query_row(
        "SELECT count(*) FROM sale_articles WHERE is_archived = 0",
        [],
        |row| Ok(u64::try_from(row.get::<_, i64>(0)?).unwrap_or_default()),
    )
}
