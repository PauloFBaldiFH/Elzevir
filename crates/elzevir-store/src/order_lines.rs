// SPDX-License-Identifier: GPL-3.0-or-later
//! Order lines on SQLite (docs/specs/acquisitions/orders.md, items 10, 11, 13 and 16).
//!
//! The rules of one line and its prices are checked and computed by
//! [`elzevir_domain::acquisitions::order_line`]; the basket, who may manage it, the record,
//! the fund, the currency and the version read are checked here, in the command's
//! transaction, where the currency's rate and the vendor's tax setting are read.

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::baskets::BasketId;
use elzevir_app::catalog::CatalogRefusal;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::order_lines::{
    FromSuggestion, FundCheck, FundLineCost, FundWarned, LineChangeRefusal, LineCommand, LineId,
    LineOrder, LineOutput, LinesError, OrderLines, StoredLine, SubscriptionOrder,
    SuggestionToOrder,
};
use elzevir_app::purchase_overview::{FundInView, FundQuestion};
use elzevir_app::purchase_suggestions::SuggestionId;
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_app::suggestion_cost::{CostChoices, FundChoice};
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::basket::ItemsMade;
use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::currency::{CurrencyCode, CurrencyState, ExchangeRate};
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::{LinePrices, LineStatus, LineTerms, PriceSetting};
use elzevir_domain::acquisitions::order_price::{FormPrices, OrderingPrices, Taxed};
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::rate::{Discount, TaxRate};
use elzevir_domain::acquisitions::totals::{
    Balance, FundValues, LineCost, LineState, Price, PriceRounding, line_charge, warnings,
};
use elzevir_domain::catalog::InstanceId;
use jiff::civil::Date;
use rusqlite::types::{Type, Value};
use rusqlite::{Connection, OptionalExtension, Row, params_from_iter};

use crate::baskets::{Manager, closed_day, day};
use crate::next_id::next_id;
use crate::order_cancellations::cancel;
use crate::order_line_items::{self, Moment};
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};
use crate::{
    order_line_branches, order_line_funds, order_line_subscriptions, order_line_suggestions,
};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: impl Into<LineChangeRefusal>) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::OrderLines(refusal.into()))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Refuses a form already sent, naming the line it made, while the line is there (item 29).
fn sent_before(tx: &WriteTx<'_>, command: &LineCommand) -> Checked<()> {
    let (path, send) = match command {
        LineCommand::Add { send, .. } => ("$.OrderLines.Add.send", send),
        LineCommand::AddWithRecord { send, .. } => ("$.OrderLines.AddWithRecord.send", send),
        _ => return Ok(()),
    };
    let at = (command.kind(), path);
    let Some(entry) = crate::sent_once::earlier(tx, at, send.as_ref()).map_err(storage)? else {
        return Ok(());
    };
    let made = crate::sent_once::touched(tx, entry, AuditEntity::OrderLine).map_err(storage)?;
    let there = made
        .map(|id| {
            tx.connection().query_row(
                "SELECT EXISTS (SELECT 1 FROM order_lines WHERE id = ?1)",
                [id],
                |row| row.get::<_, bool>(0),
            )
        })
        .transpose()
        .map_err(storage)?;
    match made {
        Some(id) if there == Some(true) => Err(refused(LineChangeRefusal::AlreadySent(LineId(id)))),
        _ => Ok(()),
    }
}

