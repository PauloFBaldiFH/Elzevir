// SPDX-License-Identifier: GPL-3.0-or-later
//! Applying a message to Acquisitions: what each line of a quote or of an invoice does, what
//! is asked before, and what was done (docs/specs/acquisitions/edifact.md, items 58 to 77).

use std::sync::Arc;

use axum::response::Response;
use elzevir_app::edi::{
    Asks, Edi, EdiCommand, EdiError, EdiKind, EdiMessage, EdiMessageId, EdiOutput, InvoiceSeen,
    InvoicedLine, LibraryTerms, LineFate, LineTrouble, Made, MarcTerms, Picked, QuoteSeen,
    QuotedLine, QuotedTitle, SharedMarcTerms, Standing,
};
use elzevir_app::staff::Permission;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::catalog::{BranchId, InstanceId, PolicyId};
use elzevir_web_templates::{BarBranch, EdiApply, EdiLink, EdiPick, FundGroup, I18n};
use jiff::civil::Date;

use super::words;
use crate::AppState;
use crate::cash::counted;
use crate::session::ActiveSession;

/// What applying a message does, line by line.
pub(super) enum Plan {
    /// Nothing: it does not wait, is a test, or the operator may not apply it.
    Nothing,
    Response(Vec<LineFate>),
    Quote(QuoteSeen),
    Invoice(InvoiceSeen),
}

/// What the form sends to apply a message.
#[derive(Debug, Clone, Default)]
pub(super) struct Typed {
    picked: Picked,
    /// The day the copies came, as written.
    day: String,
    /// The form was sent, so only the lines it names are ticked.
    sent: bool,
}

impl Typed {
    /// Takes the field `name`; `None` when it is none of these, or is no value of its own.
    pub(super) fn read(&mut self, name: &str, value: &str) -> Option<()> {
        let number = || {
            if value.is_empty() {
                Some(None)
            } else {
                value.parse::<i64>().ok().map(Some)
            }
        };
        match name {
            "linha" => {
                self.picked.lines.insert(value.parse().ok()?);
            }
            "fundo" => self.picked.fund = number()?.map(FundId),
            "unidade" => self.picked.branch = number()?.map(BranchId),
            "politica" => self.picked.policy = number()?.map(PolicyId),
            "dia" => value.clone_into(&mut self.day),
            _ => return None,
        }
        self.sent = true;
        Some(())
    }
}

/// The permission to apply a message of `kind`.
const fn needed(kind: EdiKind) -> Permission {
    match kind {
        EdiKind::Quote => Permission::Orders,
        EdiKind::Response => Permission::EdiMessages,
        EdiKind::Invoice => Permission::ReceiveOrders,
    }
}

/// Whether the operator applies messages of `kind`.
pub(super) fn may(session: &ActiveSession, kind: EdiKind) -> bool {
    session.identity.can(needed(kind))
}

/// What the library settled of what is bought.
pub(super) async fn terms(state: &AppState) -> Result<LibraryTerms, Box<Response>> {
    Ok(LibraryTerms {
        items_made: state.technical().create_items().value,
        auto_barcode: crate::catalog_settings::auto_barcode(state).await?,
        rounding: state.technical().price_rounding().value,
        item_status: state.inner.config.receipt_item_statuses.received,
        today: crate::patrons::today(state),
        marc: SharedMarcTerms::new(MarcTerms {
            mapping: state.inner.config.marc_order.clone(),
            mark: crate::budgets::decimal_mark(&state.inner.i18n),
        }),
    })
}

/// What applying `message` does, for who may apply it.
pub(super) fn plan(
    port: &dyn Edi,
    message: &EdiMessage,
    session: &ActiveSession,
    (typed, terms): (&Typed, &LibraryTerms),
) -> Result<Plan, EdiError> {
    let waits = message.standing == Standing::Waiting && !message.test && !message.applied;
    if !waits || !may(session, message.kind) {
        return Ok(Plan::Nothing);
    }
    let picked = &typed.picked;
    Ok(match message.kind {
        EdiKind::Response => Plan::Response(port.fates(message.id)?),
        EdiKind::Quote => port
            .quote(message.id, session.identity.id, picked, terms)?
            .map_or(Plan::Nothing, Plan::Quote),
        EdiKind::Invoice => {
            (port.invoice(message.id, picked, terms)?).map_or(Plan::Nothing, Plan::Invoice)
        }
    })
}

