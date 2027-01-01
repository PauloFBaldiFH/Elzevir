// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library sells at the desk, and each sale, on SQLite
//! (docs/specs/circulation/sales.md).

mod read;

use elzevir_app::accounts::{AccountLineId, SendId};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patron_payment_methods::PaymentMethodId;
use elzevir_app::sales::{
    Article, ArticleChange, ArticleDetails, ArticleId, GiveBack, MAX_ARTICLES, Sale, SaleId,
    SaleItem, SalesCommand, SalesDesk, SalesError, SalesOutput, SalesPage, SalesRefusal, Sell,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::account::{CreditType, DebitType, Reduction, RefundTo};
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::account_reductions::{Giving, Handed, post, reducible};
use crate::accounts::{placed, settle};
use crate::cached::CachedStatements;
use crate::cash::lines::{self as session_lines, Demand, Place};
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

pub(crate) use read::{article_of, in_use};

type Failed = CommandFailed<WriteRefusal>;

const fn refused(refusal: SalesRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Sales(refusal))
}

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

/// Applies one command inside the writer's transaction.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &SalesCommand) -> Result<WriteOutput, Failed> {
    let connection = tx.connection();
    let output = match command.checked().map_err(refused)? {
        SalesCommand::AddArticle(details) => add(connection, &details)?,
        SalesCommand::ChangeArticle {
            article,
            row_version,
            change,
        } => change_article(connection, (article, row_version), &change)?,
        SalesCommand::Sell(request) => sell(tx, &request)?,
        SalesCommand::Refund(request) => refund(tx, &request)?,
    };
    Ok(WriteOutput::Sales(output))
}

/// Another article in use has the name (item 3).
fn name_free(connection: &Connection, name: &str, but: Option<ArticleId>) -> Result<(), Failed> {
    let register = "SELECT id, name FROM sale_articles WHERE is_archived = 0";
    let own = but.map(|article| article.0);
    let taken = crate::names::taken(connection, register, [], name, own).map_err(storage)?;
    if taken {
        Err(refused(SalesRefusal::NameTaken))
    } else {
        Ok(())
    }
}

/// Writes the branches that sell the article.
fn keep_branches(
    connection: &Connection,
    article: ArticleId,
    branches: &[BranchId],
) -> Result<(), Failed> {
    connection
        .execute_cached(
            "DELETE FROM sale_article_branches WHERE article_id = ?1",
            [article.0],
        )
        .map_err(storage)?;
    for branch in branches {
        let written = connection
            .execute_cached(
                "INSERT INTO sale_article_branches (article_id, branch_id)
                 SELECT ?1, id FROM branches WHERE id = ?2",
                [article.0, branch.0],
            )
            .map_err(storage)?;
        if written == 0 {
            return Err(refused(SalesRefusal::UnknownBranch));
        }
    }
    Ok(())
}

fn add(connection: &Connection, details: &ArticleDetails) -> Result<SalesOutput, Failed> {
    let kept: i64 = connection
        .query_row("SELECT count(*) FROM sale_articles", [], |row| row.get(0))
        .map_err(storage)?;
    if usize::try_from(kept).is_ok_and(|kept| kept >= MAX_ARTICLES) {
        return Err(refused(SalesRefusal::TooManyArticles));
    }
    name_free(connection, &details.name, None)?;
    connection
        .execute_cached(
            "INSERT INTO sale_articles (name, price) VALUES (?1, ?2)",
            params![details.name, details.price.0],
        )
        .map_err(storage)?;
    let article = ArticleId(connection.last_insert_rowid());
    keep_branches(connection, article, &details.branches)?;
    Ok(SalesOutput::Article(article))
}

fn change_article(
    connection: &Connection,
    (article, row_version): (ArticleId, i64),
    change: &ArticleChange,
) -> Result<SalesOutput, Failed> {
    let found: Option<(i64, String)> = connection
        .prepare_cached("SELECT row_version, name FROM sale_articles WHERE id = ?1")
        .and_then(|mut query| {
            query
                .query_row([article.0], |row| Ok((row.get(0)?, row.get(1)?)))
                .optional()
        })
        .map_err(storage)?;
    let (version, name) = found.ok_or_else(|| refused(SalesRefusal::UnknownArticle))?;
    if version != row_version {
        return Err(refused(SalesRefusal::Stale));
    }
    match change {
        ArticleChange::Details(details) => {
            name_free(connection, &details.name, Some(article))?;
            connection
                .execute_cached(
                    "UPDATE sale_articles SET name = ?2, price = ?3 WHERE id = ?1",
                    params![article.0, details.name, details.price.0],
                )
                .map_err(storage)?;
            keep_branches(connection, article, &details.branches)?;
        }
        ArticleChange::Archived(archived) => {
            if !archived {
                name_free(connection, &name, Some(article))?;
            }
            connection
                .execute_cached(
                    "UPDATE sale_articles SET is_archived = ?2 WHERE id = ?1",
                    params![article.0, archived],
                )
                .map_err(storage)?;
        }
    }
    connection
        .execute_cached(
            "UPDATE sale_articles SET row_version = row_version + 1 WHERE id = ?1",
            [article.0],
        )
        .map_err(storage)?;
    Ok(SalesOutput::Article(article))
}

