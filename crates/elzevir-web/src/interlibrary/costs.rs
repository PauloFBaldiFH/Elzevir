// SPDX-License-Identifier: GPL-3.0-or-later
//! What a request between libraries costs, and what its patron is charged for it
//! (docs/specs/circulation/interlibrary-loan.md, items 80 to 83).

use std::sync::Arc;

use elzevir_app::interlibrary::requests::{AskerSeen, Request, RequestCommand, RequestId};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::Money;
use elzevir_domain::interlibrary::Direction;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{EntryAbout, EntryTyped, I18n, IllCost};

use super::requests::{Done, address};
use super::words;
use crate::AppState;
use crate::circulation::money;
use crate::patron_account::typed_amount;
use crate::patrons::{sees_patrons, shown as day_shown};
use crate::session::ActiveSession;

/// The section of the page, with what was `typed` when it was refused; `None` typed is for
/// who only sees, and then there is no section with nothing to say.
pub(super) fn shown(
    t: &I18n,
    session: &ActiveSession,
    kept: &Request,
    typed: Option<&Done>,
) -> Option<IllCost> {
    let ours = kept.row.direction == Direction::Ours;
    let again = typed.filter(|typed| typed.acao == "custo");
    let field = |typed: Option<&String>, kept: Option<Money>| match typed {
        Some(typed) => typed.clone(),
        None => kept.map_or_else(String::new, |amount| money(t, amount)),
    };
    let charges: Vec<String> = kept
        .charges
        .iter()
        .map(|one| {
            let said = words::charged(t, "ill-charged", one.amount, one.owed);
            format!("{} · {said}", day_shown(t, one.on))
        })
        .collect();
    if typed.is_none() && kept.cost.is_none() && kept.paid.is_none() && charges.is_empty() {
        return None;
    }
    let charge = match &kept.row.asker {
        AskerSeen::Patron { id, .. }
            if sees_patrons(session) && session.identity.can(Permission::ManualCharges) =>
        {
            Some(charge_address(*id, kept.row.id))
        }
        _ => None,
    };
    let (cost_label, paid_label) = if ours {
        ("ill-cost-ours", "ill-paid-ours")
    } else {
        ("ill-cost-theirs", "ill-paid-theirs")
    };
    Some(IllCost {
        cost_label: t.get(cost_label),
        cost: field(again.map(|typed| &typed.custo), kept.cost),
        paid_label: t.get(paid_label),
        paid: field(again.map(|typed| &typed.pago), kept.paid),
        charges,
        charge,
    })
}

fn charge_address(patron: PatronId, request: RequestId) -> String {
    format!(
        "/equipe/leitores/{}/conta/debito?pedido={}",
        patron.0, request.0
    )
}

/// What the form of the section asks for.
pub(super) fn price(request: RequestId, done: &Done) -> RequestCommand {
    // What is no amount is refused as one below nothing, with the same words.
    let amount =
        |typed: &str| (!typed.trim().is_empty()).then(|| typed_amount(typed).unwrap_or(Money(-1)));
    RequestCommand::Price {
        request,
        row_version: done.versao,
        cost: amount(&done.custo),
        paid: amount(&done.pago),
    }
}

/// The request `number` in the form that charges `patron`, and what the form starts with;
/// `None` when it is not theirs, or not for this account to see.
pub(crate) async fn charge_about(
    state: &AppState,
    session: &ActiveSession,
    patron: PatronId,
    number: i64,
) -> Option<(EntryAbout, EntryTyped)> {
    let sees = [
        Permission::InterlibraryView,
        Permission::InterlibraryRequests,
    ];
    if !sees.into_iter().any(|one| session.identity.can(one)) {
        return None;
    }
    let port = Arc::clone(state.modules.requests()?);
    let (actor, request) = (session.identity.id, RequestId(number));
    let kept = super::requests::with(&port, move |port| port.request(actor, request))
        .await
        .ok()??;
    if !matches!(kept.row.asker, AskerSeen::Patron { id, .. } if id == patron) {
        return None;
    }
    let t = &state.inner.i18n;
    let sum = |of: fn(&elzevir_app::interlibrary::requests::ChargeMade) -> Money| {
        Money(kept.charges.iter().map(|one| of(one).0).sum())
    };
    let about = EntryAbout {
        request: number,
        text: t.get_with(
            "account-manual-about-request",
            "number",
            &number.to_string(),
        ),
        url: address(request),
        already: (!kept.charges.is_empty()).then(|| {
            words::charged(
                t,
                "account-manual-charged-already",
                sum(|one| one.amount),
                sum(|one| one.owed),
            )
        }),
    };
    let typed = EntryTyped {
        amount: kept.cost.map_or_else(String::new, |cost| money(t, cost)),
        reason: t.get("account-manual-request-reason"),
        barcode: String::new(),
    };
    Some((about, typed))
}