/// What a page says of a line of a message, besides what the message says.
#[derive(Default)]
pub(super) struct LineSaid {
    pub(super) fates: Vec<String>,
    pub(super) link: Option<EdiLink>,
    pub(super) pick: Option<EdiPick>,
}

/// Whether a line with `trouble` can be picked: what it lacks is asked for on the page.
const fn asked_for(trouble: &LineTrouble) -> bool {
    matches!(
        trouble,
        LineTrouble::NoFund(_) | LineTrouble::NoBranch(_) | LineTrouble::NoPolicy(_)
    )
}

/// What applying does to the line at `at` of the message.
pub(super) fn line(
    t: &I18n,
    state: &AppState,
    (plan, typed): (&Plan, &Typed),
    at: usize,
) -> LineSaid {
    let pick = |trouble: Option<&LineTrouble>| {
        trouble.is_none_or(asked_for).then(|| EdiPick {
            at,
            on: !typed.sent || typed.picked.lines.contains(&at),
        })
    };
    match plan {
        Plan::Nothing => LineSaid::default(),
        Plan::Response(fates) => fates
            .get(at)
            .map_or_else(LineSaid::default, |fate| LineSaid {
                fates: vec![words::fate(t, *fate)],
                link: fate.basket().map(|basket| EdiLink {
                    href: crate::baskets::basket_page(basket),
                    name: t.get("edi-see-basket"),
                }),
                pick: None,
            }),
        Plan::Quote(quote) => quote.lines.get(at).map_or_else(LineSaid::default, |line| {
            let (fates, record) = quoted(t, line);
            LineSaid {
                fates,
                link: record.and_then(|record| record_link(t, state, record)),
                pick: pick(line.orders.as_ref().err()),
            }
        }),
        Plan::Invoice(invoice) => {
            (invoice.lines.get(at)).map_or_else(LineSaid::default, |line| LineSaid {
                fates: invoiced(t, line),
                link: line.order.as_ref().map(|order| EdiLink {
                    href: crate::baskets::basket_page(order.basket),
                    name: t.get("edi-see-basket"),
                }),
                pick: pick(line.trouble.as_ref()),
            })
        }
    }
}

fn record_link(t: &I18n, state: &AppState, record: InstanceId) -> Option<EdiLink> {
    let href = crate::relation_map::instance_page(state.cords.as_ref(), record)?;
    Some(EdiLink {
        href,
        name: t.get("edi-see-record"),
    })
}

/// What a line of a quote becomes, and the record of the catalog it is for.
fn quoted(t: &I18n, line: &QuotedLine) -> (Vec<String>, Option<InstanceId>) {
    let mut said = Vec::new();
    let record = match &line.title {
        QuotedTitle::Found {
            instance,
            title,
            others,
        } => {
            said.push(t.get_with("edi-quote-record-found", "title", title));
            if *others {
                said.push(t.get("edi-quote-record-others"));
            }
            Some(*instance)
        }
        QuotedTitle::Made => None,
    };
    match &line.orders {
        Ok(orders) => {
            if record.is_none() {
                said.push(t.get("edi-quote-record-made"));
            }
            said.extend(orders.iter().flat_map(|order| {
                let price = (order.price).map(|price| {
                    let price = crate::budgets::amount_text(t, price);
                    t.get_with("edi-quote-price", "price", &price)
                });
                let copies = t.get_texts(
                    "edi-quote-orders",
                    &[
                        ("copies", &order.copies.to_string()),
                        ("fund", &order.fund_code),
                    ],
                );
                [Some(copies), price].into_iter().flatten()
            }));
        }
        Err(trouble) => said.push(words::line_trouble(t, trouble)),
    }
    said.extend(unknown(t, &line.unknown));
    (said, record)
}

/// What receives a line of an invoice.
fn invoiced(t: &I18n, line: &InvoicedLine) -> Vec<String> {
    let mut said = Vec::new();
    said.extend(line.order.as_ref().map(|order| {
        t.get_texts(
            "edi-invoice-order",
            &[
                ("title", &order.title),
                ("waiting", &order.waiting.to_string()),
            ],
        )
    }));
    said.extend((line.trouble.as_ref()).map(|trouble| words::line_trouble(t, trouble)));
    said.extend(unknown(t, &line.unknown));
    said.extend(
        (line.taken_barcodes.iter())
            .map(|barcode| t.get_with("edi-invoice-barcode-taken", "barcode", barcode)),
    );
    said
}