/// The name of the article of `item`, when the branch sells it at the price the person was
/// shown (items 2 and 7).
fn sold_as(connection: &Connection, desk: BranchId, item: &SaleItem) -> Result<String, Failed> {
    let article = article_of(connection, item.article)
        .map_err(storage)?
        .ok_or_else(|| refused(SalesRefusal::UnknownArticle))?;
    let sold_here = article.sold_at(desk);
    let ArticleDetails { name, price, .. } = article.details;
    if !sold_here {
        return Err(refused(SalesRefusal::NotSoldHere(name)));
    }
    if price != item.shown {
        return Err(refused(SalesRefusal::PriceChanged { name, price }));
    }
    Ok(name)
}

/// The method of a sale or of a refund, and the place of its money.
fn through(
    tx: &WriteTx<'_>,
    method: Option<PaymentMethodId>,
    at: (Option<elzevir_app::cash::CashRegisterId>, BranchId),
) -> Result<(Option<String>, Option<Place>), Failed> {
    let connection = tx.connection();
    let policy = tx.circulation_policy()?;
    let method = match method {
        None if policy.require_payment_method().value => {
            return Err(refused(SalesRefusal::MethodMissing));
        }
        None => None,
        Some(method) => Some(
            crate::patron_payment_methods::stated(connection, method)
                .map_err(storage)?
                .ok_or_else(|| refused(SalesRefusal::UnknownMethod))?,
        ),
    };
    let is_cash = method.as_ref().map(|(_, is_cash)| *is_cash);
    let demand: Demand = session_lines::demand(tx.modules(), &policy);
    let place = placed(
        session_lines::place(connection, at, is_cash, demand),
        |refusal| refused(refusal.into()),
    )?;
    Ok((method.map(|(name, _)| name), place))
}

/// The sale the same form made before (item 11).
fn sent_before(connection: &Connection, send: &SendId) -> Result<Option<SaleId>, Failed> {
    connection
        .prepare_cached("SELECT id FROM sales WHERE send_id = ?1")
        .and_then(|mut query| {
            query
                .query_row([send.as_str()], |row| row.get(0).map(SaleId))
                .optional()
        })
        .map_err(storage)
}

/// Koha: `Koha::Charges::Sales::purchase`.
fn sell(tx: &WriteTx<'_>, request: &Sell) -> Result<SalesOutput, Failed> {
    let connection = tx.connection();
    if let Some(sale) = sent_before(connection, &request.send)? {
        return Ok(SalesOutput::Sold { sale, again: true });
    }
    let total = request.total().map_err(refused)?;
    if let Some(patron) = request.patron {
        let known = connection
            .prepare_cached("SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL")
            .and_then(|mut query| query.exists([patron.0]))
            .map_err(storage)?;
        if !known {
            return Err(refused(SalesRefusal::UnknownPatron));
        }
    }
    let mut named = Vec::with_capacity(request.items.len());
    for item in &request.items {
        named.push((
            sold_as(connection, request.desk, item)?,
            item,
            item.cost().map_err(refused)?,
        ));
    }
    let (method, place) = through(tx, request.method, (request.register, request.desk))?;
    let at = request.at.to_string();
    connection
        .execute_cached(
            "INSERT INTO sales (branch_id, sold_by, sold_at, send_id) VALUES (?1, ?2, ?3, ?4)",
            params![request.desk.0, tx.actor(), at, request.send.as_str()],
        )
        .map_err(storage)?;
    let sale = SaleId(connection.last_insert_rowid());
    let of = Of {
        sale,
        patron: request.patron,
        desk: request.desk,
        at: &at,
    };
    let mut charges = Vec::with_capacity(named.len());
    for (name, item, cost) in named {
        charges.push((
            charge(connection, of, &name, (item, cost)).map_err(storage)?,
            cost,
        ));
    }
    let credit = paid(connection, of, total, method.as_deref()).map_err(storage)?;
    session_lines::keep(connection, credit, place).map_err(storage)?;
    crate::receipt_numbers::give(connection, credit).map_err(storage)?;
    let policy = tx.circulation_policy()?;
    settle(
        connection,
        (credit, total),
        &charges,
        (&request.at, &policy),
    )
    .map_err(storage)?;
    Ok(SalesOutput::Sold { sale, again: false })
}

/// What every line of a sale says.
#[derive(Clone, Copy)]
struct Of<'a> {
    sale: SaleId,
    patron: Option<PatronId>,
    desk: BranchId,
    at: &'a str,
}

