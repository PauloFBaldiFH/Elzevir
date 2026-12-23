// SPDX-License-Identifier: GPL-3.0-or-later
//! The relation map of an order line: where the order comes from and what came of it
//! (docs/specs/interface/relation-map.md, items 15 to 19).

use std::sync::Arc;

use askama::Template as _;
use axum::response::Response;
use elzevir_app::baskets::StoredBasket;
use elzevir_app::order_lines::{LineId, OrderLines, StoredLine};
use elzevir_app::order_relations::{LinePart, LineRelations, ReceivedOn};
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_web_templates::{Carries, I18n, RelationBlock, RelationColumn, RelationMap, Tie};
use jiff::civil::Date;

use crate::baskets::{Opened, basket_page, blocking, unavailable};
use crate::order_line_pages::{line_page_of, status_text};
use crate::patrons::shown;
use crate::relation_map::{instance_page, item_block, tie};
use crate::serials::patterns::today;
use crate::serials::subscriptions;
use crate::session::ActiveSession;
use crate::{AppState, budgets, invoices, staff_bar};

/// The most parts, and the most Items, the map shows (item 18).
const SHOWN: u32 = 6;

/// Why the cords of what the line promised are broken: it was cancelled, or its copies are
/// past the day they were expected (item 17).
fn unfulfilled(relations: &LineRelations, today: Date) -> Option<&'static str> {
    let wait = &relations.wait;
    if wait.status == LineStatus::Cancelled {
        return Some("relation-broken-cancelled");
    }
    (wait.claimable() && wait.expected_on().is_some_and(|expected| expected < today))
        .then_some("relation-broken-overdue")
}

/// The pages of the map the operator may open (item 19).
struct Links {
    suggestion: Option<String>,
    budget: Option<String>,
    invoice: Option<String>,
    subscription: Option<String>,
}

impl Links {
    fn of(
        state: &AppState,
        session: &ActiveSession,
        line: &StoredLine,
        relations: &LineRelations,
    ) -> Self {
        let suggestion = relations.suggestion.as_ref();
        let received = relations.received.as_ref();
        Self {
            suggestion: suggestion
                .filter(|_| staff_bar::works_suggestions(state, session))
                .map(|(id, _)| format!("/equipe/aquisicao/sugestoes/{}", id.0)),
            budget: budgets::keeps_budgets(state, session)
                .then(|| format!("/equipe/aquisicao/orcamentos/{}", relations.budget.0)),
            invoice: received
                .filter(|_| invoices::keeps_invoices(state, session))
                .map(|on| invoices::invoice_page(on.invoice)),
            subscription: line
                .subscription
                .filter(|_| subscriptions::sees_subscriptions(state, session))
                .map(|id| format!("{}/{}", subscriptions::LIST, id.0)),
        }
    }
}

struct Map<'a> {
    t: &'a I18n,
    line: &'a StoredLine,
    relations: &'a LineRelations,
    links: Links,
    /// Why what the line promised is broken, in words.
    broken: Option<String>,
}

fn line_block(id: LineId) -> String {
    format!("linha-{}", id.0)
}