/// The codes that nothing in the library has.
fn unknown(t: &I18n, codes: &[String]) -> Option<String> {
    (!codes.is_empty()).then(|| t.get_with("edi-unknown-codes", "codes", &codes.join(", ")))
}

/// What is told before the lines of `plan`.
pub(super) fn troubles(t: &I18n, plan: &Plan) -> Vec<String> {
    let bad = |code: &str| t.get_with("edi-refused-currency", "currency", code);
    match plan {
        Plan::Nothing | Plan::Response(_) => Vec::new(),
        Plan::Quote(quote) => (quote.bad_currency.as_deref().map(bad))
            .into_iter()
            .chain(quote.namesake.map(|other| {
                t.get_texts(
                    "edi-quote-namesake",
                    &[("name", &quote.name), ("basket", &other.0.to_string())],
                )
            }))
            .chain(quote.no_rule.then(|| t.get("edi-quote-no-rule")))
            .collect(),
        Plan::Invoice(invoice) => (invoice.bad_currency.as_deref().map(bad))
            .into_iter()
            .chain((!invoice.counts).then(|| t.get("edi-refused-not-an-invoice")))
            .chain((invoice.namesake.is_some()).then(|| t.get("edi-invoice-namesake")))
            .collect(),
    }
}

/// The rule that takes a MARC file, for the facts of its page.
pub(super) fn rule(plan: &Plan) -> Option<&str> {
    match plan {
        Plan::Quote(quote) => quote.rule.as_deref(),
        Plan::Nothing | Plan::Response(_) | Plan::Invoice(_) => None,
    }
}

/// The form that applies `plan`; `None` when none of its lines can be.
pub(super) async fn form(
    (state, session): (&AppState, &ActiveSession),
    (plan, typed): (&Plan, &Typed),
    today: Date,
) -> Result<Option<EdiApply>, Box<Response>> {
    let t = &state.inner.i18n;
    let free = |trouble: Option<&LineTrouble>| trouble.is_none_or(asked_for);
    let (act, asks, day) = match plan {
        Plan::Response(fates) if fates.iter().any(|fate| fate.basket().is_some()) => {
            return Ok(Some(EdiApply {
                act: "aplicar",
                button: t.get("edi-apply"),
                ..EdiApply::default()
            }));
        }
        Plan::Quote(quote)
            if quote.bad_currency.is_none()
                && (quote.lines.iter()).any(|line| free(line.orders.as_ref().err())) =>
        {
            ("cesta", quote.asks, None)
        }
        Plan::Invoice(invoice)
            if invoice.bad_currency.is_none()
                && invoice.counts
                && (invoice.lines.iter()).any(|line| free(line.trouble.as_ref())) =>
        {
            let day = invoice.day.map_or(today, |day| day.min(today));
            ("receber", invoice.asks, Some(day))
        }
        _ => return Ok(None),
    };
    let (branches, policies) = places(state, &typed.picked, asks).await?;
    Ok(Some(EdiApply {
        act,
        button: t.get(if day.is_some() {
            "edi-invoice-receive"
        } else {
            "edi-quote-make"
        }),
        funds: if asks.fund {
            funds(state, session, typed.picked.fund).await?
        } else {
            Vec::new()
        },
        branches,
        policies,
        day: day.map(|day| {
            if typed.sent {
                typed.day.clone()
            } else {
                day.to_string()
            }
        }),
        today: today.to_string(),
    }))
}

/// The funds the operator may order from, with `chosen` chosen.
pub(super) async fn funds(
    state: &AppState,
    session: &ActiveSession,
    chosen: Option<FundId>,
) -> Result<Vec<FundGroup>, Box<Response>> {
    let Some(lines) = state.order_lines.clone() else {
        return Ok(Vec::new());
    };
    let staff = session.identity.id;
    let read = crate::baskets::blocking(move || lines.line_choices(staff, chosen, None)).await?;
    let kept: Vec<_> = (read.funds.into_iter())
        .filter(|fund| fund.active || Some(fund.id) == chosen)
        .collect();
    let chosen = chosen.map(|fund| fund.0.to_string()).unwrap_or_default();
    Ok(crate::suggestion_cost::fund_groups(
        &state.inner.i18n,
        &kept,
        &chosen,
    ))
}