/// The charge of an article, with its `CREATE` movement.
fn charge(
    connection: &Connection,
    of: Of<'_>,
    name: &str,
    (item, cost): (&SaleItem, Money),
) -> rusqlite::Result<i64> {
    connection.execute_cached(
        "INSERT INTO account_lines (patron_id, debit_type, amount, outstanding, branch_id,
                                    created_at, updated_at, sale_id)
         VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?5, ?6)",
        params![
            of.patron.map(|patron| patron.0),
            DebitType::Sale.code(),
            cost.0,
            of.desk.0,
            of.at,
            of.sale.0
        ],
    )?;
    let line = connection.last_insert_rowid();
    connection.execute_cached(
        "INSERT INTO account_offsets (debit_id, kind, amount, created_at)
         VALUES (?1, 'CREATE', ?2, ?3)",
        params![line, cost.0, of.at],
    )?;
    connection.execute_cached(
        "INSERT INTO sale_lines (line_id, article_id, name, quantity, unit)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![line, item.article.0, name, item.quantity, item.unit.0],
    )?;
    Ok(line)
}

/// The credit that pays the whole sale, with its `CREATE` movement.
fn paid(
    connection: &Connection,
    of: Of<'_>,
    total: Money,
    method: Option<&str>,
) -> rusqlite::Result<i64> {
    connection.execute_cached(
        "INSERT INTO account_lines (patron_id, credit_type, amount, outstanding, branch_id,
                                    created_at, updated_at, payment_method, sale_id)
         VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?5, ?6, ?7)",
        params![
            of.patron.map(|patron| patron.0),
            CreditType::Purchase.code(),
            -total.0,
            of.desk.0,
            of.at,
            method,
            of.sale.0
        ],
    )?;
    let credit = connection.last_insert_rowid();
    connection.execute_cached(
        "INSERT INTO account_offsets (credit_id, kind, amount, created_at)
         VALUES (?1, 'CREATE', ?2, ?3)",
        params![credit, -total.0, of.at],
    )?;
    Ok(credit)
}

/// Koha: `pos/register.pl` (`cud-refund`), `Koha::Account::Line::reduce` and `payout`.
fn refund(tx: &WriteTx<'_>, request: &GiveBack) -> Result<SalesOutput, Failed> {
    let connection = tx.connection();
    let sent = connection
        .prepare_cached("SELECT 1 FROM account_lines WHERE send_id = ?1 AND sale_id = ?2")
        .and_then(|mut query| query.exists(params![request.send.as_str(), request.sale.0]))
        .map_err(storage)?;
    if sent {
        return Ok(SalesOutput::Refunded(request.sale));
    }
    let patron: Option<Option<i64>> = connection
        .prepare_cached(
            "SELECT a.patron_id FROM sale_lines l
             JOIN account_lines a ON a.id = l.line_id JOIN sales s ON s.id = a.sale_id
             WHERE l.line_id = ?1 AND s.id = ?2 AND s.branch_id = ?3",
        )
        .and_then(|mut query| {
            query
                .query_row([request.line.0, request.sale.0, request.desk.0], |row| {
                    row.get(0)
                })
                .optional()
        })
        .map_err(storage)?;
    let patron = patron
        .ok_or_else(|| refused(SalesRefusal::UnknownSale))?
        .map(PatronId);
    let reduction = Reduction::Refund(RefundTo::Patron);
    let charge = reducible(connection, patron, AccountLineId(request.line.0))
        .map_err(storage)?
        .ok_or_else(|| refused(SalesRefusal::UnknownSale))?;
    let most = charge.most(reduction);
    if request.amount > most {
        return Err(refused(SalesRefusal::MoreThanPaid { most }));
    }
    let (method, place) = through(tx, request.method, (request.register, request.desk))?;
    let giving = Giving {
        line: request.line,
        reduction,
        amount: request.amount,
        reason: &request.reason,
        desk: request.desk,
        at: &request.at,
        send: &request.send,
    };
    let policy = tx.circulation_policy()?;
    post(
        connection,
        &giving,
        (charge, Handed { method, place }),
        &policy,
    )
    .map_err(storage)?;
    Ok(SalesOutput::Refunded(request.sale))
}

fn unavailable(error: impl std::fmt::Display) -> SalesError {
    SalesError::Unavailable(error.to_string())
}

impl SalesDesk for ElzevirStore {
    fn articles(&self) -> Result<Vec<Article>, SalesError> {
        self.readers().read(read::articles).map_err(unavailable)
    }

    fn sale(&self, sale: SaleId) -> Result<Option<Sale>, SalesError> {
        self.readers()
            .read(|connection| read::sale(connection, sale))
            .map_err(unavailable)
    }

    fn sales(
        &self,
        branch: BranchId,
        day: Option<Date>,
        offset: usize,
    ) -> Result<SalesPage, SalesError> {
        self.readers()
            .read(|connection| read::sales(connection, (branch, day), offset))
            .map_err(unavailable)
    }

    fn change_sales(
        &self,
        actor: StaffId,
        command: SalesCommand,
    ) -> Result<SalesOutput, SalesError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Sales(command))
            .map_err(|error| match error {
                SubmitError::Busy => SalesError::Busy,
                SubmitError::Closed => unavailable(error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Sales(output)) => Ok(output),
            Ok(_) => Err(unavailable("another command's answer")),
            Err(CommandFailed::Rejected(WriteRefusal::Sales(refusal))) => Err(refusal.into()),
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => Err(SalesError::Denied),
            Err(failure) => Err(unavailable(failure)),
        }
    }
}