/// Applies an order line command.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &LineCommand) -> Checked<WriteOutput> {
    let connection = tx.connection();
    let manager = Manager::read(connection, tx.actor())?;
    sent_before(tx, command)?;
    let output = match command {
        LineCommand::Add {
            basket,
            instance,
            order,
            rounding,
            today,
            suggestion,
            subscription,
            send: _,
        } => {
            let mut facts =
                open_basket(connection, *basket, manager.as_ref(), suggestion.as_ref())?;
            check_instance(connection, *instance)?;
            if let Some(subscription) = subscription {
                order_line_subscriptions::check(
                    connection,
                    *subscription,
                    *instance,
                    facts.vendor,
                )?;
                facts.items.standing = true;
            }
            let priced = priced(connection, tx.actor(), &facts, order, None, *rounding)?;
            check_limits(connection, &priced, order.fund_check, *rounding, None)?;
            let id = insert(connection, *basket, *instance, &priced, tx.actor(), *today)?;
            if let Some(subscription) = subscription {
                order_line_subscriptions::link(connection, id, *subscription)?;
            }
            completed(
                tx,
                &facts,
                id,
                *instance,
                (order, &priced),
                suggestion.as_ref(),
            )?
        }
        LineCommand::AddWithRecord {
            basket,
            record,
            order,
            rounding,
            today,
            suggestion,
            send: _,
        } => {
            let facts = open_basket(connection, *basket, manager.as_ref(), suggestion.as_ref())?;
            // Priced first: a refused line is answered before the record is built.
            let priced = priced(connection, tx.actor(), &facts, order, None, *rounding)?;
            check_limits(connection, &priced, order.fund_check, *rounding, None)?;
            let instance =
                crate::catalog::add_record_for(tx, record).map_err(|failure| match failure {
                    CommandFailed::Rejected(WriteRefusal::Catalog(
                        CatalogRefusal::HeadingsNotInCatalog(_),
                    )) => refused(LineChangeRefusal::AuthorNotInCatalog),
                    CommandFailed::Rejected(_) => refused(LineChangeRefusal::RecordRefused),
                    failure => failure,
                })?;
            let id = insert(connection, *basket, instance, &priced, tx.actor(), *today)?;
            completed(
                tx,
                &facts,
                id,
                instance,
                (order, &priced),
                suggestion.as_ref(),
            )?
        }
        LineCommand::Edit {
            id,
            row_version,
            order,
            rounding,
        } => edit(tx, manager.as_ref(), (*id, *row_version), order, *rounding)?,
        LineCommand::Remove {
            id,
            row_version,
            at,
        } => remove(tx, manager.as_ref(), (*id, *row_version), at)?,
        LineCommand::Cancel(asked) => {
            LineOutput::Cancelled(Box::new(cancel(tx, manager.as_ref(), asked)?))
        }
        LineCommand::ChangeCancelReason(change) => {
            crate::order_cancellations::change(connection, change)?
        }
        LineCommand::ChangeSheetModel(change) => crate::order_sheets::change(connection, change)?,
        LineCommand::Transfer(asked) => LineOutput::Transferred(crate::order_transfers::transfer(
            tx,
            manager.as_ref(),
            asked,
        )?),
        LineCommand::Duplicate(asked) => LineOutput::Duplicated(
            crate::order_duplicates::duplicate(tx, manager.as_ref(), asked)?,
        ),
        LineCommand::MigrateKoha(lines) => crate::koha_order_lines::migrate(connection, lines)?,
    };
    Ok(WriteOutput::OrderLines(output))
}

/// Changes line `id`, read at `row_version`, its new copies' Items made unless a
/// subscription's issues make them (items 10, 18 and 25).
fn edit(
    tx: &WriteTx<'_>,
    manager: Option<&Manager>,
    (id, row_version): (LineId, i64),
    order: &LineOrder,
    rounding: PriceRounding,
) -> Checked<LineOutput> {
    let connection = tx.connection();
    let current = current(connection, id, row_version, manager)?;
    let priced = priced(
        connection,
        tx.actor(),
        &current.basket,
        order,
        Some(&current),
        rounding,
    )?;
    check_limits(connection, &priced, order.fund_check, rounding, Some(id))?;
    update(connection, id, &priced)?;
    let copies = priced.terms.quantity;
    order_line_branches::save(connection, id, order.branches.as_deref(), copies)?;
    // A line whose record was deleted makes no more Items.
    if let Some(instance) = current.instance {
        let quantity = priced.terms.quantity;
        let mut moment = current.basket.items;
        // A subscription's issues make its Items, never its line (item 25).
        moment.standing |= order_line_subscriptions::of(connection, id)?.is_some();
        order_line_items::make(tx, moment, id, instance, &order.items, quantity)?;
    }
    Ok(LineOutput::Saved {
        id,
        row_version: row_version + 1,
        holds: Vec::new(),
    })
}

/// Takes line `id` out of its open basket, its Items deleted unless one is kept, and its
/// suggestion accepted again (items 10 and 14).
fn remove(
    tx: &WriteTx<'_>,
    manager: Option<&Manager>,
    (id, row_version): (LineId, i64),
    at: &jiff::Zoned,
) -> Checked<LineOutput> {
    let connection = tx.connection();
    current(connection, id, row_version, manager)?;
    let received_in_part: bool = connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM order_line_receipts WHERE parent_id = ?1)",
            [id.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if received_in_part {
        return Err(refused(LineChangeRefusal::RemovePartlyReceived));
    }
    order_line_items::delete_with(tx, id)?;
    order_line_suggestions::unorder(tx, id, at)?;
    connection
        .execute("DELETE FROM order_lines WHERE id = ?1", [id.0])
        .map_err(storage)?;
    Ok(LineOutput::Removed(id))
}

/// Refuses a record that does not exist.
fn check_instance(connection: &Connection, instance: InstanceId) -> Checked<()> {
    let exists: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM instances WHERE id = ?1)",
            [instance.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if exists {
        Ok(())
    } else {
        Err(refused(LineChangeRefusal::UnknownInstance(instance)))
    }
}

/// The facts of an open basket that `manager` may manage, the suggestion `from` checked.
fn open_basket(
    connection: &Connection,
    basket: BasketId,
    manager: Option<&Manager>,
    from: Option<&FromSuggestion>,
) -> Checked<BasketFacts> {
    let (facts, closed) = basket_facts(connection, basket, manager)?;
    if closed {
        return Err(refused(LineChangeRefusal::BasketClosed));
    }
    if let Some(from) = from {
        order_line_suggestions::check(connection, from)?;
    }
    Ok(facts)
}