/// The branches and the circulation policies to choose from, where they are asked for.
async fn places(
    state: &AppState,
    picked: &Picked,
    asks: Asks,
) -> Result<(Vec<BarBranch>, Vec<BarBranch>), Box<Response>> {
    if !asks.branch && !asks.policy {
        return Ok((Vec::new(), Vec::new()));
    }
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let codes = crate::baskets::blocking(move || catalog.codes_for_new_items()).await?;
    let (mut branches, mut policies) = (Vec::new(), Vec::new());
    if asks.branch {
        branches.extend(codes.branches.into_iter().map(|branch| BarBranch {
            id: branch.id.0,
            selected: picked.branch == Some(branch.id),
            name: branch.name,
        }));
    }
    if asks.policy {
        policies.extend(codes.policies.into_iter().map(|policy| BarBranch {
            id: policy.id.0,
            selected: picked.policy == Some(policy.id),
            name: policy.name,
        }));
    }
    Ok((branches, policies))
}

/// What a page says can be done with `message`, or was.
pub(super) fn hint(t: &I18n, message: &EdiMessage, (may, applies): (bool, bool)) -> String {
    t.get(match (message.kind, message.applied) {
        (EdiKind::Response, true) => "edi-was-applied",
        (EdiKind::Quote, true) => "edi-quote-was-applied",
        (EdiKind::Invoice, true) => "edi-invoice-was-applied",
        (_, false) if message.standing != Standing::Waiting || message.test => "edi-not-applied",
        (EdiKind::Quote, false) if !may => "edi-quote-who",
        (EdiKind::Invoice, false) if !may => "edi-invoice-who",
        (_, false) if !applies => "edi-not-applied",
        (EdiKind::Response, false) => "edi-to-apply",
        (EdiKind::Quote, false) => "edi-quote-to-apply",
        (EdiKind::Invoice, false) => "edi-invoice-to-apply",
    })
}

/// The way to what applying a message made, while it is there.
pub(super) fn made(t: &I18n, made: Option<Made>) -> Option<EdiLink> {
    made.map(|made| match made {
        Made::Basket(basket) => EdiLink {
            href: crate::baskets::basket_page(basket),
            name: t.get("edi-see-basket"),
        },
        Made::Invoice(invoice) => EdiLink {
            href: crate::invoices::invoice_page(invoice),
            name: t.get("edi-see-invoice"),
        },
    })
}

/// The command that the form asks for; `None` when it is none, or its day is no day.
pub(super) fn command(
    act: &str,
    (message, row_version): (EdiMessageId, i64),
    typed: &Typed,
    terms: LibraryTerms,
) -> Option<EdiCommand> {
    let picked = typed.picked.clone();
    match act {
        "cesta" => Some(EdiCommand::MakeBasket {
            message,
            row_version,
            picked,
            terms,
        }),
        "receber" => Some(EdiCommand::ReceiveInvoice {
            message,
            row_version,
            picked,
            received_on: typed.day.trim().parse().ok()?,
            terms,
        }),
        _ => None,
    }
}

/// What was done, in words; `None` for what another command did.
pub(super) fn done(t: &I18n, output: &EdiOutput) -> Option<String> {
    let parts = match output {
        EdiOutput::BasketMade { lines, made, .. } => vec![
            counted(t, "edi-quote-done", lines.len()),
            counted(t, "edi-quote-records-made", *made),
        ],
        EdiOutput::InvoiceMade { copies, holds, .. } => {
            let mut parts = vec![counted(t, "edi-invoice-done", *copies)];
            if !holds.is_empty() {
                parts.push(counted(t, "edi-invoice-holds", holds.len()));
            }
            parts
        }
        EdiOutput::Connection(_)
        | EdiOutput::OwnCodes
        | EdiOutput::Received { .. }
        | EdiOutput::Message(_)
        | EdiOutput::Ordered { .. }
        | EdiOutput::GroupOrdered(_)
        | EdiOutput::Responded { .. } => return None,
    };
    Some(parts.join(" "))
}