impl Map<'_> {
    fn block(&self, id: String, kind: &str, name: String, ties: Vec<Tie>) -> RelationBlock {
        RelationBlock {
            id,
            kind: self.t.get(kind),
            name,
            href: None,
            current: false,
            details: Vec::new(),
            ties,
        }
    }

    /// A block that came of the line, tied to it.
    fn after(&self, words: (&str, &str)) -> Vec<Tie> {
        vec![tie(
            self.t,
            line_block(self.line.id),
            words,
            Carries::Onward,
        )]
    }

    fn line_name(&self, id: LineId) -> String {
        let number = u64::try_from(id.0).unwrap_or(0);
        self.t
            .get_numbers("relation-line-number", &[("number", number)])
    }

    /// Where the order comes from, and the line's cords with it.
    fn origins(&self, basket: &StoredBasket) -> (Vec<RelationBlock>, Vec<Tie>) {
        let mut blocks = Vec::new();
        let mut ties = Vec::new();
        let mut add = |block: RelationBlock, words, broken: Option<&String>| {
            ties.push(Tie {
                broken: broken.cloned(),
                ..tie(self.t, block.id.clone(), words, Carries::Back)
            });
            blocks.push(block);
        };
        let cancelled = self
            .broken
            .as_ref()
            .filter(|_| self.line.status == LineStatus::Cancelled);
        if let Some((id, title)) = &self.relations.suggestion {
            let own = format!("sugestao-{}", id.0);
            let mut block = self.block(own, "relation-kind-suggestion", title.clone(), Vec::new());
            block.href.clone_from(&self.links.suggestion);
            let words = ("relation-order-of", "relation-ordered-as");
            add(block, words, cancelled);
        }
        if let Some(parent) = self.relations.parent {
            let name = self.line_name(parent);
            let mut block = self.block(line_block(parent), "order-line-name", name, Vec::new());
            block.href = Some(line_page_of(parent));
            add(
                block,
                ("relation-part-of", "relation-received-in-part"),
                None,
            );
        }
        let own = format!("cesta-{}", basket.id.0);
        let name = basket.basket.name.clone();
        let mut block = self.block(own, "basket-record", name, Vec::new());
        block.href = Some(basket_page(basket.id));
        block.details = vec![self.relations.vendor.clone()];
        add(block, ("relation-in-basket", "relation-has-line"), None);
        let own = format!("fundo-{}", self.line.fund.0);
        let name = self.line.fund_code.clone();
        let mut block = self.block(own, "order-line-fund", name, Vec::new());
        block.href.clone_from(&self.links.budget);
        add(block, ("relation-paid-by", "relation-pays-for"), cancelled);
        (blocks, ties)
    }

    fn own(&self, ties: Vec<Tie>) -> RelationBlock {
        let (t, line) = (self.t, self.line);
        let name = self.line_name(line.id);
        let mut block = self.block(line_block(line.id), "order-line-name", name, ties);
        block.current = true;
        let copies = [
            ("received", u64::from(line.received)),
            ("quantity", u64::from(line.terms.quantity)),
        ];
        block.details = vec![
            status_text(t, line.status),
            t.get_numbers("relation-line-copies", &copies),
        ];
        let left_out = u32::from(line.items).saturating_sub(SHOWN);
        if left_out > 0 {
            let count = [("count", u64::from(left_out))];
            block
                .details
                .push(t.get_numbers("relation-more-items", &count));
        }
        block
    }

    fn invoice(&self, on: &ReceivedOn) -> RelationBlock {
        let mut block = self.block(
            format!("nota-{}", on.invoice.0),
            "invoice-record",
            on.number.clone(),
            self.after(("relation-received", "relation-received-on")),
        );
        block.href.clone_from(&self.links.invoice);
        block.details = vec![shown(self.t, on.on)];
        block
    }

    fn part(&self, part: &LinePart) -> RelationBlock {
        let mut block = self.block(
            line_block(part.line),
            "order-line-name",
            self.line_name(part.line),
            self.after(("relation-part-of", "relation-received-in-part")),
        );
        block.href = Some(line_page_of(part.line));
        let count = [("count", u64::from(part.received))];
        block.details = vec![self.t.get_numbers("relation-part-copies", &count)];
        if let Some(on) = &part.on {
            let words = self
                .t
                .get_with("relation-part-invoice", "number", &on.number);
            block.details.extend([words, shown(self.t, on.on)]);
        }
        block
    }

    /// What came of the line: the record it buys, the subscription it pays for, its
    /// invoice, its parts and its Items.
    fn results(&self, instance: Option<String>) -> Vec<RelationBlock> {
        let mut blocks = Vec::new();
        if let Some(id) = self.line.instance {
            let mut ties = self.after(("relation-bought-by", "relation-buys"));
            for tie in &mut ties {
                tie.broken.clone_from(&self.broken);
            }
            let name = self.line.title.clone();
            let own = format!("instancia-{}", id.0);
            let mut block = self.block(own, "staff-column-instance", name, ties);
            block.href = instance;
            blocks.push(block);
        }
        if let Some(id) = self.line.subscription {
            let number = u64::try_from(id.0).unwrap_or(0);
            let mut block = self.block(
                format!("assinatura-{}", id.0),
                "relation-kind-subscription",
                self.t
                    .get_numbers("instance-subscriptions-heading", &[("number", number)]),
                self.after(("relation-paid-by", "relation-pays-for")),
            );
            block.href.clone_from(&self.links.subscription);
            blocks.push(block);
        }
        blocks.extend(self.relations.received.iter().map(|on| self.invoice(on)));
        blocks.extend(self.relations.parts.iter().map(|part| self.part(part)));
        let words = ("relation-from-line", "relation-became-item");
        blocks.extend(self.relations.items.iter().map(|item| {
            let own = line_block(self.line.id);
            item_block(self.t, item, tie(self.t, own, words, Carries::Onward))
        }));
        blocks
    }

    fn columns(&self, basket: &StoredBasket, instance: Option<String>) -> Vec<RelationColumn> {
        let (origins, ties) = self.origins(basket);
        let parts = self.relations.part_count;
        let others = u64::try_from(parts.saturating_sub(self.relations.parts.len())).unwrap_or(0);
        let column = |heading: &str, look, blocks, more| RelationColumn {
            heading: self.t.get(heading),
            look,
            blocks,
            more,
        };
        vec![
            column("relation-column-origin", "origin", origins, None),
            column(
                "order-line-name",
                "subscription",
                vec![self.own(ties)],
                None,
            ),
            column(
                "relation-column-result",
                "item",
                self.results(instance),
                (others > 0).then(|| {
                    let words = self
                        .t
                        .get_numbers("relation-more-parts", &[("count", others)]);
                    (basket_page(basket.id), words)
                }),
            ),
        ]
    }
}