/// A new line `id` of `instance` stored: its Items made (item 18) and its suggestion
/// ordered (item 14).
fn completed(
    tx: &WriteTx<'_>,
    facts: &BasketFacts,
    id: LineId,
    instance: InstanceId,
    (order, priced): (&LineOrder, &Priced),
    from: Option<&FromSuggestion>,
) -> Checked<LineOutput> {
    let quantity = priced.terms.quantity;
    order_line_branches::save(tx.connection(), id, order.branches.as_deref(), quantity)?;
    order_line_items::make(tx, facts.items, id, instance, &order.items, quantity)?;
    let holds = match from {
        Some(from) => order_line_suggestions::order(tx, id, instance, from)?,
        None => Vec::new(),
    };
    Ok(LineOutput::Saved {
        id,
        row_version: 1,
        holds,
    })
}

/// What a line reads of its basket.
pub(crate) struct BasketFacts {
    vendor: i64,
    standing: bool,
    /// When it makes its lines' Items (item 18).
    items: Moment,
}

/// Refuses an unknown basket and one that `manager` may not manage; the basket's facts
/// and whether it is closed.
pub(crate) fn basket_facts(
    connection: &Connection,
    id: BasketId,
    manager: Option<&Manager>,
) -> Checked<(BasketFacts, bool)> {
    let found = connection
        .query_row(
            "SELECT vendor_id, standing, creator_id, closed_on, items_made FROM baskets
             WHERE id = ?1",
            [id.0],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, bool>(1)?,
                    row.get::<_, Option<i64>>(2)?.map(StaffId),
                    row.get::<_, Option<String>>(3)?.is_some(),
                    row.get::<_, Option<String>>(4)?,
                ))
            },
        )
        .optional()
        .map_err(storage)?;
    let Some((vendor, standing, creator, closed, items_made)) = found else {
        return Err(refused(LineChangeRefusal::UnknownBasket(id)));
    };
    if let Some(manager) = manager
        && !manager.manages(connection, id, creator)?
    {
        return Err(refused(LineChangeRefusal::NotYours));
    }
    let items = Moment {
        basket: items_made.as_deref().and_then(ItemsMade::from_name),
        standing,
    };
    Ok((
        BasketFacts {
            vendor,
            standing,
            items,
        },
        closed,
    ))
}

/// What a change reads of a stored line.
struct Current {
    basket: BasketFacts,
    instance: Option<InstanceId>,
    fund: FundId,
    currency: Option<CurrencyCode>,
}

/// Refuses an unknown line, one whose basket `manager` may not manage, one changed since
/// `row_version` was read, one in a closed basket and one no longer new.
fn current(
    connection: &Connection,
    id: LineId,
    row_version: i64,
    manager: Option<&Manager>,
) -> Checked<Current> {
    let stored = connection
        .query_row(
            "SELECT basket_id, fund_id, currency, status, row_version, instance_id
             FROM order_lines WHERE id = ?1",
            [id.0],
            |row| {
                Ok((
                    BasketId(row.get(0)?),
                    FundId(row.get(1)?),
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, Option<i64>>(5)?.map(InstanceId),
                ))
            },
        )
        .optional()
        .map_err(storage)?;
    let Some((basket_id, fund, currency, status, stored_version, instance)) = stored else {
        return Err(refused(LineChangeRefusal::Unknown(id)));
    };
    let (basket, closed) = basket_facts(connection, basket_id, manager)?;
    if stored_version != row_version {
        return Err(refused(LineChangeRefusal::Stale));
    }
    if closed {
        return Err(refused(LineChangeRefusal::BasketClosed));
    }
    if status != LineStatus::New.as_str() {
        return Err(refused(LineChangeRefusal::NotNew));
    }
    let currency = currency
        .map(|code| CurrencyCode::parse(&code).map_err(|e| storage(conversion(2, &e))))
        .transpose()?;
    Ok(Current {
        basket,
        instance,
        fund,
        currency,
    })
}

/// A line ready to store: its fund, currency, terms and prices.
struct Priced {
    fund: FundId,
    currency: Option<CurrencyCode>,
    setting: PriceSetting,
    terms: LineTerms,
    prices: LinePrices,
}

impl Priced {
    /// What the line would add to its fund, ordered.
    fn cost(&self) -> LineCost {
        let estimated = self.prices.stored.estimated;
        LineCost {
            fund: self.fund,
            quantity: i64::from(self.terms.quantity),
            state: LineState::Ordered,
            estimated: Price {
                tax_included: Some(estimated.included.millionths()),
                tax_excluded: Some(estimated.excluded.millionths()),
            },
            unit: Price::default(),
        }
    }
}

/// The line `order` checked against its basket and priced now; `before` is the stored
/// line an edit changes, whose fund and currency stay even when no longer offered.
fn priced(
    connection: &Connection,
    actor: Option<i64>,
    basket: &BasketFacts,
    order: &LineOrder,
    before: Option<&Current>,
    rounding: PriceRounding,
) -> Checked<Priced> {
    let terms = order
        .terms
        .clone()
        .checked(basket.standing)
        .map_err(refused)?;
    check_fund(connection, actor, order.fund, before.map(|line| line.fund))?;
    let purchasing = connection
        .query_row(
            "SELECT list_currency, list_includes_tax FROM vendor_purchasing WHERE vendor_id = ?1",
            [basket.vendor],
            |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, bool>(1)?)),
        )
        .optional()
        .map_err(storage)?;
    let list_includes_tax = purchasing
        .as_ref()
        .map_or(Purchasing::new_vendor().list_includes_tax, |found| found.1);
    let vendor_currency = purchasing
        .and_then(|found| found.0)
        .and_then(|code| CurrencyCode::parse(&code).ok());
    let wanted = order.currency.or(vendor_currency);
    let (currency, rate) = currency_of(connection, wanted, before.and_then(|line| line.currency))?;
    let setting = PriceSetting {
        rate,
        list_includes_tax,
        rounding,
    };
    let prices = terms.prices(setting);
    Ok(Priced {
        fund: order.fund,
        currency,
        setting,
        terms,
        prices,
    })
}

/// Refuses a line that takes its fund past what it has left or past its thresholds,
/// unless `check` says staff confirmed (item 17); `edited` is the line an edit changes.
fn check_limits(
    connection: &Connection,
    line: &Priced,
    check: FundCheck,
    rounding: PriceRounding,
    edited: Option<LineId>,
) -> Checked<()> {
    let FundCheck::Warn { include_tax } = check else {
        return Ok(());
    };
    let adding = line.cost();
    let values = FundValues {
        include_tax,
        rounding,
    };
    let found = order_line_funds::fund_warnings(connection, line.fund, &adding, values, edited)
        .map_err(storage)?;
    match FundWarned::of(&found) {
        Some(warned) => Err(refused(LineChangeRefusal::FundWarned(warned))),
        None => Ok(()),
    }
}

/// The fund `question` names, before and after its line, as `staff` may use it: read, and
/// refused, as saving the line would (docs/specs/acquisitions/fund-in-view.md, items 1 to
/// 4).
pub(crate) fn fund_in_view(
    connection: &Connection,
    staff: StaffId,
    question: &FundQuestion,
) -> Checked<FundInView> {
    let manager = Manager::read(connection, Some(staff.0))?;
    let before = question
        .edited
        .map(|(line, version)| current(connection, line, version, manager.as_ref()))
        .transpose()?;
    let new_line = if before.is_some() {
        None
    } else {
        let (basket, closed) = basket_facts(connection, question.basket, manager.as_ref())?;
        if closed {
            return Err(refused(LineChangeRefusal::BasketClosed));
        }
        Some(basket)
    };
    check_fund(
        connection,
        Some(staff.0),
        question.fund,
        before.as_ref().map(|line| line.fund),
    )?;
    let basket = new_line
        .as_ref()
        .or_else(|| before.as_ref().map(|line| &line.basket));
    let line = match (basket, &question.order) {
        (Some(basket), Some(order)) => {
            let rounding = question.values.rounding;
            let actor = Some(staff.0);
            Some(priced(connection, actor, basket, order, before.as_ref(), rounding)?.cost())
        }
        _ => None,
    };
    let limits = order_line_funds::thresholds(connection, question.fund)
        .map_err(storage)?
        .ok_or_else(|| refused(LineChangeRefusal::UnknownFund(question.fund)))?;
    let edited = question.edited.map(|(line, _)| line);
    let own = order_line_funds::own_totals(connection, question.fund, question.values, edited)
        .map_err(storage)?;
    let adding = line.map(|cost| {
        line_charge(&cost, question.values).map_or(Balance::ZERO, |(charge, _)| charge)
    });
    Ok(FundInView {
        allocated: limits.allocated,
        own,
        line: adding,
        warnings: warnings(limits, own, adding.unwrap_or(Balance::ZERO)),
    })
}

/// Refuses a fund that does not exist, and a new one whose budget is inactive or locked
/// or that the staff member may not order from; the fund a line already names stays
/// (item 11). The command line, without an actor, needs only an open budget.
pub(crate) fn check_fund(
    connection: &Connection,
    actor: Option<i64>,
    fund: FundId,
    before: Option<FundId>,
) -> Checked<()> {
    if before == Some(fund) {
        return Ok(());
    }
    let open = connection
        .query_row(
            "SELECT b.active AND NOT b.locked FROM funds f JOIN budgets b ON b.id = f.budget_id
             WHERE f.id = ?1",
            [fund.0],
            |row| row.get::<_, bool>(0),
        )
        .optional()
        .map_err(storage)?;
    match open {
        None => return Err(refused(LineChangeRefusal::UnknownFund(fund))),
        Some(false) => return Err(refused(LineChangeRefusal::FundClosed)),
        Some(true) => {}
    }
    if let Some(actor) = actor
        && crate::funds::may_order_from(connection, fund, StaffId(actor)).map_err(storage)?
            != Some(true)
    {
        return Err(refused(LineChangeRefusal::FundNotYours));
    }
    Ok(())
}