/// The map of `line` in `basket`, already drawn.
pub(crate) async fn drawn(
    state: &AppState,
    opened: &Opened,
    lines: &Arc<dyn OrderLines>,
    basket: &StoredBasket,
    line: &StoredLine,
) -> Result<String, Box<Response>> {
    let (reader, cords) = (Arc::clone(lines), state.cords.clone());
    let (id, instance) = (line.id, line.instance);
    let (relations, instance) = blocking(move || {
        let page = instance.and_then(|instance| instance_page(cords.as_ref(), instance));
        reader.relations(id, SHOWN).map(|read| (read, page))
    })
    .await?;
    // A line removed since it was read has no map; the page still says what it was.
    let Some(relations) = relations else {
        return Ok(String::new());
    };
    let (t, session) = (&state.inner.i18n, &opened.session);
    let map = Map {
        t,
        line,
        links: Links::of(state, session, line, &relations),
        broken: unfulfilled(&relations, today(state)).map(|key| t.get(key)),
        relations: &relations,
    };
    RelationMap {
        t,
        heading: t.get("order-line-relations"),
        columns: map.columns(basket, instance),
    }
    .render()
    .map_err(|_| Box::new(unavailable()))
}

#[cfg(test)]
mod tests {
    use elzevir_domain::acquisitions::budget::BudgetId;
    use elzevir_domain::acquisitions::late_order::LineWait;
    use jiff::civil::date;

    use super::*;

    fn relations(status: LineStatus, delivery_on: Option<Date>) -> LineRelations {
        LineRelations {
            wait: LineWait {
                closed_on: Some(date(2027, 1, 3)),
                status,
                quantity: 2,
                received: 0,
                delivery_on,
                delivery_days: Some(10),
            },
            vendor: String::new(),
            budget: BudgetId(1),
            suggestion: None,
            parent: None,
            received: None,
            parts: Vec::new(),
            part_count: 0,
            items: Vec::new(),
        }
    }

    #[test]
    fn what_a_line_promised_is_broken_when_cancelled_or_past_its_day() {
        let of = |status, delivery_on, today| unfulfilled(&relations(status, delivery_on), today);
        let ordered = LineStatus::Ordered;
        // Ten days after the basket was closed, as the vendor delivers; not on the day.
        assert_eq!(of(ordered, None, date(2027, 1, 13)), None);
        let overdue = Some("relation-broken-overdue");
        assert_eq!(of(ordered, None, date(2027, 1, 14)), overdue);
        // The day typed on the line counts before the vendor's.
        let typed = Some(date(2027, 3, 1));
        assert_eq!(of(ordered, typed, date(2027, 3, 1)), None);
        assert_eq!(of(ordered, typed, date(2027, 3, 2)), overdue);
        let later = date(2027, 6, 1);
        assert_eq!(of(LineStatus::New, None, later), None);
        assert_eq!(of(LineStatus::Complete, None, later), None);
        let cancelled = Some("relation-broken-cancelled");
        assert_eq!(of(LineStatus::Cancelled, None, later), cancelled);
    }
}