/// The currency the list price is in and its rate now: the one wanted, when the library
/// offers it or the line already names it, or else the active one; none, at rate 1, in
/// a library without currencies.
fn currency_of(
    connection: &Connection,
    wanted: Option<CurrencyCode>,
    before: Option<CurrencyCode>,
) -> Checked<(Option<CurrencyCode>, ExchangeRate)> {
    let row = |row: &Row<'_>| -> rusqlite::Result<(String, String, i64)> {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
    };
    let found = match wanted {
        Some(code) => connection.query_row(
            "SELECT code, state, rate FROM currencies WHERE code = ?1",
            [code.as_str()],
            row,
        ),
        None => connection.query_row(
            "SELECT code, state, rate FROM currencies WHERE state = 'active'",
            [],
            row,
        ),
    }
    .optional()
    .map_err(storage)?;
    let Some((code, state, rate)) = found else {
        return match wanted {
            Some(_) => Err(refused(LineChangeRefusal::UnknownCurrency)),
            None => Ok((None, ExchangeRate::ONE)),
        };
    };
    let code = CurrencyCode::parse(&code).map_err(|e| storage(conversion(0, &e)))?;
    let rate = ExchangeRate::from_scaled(rate).map_err(|e| storage(conversion(2, &e)))?;
    if CurrencyState::from_name(&state) == Some(CurrencyState::Archived) && before != Some(code) {
        return Err(refused(LineChangeRefusal::UnknownCurrency));
    }
    Ok((Some(code), rate))
}

fn insert(
    connection: &Connection,
    basket: BasketId,
    instance: InstanceId,
    line: &Priced,
    actor: Option<i64>,
    today: Date,
) -> Checked<LineId> {
    let mut values = vec![
        Value::Integer(basket.0),
        Value::Integer(instance.0),
        actor.map_or(Value::Null, Value::Integer),
        Value::Text(today.to_string()),
    ];
    values.extend(term_values(line));
    connection
        .execute(
            &format!(
                "INSERT INTO order_lines (id, basket_id, instance_id, creator_id, created_on, \
                 {TERM_COLUMNS}) VALUES ({}, ?1, ?2, ?3, ?4, {})",
                next_id!(order_lines),
                (5..=TERM_COUNT + 4)
                    .map(|at| format!("?{at}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            params_from_iter(values),
        )
        .map_err(storage)?;
    Ok(LineId(connection.last_insert_rowid()))
}

fn update(connection: &Connection, id: LineId, line: &Priced) -> Checked<()> {
    let columns = TERM_COLUMNS
        .split(", ")
        .enumerate()
        .map(|(at, column)| format!("{column} = ?{}", at + 2))
        .collect::<Vec<_>>()
        .join(", ");
    let mut values = vec![Value::Integer(id.0)];
    values.extend(term_values(line));
    connection
        .execute(
            &format!(
                "UPDATE order_lines SET {columns}, row_version = row_version + 1 WHERE id = ?1"
            ),
            params_from_iter(values),
        )
        .map_err(storage)?;
    Ok(())
}

/// The columns a line's terms and prices fill, in the order of [`term_values`]. Fixed
/// text, never data: the values are bound.
const TERM_COLUMNS: &str = "fund_id, currency, rate, list_includes_tax, quantity, list_price, \
     discount, tax_rate, typed_replacement, typed_unit, retail, replacement, estimated, unit, \
     retail_tax_included, retail_tax_excluded, estimated_tax_included, estimated_tax_excluded, \
     unit_tax_included, unit_tax_excluded, tax_value, uncertain, note, vendor_note, delivery_on";

/// How many columns [`TERM_COLUMNS`] names.
const TERM_COUNT: usize = 25;

fn term_values(line: &Priced) -> [Value; TERM_COUNT] {
    let terms = &line.terms;
    let prices = &line.prices;
    let stored = &prices.stored;
    let money = |amount: Amount| Value::Integer(amount.millionths());
    let typed = |amount: Option<Amount>| amount.map_or(Value::Null, money);
    [
        Value::Integer(line.fund.0),
        line.currency
            .map_or(Value::Null, |code| Value::Text(code.as_str().to_owned())),
        Value::Integer(line.setting.rate.scaled()),
        Value::Integer(i64::from(line.setting.list_includes_tax)),
        Value::Integer(i64::from(terms.quantity)),
        money(terms.list_price),
        Value::Integer(terms.discount.ten_thousandths()),
        Value::Integer(terms.tax_rate.ten_thousandths()),
        typed(terms.replacement),
        typed(terms.unit),
        money(prices.form.retail),
        money(prices.form.replacement),
        money(prices.form.estimated),
        money(prices.unit),
        money(stored.retail.included),
        money(stored.retail.excluded),
        money(stored.estimated.included),
        money(stored.estimated.excluded),
        money(stored.unit.included),
        money(stored.unit.excluded),
        money(stored.tax_value),
        Value::Integer(i64::from(terms.uncertain)),
        Value::Text(terms.note.clone()),
        Value::Text(terms.vendor_note.clone()),
        terms
            .delivery_on
            .map_or(Value::Null, |day| Value::Text(day.to_string())),
    ]
}

/// How many lines name fund `fund`, which then cannot be deleted.
pub(crate) fn lines_of_fund(
    connection: &Connection,
    fund: FundId,
) -> Result<usize, rusqlite::Error> {
    count(
        connection,
        "SELECT count(*) FROM order_lines WHERE fund_id = ?1",
        &fund.0,
    )
}

fn count(
    connection: &Connection,
    sql: &str,
    key: &dyn rusqlite::ToSql,
) -> Result<usize, rusqlite::Error> {
    let count: i64 = connection.query_row(sql, [key], |row| row.get(0))?;
    Ok(usize::try_from(count).unwrap_or(usize::MAX))
}

fn conversion(column: usize, error: &impl std::fmt::Display) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, Type::Text, error.to_string().into())
}

const SELECT_LINE: &str = "SELECT l.id, l.row_version, l.basket_id, l.instance_id,
         coalesce(i.title, d.title, ''), l.fund_id, l.currency, l.rate, l.list_includes_tax,
         l.quantity, l.list_price, l.discount, l.tax_rate, l.typed_replacement, l.typed_unit,
         l.retail, l.replacement, l.estimated, l.unit, l.retail_tax_included,
         l.retail_tax_excluded, l.estimated_tax_included, l.estimated_tax_excluded,
         l.unit_tax_included, l.unit_tax_excluded, l.tax_value, l.uncertain, l.note,
         l.vendor_note, l.delivery_on, l.status, l.received, l.creator_id, l.created_on,
         f.code, (SELECT count(*) FROM order_line_items o WHERE o.line_id = l.id),
         (SELECT s.subscription_id FROM order_line_subscriptions s WHERE s.line_id = l.id)
     FROM order_lines l
     JOIN funds f ON f.id = l.fund_id
     LEFT JOIN instances i ON i.id = l.instance_id
     LEFT JOIN deleted_instances d ON d.id = l.deleted_instance_id";

/// The amount in column `at`, kept in millionths.
pub(crate) fn amount(row: &Row<'_>, at: usize) -> Result<Amount, rusqlite::Error> {
    Amount::from_millionths(row.get(at)?).map_err(|e| conversion(at, &e))
}

fn line_row(row: &Row<'_>) -> Result<StoredLine, rusqlite::Error> {
    let amount = |at: usize| amount(row, at);
    let typed = |at: usize| -> Result<Option<Amount>, rusqlite::Error> {
        row.get::<_, Option<i64>>(at)?
            .map(|value| Amount::from_millionths(value).map_err(|e| conversion(at, &e)))
            .transpose()
    };
    let taxed = |at: usize| -> Result<Taxed, rusqlite::Error> {
        Ok(Taxed {
            included: amount(at)?,
            excluded: amount(at + 1)?,
        })
    };
    let currency = row
        .get::<_, Option<String>>(6)?
        .map(|code| CurrencyCode::parse(&code).map_err(|e| conversion(6, &e)))
        .transpose()?;
    let status: String = row.get(30)?;
    Ok(StoredLine {
        id: LineId(row.get(0)?),
        row_version: row.get(1)?,
        basket: BasketId(row.get(2)?),
        instance: row.get::<_, Option<i64>>(3)?.map(InstanceId),
        title: row.get(4)?,
        fund: FundId(row.get(5)?),
        fund_code: row.get(34)?,
        currency,
        rate: ExchangeRate::from_scaled(row.get(7)?).map_err(|e| conversion(7, &e))?,
        list_includes_tax: row.get(8)?,
        terms: LineTerms {
            quantity: row.get(9)?,
            list_price: amount(10)?,
            discount: Discount::from_ten_thousandths(row.get(11)?)
                .map_err(|e| conversion(11, &e))?,
            tax_rate: TaxRate::from_ten_thousandths(row.get(12)?)
                .map_err(|e| conversion(12, &e))?,
            replacement: typed(13)?,
            unit: typed(14)?,
            uncertain: row.get(26)?,
            note: row.get(27)?,
            vendor_note: row.get(28)?,
            delivery_on: closed_day(row, 29)?,
        },
        prices: LinePrices {
            form: FormPrices {
                retail: amount(15)?,
                replacement: amount(16)?,
                estimated: amount(17)?,
            },
            unit: amount(18)?,
            stored: OrderingPrices {
                retail: taxed(19)?,
                estimated: taxed(21)?,
                unit: taxed(23)?,
                tax_value: amount(25)?,
            },
        },
        status: LineStatus::from_name(&status).ok_or_else(|| conversion(30, &status))?,
        received: row.get(31)?,
        creator: row.get::<_, Option<i64>>(32)?.map(StaffId),
        created_on: day(row, 33)?,
        items: row.get(35)?,
        subscription: row.get::<_, Option<i64>>(36)?.map(SubscriptionId),
        branches: Vec::new(),
    })
}

pub(crate) fn read_lines(
    connection: &Connection,
    basket: BasketId,
) -> Result<Vec<StoredLine>, rusqlite::Error> {
    let mut statement = connection.prepare(&format!(
        "{SELECT_LINE} WHERE l.basket_id = ?1 ORDER BY l.id"
    ))?;
    let mut lines = statement
        .query_map([basket.0], line_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for line in &mut lines {
        line.branches = order_line_branches::read(connection, line.id)?;
    }
    Ok(lines)
}

pub(crate) fn read_line(
    connection: &Connection,
    id: LineId,
) -> Result<Option<StoredLine>, rusqlite::Error> {
    let mut line = connection
        .query_row(&format!("{SELECT_LINE} WHERE l.id = ?1"), [id.0], line_row)
        .optional()?;
    if let Some(line) = &mut line {
        line.branches = order_line_branches::read(connection, line.id)?;
    }
    Ok(line)
}

/// The funds `staff` may order from in open budgets, keeping `kept`, and the currencies.
fn read_choices(
    connection: &Connection,
    staff: StaffId,
    kept: Option<FundId>,
    kept_currency: Option<CurrencyCode>,
) -> Result<CostChoices, rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT f.id, f.code, f.name, b.description, b.active AND NOT b.locked
         FROM funds f JOIN budgets b ON b.id = f.budget_id
         ORDER BY b.active DESC, b.first_day DESC, b.id, f.code_key",
    )?;
    let rows = statement
        .query_map([], |row| {
            Ok(FundChoice {
                id: FundId(row.get(0)?),
                code: row.get(1)?,
                name: row.get(2)?,
                budget: row.get(3)?,
                active: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut funds = Vec::new();
    for fund in rows {
        let offered = kept == Some(fund.id)
            || (fund.active
                && crate::funds::may_order_from(connection, fund.id, staff)? == Some(true));
        if offered {
            funds.push(fund);
        }
    }
    let currencies = crate::suggestion_costs::currency_choices(connection, kept_currency)?;
    Ok(CostChoices { funds, currencies })
}

/// The lines charged to the funds of `budget`, as their totals read them.
///
/// Koha: `C4::Budgets::GetBudgetOrdered`, `GetBudgetSpent`: a cancelled line counts
/// nowhere, a line with something received is spent and any other is ordered.
pub(crate) fn read_budget_lines(
    connection: &Connection,
    budget: BudgetId,
) -> Result<Vec<FundLineCost>, rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT l.id, coalesce(i.title, d.title, ''), l.fund_id, l.quantity, l.status,
                l.received, l.estimated_tax_included, l.estimated_tax_excluded,
                l.unit_tax_included, l.unit_tax_excluded
         FROM order_lines l
         JOIN funds f ON f.id = l.fund_id
         LEFT JOIN instances i ON i.id = l.instance_id
         LEFT JOIN deleted_instances d ON d.id = l.deleted_instance_id
         WHERE f.budget_id = ?1
         ORDER BY l.id",
    )?;
    statement
        .query_map([budget.0], |row| {
            let state = order_line_funds::line_state(&row.get::<_, String>(4)?, row.get(5)?);
            let price = |at: usize| -> Result<Price, rusqlite::Error> {
                Ok(Price {
                    tax_included: Some(row.get(at)?),
                    tax_excluded: Some(row.get(at + 1)?),
                })
            };
            Ok(FundLineCost {
                line: LineId(row.get(0)?),
                title: row.get(1)?,
                cost: LineCost {
                    fund: FundId(row.get(2)?),
                    quantity: row.get(3)?,
                    state,
                    estimated: price(6)?,
                    unit: price(8)?,
                },
            })
        })?
        .collect()
}

fn unavailable(error: &impl std::fmt::Display) -> LinesError {
    LinesError::Unavailable(error.to_string())
}

impl OrderLines for ElzevirStore {
    fn lines(&self, basket: BasketId) -> Result<Vec<StoredLine>, LinesError> {
        self.readers()
            .read(|connection| read_lines(connection, basket))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn line(&self, id: LineId) -> Result<Option<StoredLine>, LinesError> {
        self.readers()
            .read(|connection| read_line(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn found_lines(
        &self,
        ids: &[LineId],
    ) -> Result<Vec<elzevir_app::order_lines::FoundLine>, LinesError> {
        self.readers()
            .read(|connection| crate::order_line_index::found(connection, ids))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn record_line_counts(
        &self,
        records: &[InstanceId],
    ) -> Result<std::collections::BTreeMap<InstanceId, usize>, LinesError> {
        self.readers()
            .read(|connection| crate::order_line_index::record_counts(connection, records))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn record_lines(
        &self,
        record: InstanceId,
    ) -> Result<Vec<elzevir_app::order_lines::FoundLine>, LinesError> {
        self.readers()
            .read(|connection| crate::order_line_index::record_lines(connection, record))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn shown_on_the_way(
        &self,
        records: &[InstanceId],
    ) -> Result<std::collections::BTreeMap<InstanceId, u64>, LinesError> {
        self.readers()
            .read(|connection| crate::on_the_way::shown(connection, records))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn titles_on_the_way(&self) -> Result<u64, LinesError> {
        self.readers()
            .read(crate::on_the_way::titles)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn subscription_order(
        &self,
        subscription: SubscriptionId,
    ) -> Result<Option<SubscriptionOrder>, LinesError> {
        self.readers()
            .read(|connection| {
                order_line_subscriptions::subscription_order(connection, subscription)
            })
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn subscription_lines(
        &self,
        subscription: SubscriptionId,
    ) -> Result<Vec<elzevir_app::order_lines::PaidLine>, LinesError> {
        self.readers()
            .read(|connection| {
                order_line_subscriptions::subscription_lines(connection, subscription)
            })
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn cancel_reasons(
        &self,
    ) -> Result<Vec<elzevir_app::order_cancellations::CancelReason>, LinesError> {
        self.readers()
            .read(crate::order_cancellations::read)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn sheet_models(&self) -> Result<Vec<elzevir_app::order_sheets::StoredSheetModel>, LinesError> {
        self.readers()
            .read(crate::order_sheets::models)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn sheet_lines(
        &self,
        baskets: &[BasketId],
    ) -> Result<Vec<elzevir_app::order_sheets::SheetLine>, LinesError> {
        self.readers()
            .read(|connection| crate::order_sheets::lines(connection, baskets))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn cancellation(
        &self,
        id: LineId,
    ) -> Result<Option<elzevir_app::order_cancellations::LineCancelled>, LinesError> {
        self.readers()
            .read(|connection| crate::order_cancellations::cancellation(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn vendor_said(
        &self,
        id: BasketId,
    ) -> Result<std::collections::BTreeMap<LineId, elzevir_app::edi::VendorSaid>, LinesError> {
        self.readers()
            .read(|connection| crate::edi::response::of_basket(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn transfers(
        &self,
        id: LineId,
    ) -> Result<elzevir_app::order_transfers::LineTransfers, LinesError> {
        self.readers()
            .read(|connection| crate::order_transfers::transfers(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn line_choices(
        &self,
        staff: StaffId,
        kept_fund: Option<FundId>,
        kept_currency: Option<CurrencyCode>,
    ) -> Result<CostChoices, LinesError> {
        self.readers()
            .read(|connection| read_choices(connection, staff, kept_fund, kept_currency))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn accepted_suggestions(&self, limit: usize) -> Result<Vec<SuggestionToOrder>, LinesError> {
        self.readers()
            .read(|connection| order_line_suggestions::accepted(connection, limit))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn suggestion_to_order(
        &self,
        id: SuggestionId,
    ) -> Result<Option<SuggestionToOrder>, LinesError> {
        self.readers()
            .read(|connection| order_line_suggestions::to_order(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn budget_lines(&self, budget: BudgetId) -> Result<Vec<FundLineCost>, LinesError> {
        self.readers()
            .read(|connection| read_budget_lines(connection, budget))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn record_title(&self, instance: InstanceId) -> Result<Option<String>, LinesError> {
        self.readers()
            .read(|connection| {
                connection
                    .query_row(
                        "SELECT title FROM instances WHERE id = ?1",
                        [instance.0],
                        |row| row.get(0),
                    )
                    .optional()
            })
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn records_of_isbn(&self, key: &str) -> Result<Vec<(InstanceId, String)>, LinesError> {
        self.readers()
            .read(|connection| {
                connection
                    .prepare_cached(
                        "SELECT i.id, i.title FROM match_keys k
                         JOIN instances i ON i.id = k.instance_id
                         WHERE k.rule = ?1 AND k.key = ?2 ORDER BY i.id LIMIT 2",
                    )?
                    .query_map(
                        rusqlite::params![elzevir_domain::catalog::MatchRule::Isbn.code(), key],
                        |row| Ok((InstanceId(row.get(0)?), row.get(1)?)),
                    )?
                    .collect()
            })
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn relations(
        &self,
        id: LineId,
        shown: u32,
    ) -> Result<Option<elzevir_app::order_relations::LineRelations>, LinesError> {
        self.readers()
            .read(|connection| crate::order_relations::read(connection, id, shown))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change_lines(&self, actor: StaffId, command: LineCommand) -> Result<LineOutput, LinesError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::OrderLines(command))
            .map_err(|error| match error {
                SubmitError::Busy => LinesError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::OrderLines(output)) => Ok(output),
            Ok(_) => Err(LinesError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::OrderLines(refusal))) => {
                Err(LinesError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
