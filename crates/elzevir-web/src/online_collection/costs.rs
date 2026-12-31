// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/acervo-online/pacotes/{package}/custo`: what the library paid for a package and
//! what each use of it cost (docs/specs/acquisitions/electronic-resources.md, section 10).

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::invoices::{InvoiceId, StoredInvoice};
use elzevir_app::online_collection::costs::{
    CostCommand, CostRefusal, CostedTitles, MAX_PAYMENTS, PackageCost, Payment, PaymentId, YearCost,
};
use elzevir_app::online_collection::packages::{Package, PackageId};
use elzevir_app::online_collection::{OnlineCommand, OnlineError, OnlineRefusal};
use elzevir_app::staff::Permission;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::cost_per_use::PaidMonths;
use elzevir_domain::acquisitions::counter::Month;
use elzevir_domain::acquisitions::totals::{Balance, PriceRounding};
use elzevir_web_templates::{
    I18n, Notice, OnlineCostPage, OnlineCostYear, OnlineInput, OnlinePayment, OnlineSaid,
    OnlineSection,
};

use super::forms::{Said as _, Typed, Unread, numbered};
use super::titles::{ok, refused};
use super::usage_words::{month, report_name};
use super::{PACKAGES, Port, SEES, failed, found, go, notice, now, opened, with};
use crate::budgets::{amount_text, balance_text, decimal_mark};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Who may say what pays for a package (item 58), besides seeing invoices.
const NEEDED: [Permission; 1] = [Permission::OnlinePackages];
/// Whose amounts these are.
const INVOICES: [Permission; 1] = [Permission::Invoices];

/// The page of the cost of the package.
pub(super) fn address(package: PackageId) -> String {
    format!("{PACKAGES}/{}/custo", package.0)
}

/// Whether the session may see amounts of invoices, and there are invoices to see.
pub(super) fn sees(state: &AppState, session: &ActiveSession) -> bool {
    state.invoices.is_some() && session.identity.can(Permission::Invoices)
}

/// The way from the package to its cost, for who may see it.
pub(super) fn on_package(
    state: &AppState,
    session: &ActiveSession,
    package: PackageId,
) -> Option<OnlineSaid> {
    sees(state, session).then(|| OnlineSaid {
        href: Some(address(package)),
        text: state.inner.i18n.get("online-cost"),
    })
}

/// `GET /equipe/acervo-online/pacotes/{package}/custo`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(package): Path<i64>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &SEES) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !sees(&state, &session) {
        return crate::refusal::lacks(&INVOICES);
    }
    let id = PackageId(package);
    let notice = notice(&state, &headers, &session, &address(id));
    page(&state, (&session, &port), id, (None, notice)).await
}

/// The form of a new payment before anybody typed in it: the whole of this year.
fn fresh(year: i16) -> Typed {
    let mut form = Typed::default();
    form.put("de", format!("01/{year}"));
    form.put("ate", format!("12/{year}"));
    form
}

/// The month in the field, as `01/2026` or in the other ways the reports write it.
fn typed_month(form: &Typed, name: &str, label: &'static str) -> Result<Month, Unread> {
    let text = form.text(name);
    let text = text.trim();
    let read = || {
        let (month, year) = text.split_once('/')?;
        (year.len() == 4).then(|| Month::new(year.parse().ok()?, month.parse().ok()?))?
    };
    read().or_else(|| Month::read(text)).ok_or(Unread(label))
}

/// The invoices of the vendor of the package, for the form to choose from.
async fn invoices(state: &AppState, package: &Package) -> Vec<StoredInvoice> {
    let (Some(invoices), Some(vendor)) = (state.invoices.clone(), package.details.vendor) else {
        return Vec::new();
    };
    // A list that cannot be read offers none, and the writer checks the invoice again.
    tokio::task::spawn_blocking(move || invoices.vendor_invoices(vendor).ok())
        .await
        .ok()
        .flatten()
        .unwrap_or_default()
}

/// The page, with what was typed and not saved, if anything, and what was done.
async fn page(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    id: PackageId,
    (typed, notice): (Option<Typed>, Option<Notice>),
) -> Response {
    let read = with(port, move |port| {
        let Some(package) = port.package(id)? else {
            return Ok(None);
        };
        Ok(port.package_cost(id)?.map(|cost| (package, cost)))
    });
    let (package, cost) = match found(read.await) {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let changes = session.identity.can(Permission::OnlinePackages);
    let warns = typed.is_some();
    let is_refused = notice.as_ref().is_some_and(|notice| notice.refused);
    let mut nothing = None;
    let mut form = None;
    if changes {
        let taken: Vec<InvoiceId> = cost.payments.iter().map(|one| one.invoice).collect();
        let mut free = invoices(state, &package).await;
        free.retain(|one| !taken.contains(&one.id));
        if package.details.vendor.is_none() {
            nothing = Some(t.get("online-cost-no-vendor"));
        } else if free.is_empty() {
            nothing = Some(t.get("online-cost-no-invoice"));
        } else {
            let typed = typed.unwrap_or_else(|| fresh(now(state).0.year()));
            form = Some(section(t, &typed, &free, warns || notice.is_none()));
        }
    }
    let mut response = render(&OnlineCostPage {
        t,
        csrf: &session.csrf,
        url: address(id),
        back: OnlineSaid {
            href: Some(format!("{PACKAGES}/{}", id.0)),
            text: package.details.name.clone(),
        },
        title: t.get_with("online-cost-of", "name", &package.details.name),
        notice,
        payments: cost
            .payments
            .iter()
            .map(|one| payment(t, one, changes))
            .collect(),
        years: cost.years().into_iter().map(|one| year(t, &one)).collect(),
        no_years: no_years(t, &cost),
        whole: (cost.titles == CostedTitles::WholePlatform)
            .then(|| t.get("online-cost-whole-platform")),
        form,
        nothing,
        warns,
    });
    if is_refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

fn payment(t: &I18n, one: &Payment, changes: bool) -> OnlinePayment {
    OnlinePayment {
        id: one.id.0,
        href: format!("{}/{}", crate::invoices::LIST, one.invoice.0),
        number: one.number.clone(),
        months: stretch(t, one.months),
        amount: amount_text(t, one.amount),
        removes: changes,
    }
}

fn stretch(t: &I18n, months: PaidMonths) -> String {
    if months.from == months.to {
        return month(t, months.from);
    }
    let (first, last) = (month(t, months.from), month(t, months.to));
    t.get_texts("online-covers-both", &[("first", &first), ("last", &last)])
}

/// A year of a report, with the months it has when they are not the twelve.
fn year(t: &I18n, one: &YearCost) -> OnlineCostYear {
    let months = i64::try_from(one.months).unwrap_or(i64::MAX);
    OnlineCostYear {
        year: one.year.to_string(),
        report: report_name(t, &one.report),
        kind: t.get(&format!("online-metric-{}", one.metric.name())),
        months: t.get_numbers("online-cost-months", &[("count", months.unsigned_abs())]),
        paid: balance_text(t, one.paid),
        uses: one.uses.to_string(),
        each: match one.each {
            Some(each) if one.paid != Balance::ZERO => balance_text(t, each),
            _ => t.get("online-cost-none"),
        },
    }
}

/// Why no use is shown; empty when some is.
fn no_years(t: &I18n, cost: &PackageCost) -> String {
    let key = match cost.titles {
        CostedTitles::NoPlatform => "online-cost-no-platform",
        CostedTitles::NoList => "online-cost-no-list",
        _ if cost.reported.is_empty() => "online-cost-no-report",
        _ if cost.uses.is_empty() => "online-cost-no-use",
        _ => return String::new(),
    };
    t.get(key)
}

/// The form of a new payment.
fn section(t: &I18n, form: &Typed, free: &[StoredInvoice], focus: bool) -> OnlineSection {
    let named = free.iter().map(|one| {
        let day = one.invoice.billed_on.or(one.invoice.shipped_on);
        let name = match day {
            None => one.invoice.number.clone(),
            Some(day) => t.get_texts(
                "online-cost-invoice-of",
                &[
                    ("number", &one.invoice.number),
                    ("day", &super::words::day(t, day)),
                ],
            ),
        };
        (one.id.0, name)
    });
    let options = numbered(t.get("online-cost-choose"), named);
    OnlineSection {
        title: t.get("online-cost-add"),
        hint: Some(t.get("online-cost-add-hint")),
        fields: vec![
            form.field(t, "nota", "online-cost-invoice", options)
                .focused(focus),
            form.field(t, "valor", "online-cost-amount", OnlineInput::Line(30))
                .helped(t, "online-cost-amount-hint"),
            form.field(t, "de", "online-cost-from", OnlineInput::Line(10))
                .required(),
            form.field(t, "ate", "online-cost-to", OnlineInput::Line(10))
                .helped(t, "online-cost-month-hint")
                .required(),
        ],
        ..OnlineSection::default()
    }
}

/// What the form says.
fn addition(
    t: &I18n,
    form: &Typed,
    package: PackageId,
    (free, rounding): (&[StoredInvoice], PriceRounding),
) -> Result<CostCommand, Unread> {
    let chosen = form.number("nota", "online-cost-invoice")?;
    let invoice = free
        .iter()
        .find(|one| Some(one.id.0) == chosen)
        .ok_or(Unread("online-cost-invoice"))?;
    let amount = match form.text("valor").trim() {
        "" => None,
        typed => {
            Some(Amount::parse(typed, decimal_mark(t)).map_err(|_| Unread("online-cost-amount"))?)
        }
    };
    Ok(CostCommand::Add {
        package,
        invoice: invoice.id,
        number: invoice.invoice.number.clone(),
        amount,
        months: PaidMonths {
            from: typed_month(form, "de", "online-cost-from")?,
            to: typed_month(form, "ate", "online-cost-to")?,
        },
        rounding,
    })
}

/// `POST /equipe/acervo-online/pacotes/{package}/custo`.
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(package): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !sees(&state, &session) {
        return crate::refusal::lacks(&INVOICES);
    }
    let Some(typed) = Typed::sent(pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &typed.text("csrf")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let id = PackageId(package);
    let kept = match found(with(&port, move |port| port.package(id)).await) {
        Ok(kept) => kept,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let (command, done, keeps) = match typed.text("acao").as_str() {
        "juntar" => {
            let free = invoices(&state, &kept).await;
            let rounding = state.technical().price_rounding().value;
            let command = addition(t, &typed, id, (&free, rounding));
            (command, "online-cost-added", true)
        }
        "tirar" => {
            let payment = PaymentId(typed.text("pagamento").parse().unwrap_or_default());
            let command = CostCommand::Remove {
                package: id,
                payment,
                number: typed.text("numero"),
            };
            (Ok(command), "online-cost-removed", false)
        }
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    let said = match command {
        Err(Unread(label)) => super::words::unread(t, label),
        Ok(command) => {
            let actor = session.identity.id;
            let command = OnlineCommand::Cost(command);
            match with(&port, move |port| port.change_online(actor, command)).await {
                Ok(_) => return go(&state, (&headers, &session), &address(id), ok(t.get(done))),
                Err(OnlineError::Refused(OnlineRefusal::Cost(refusal))) => said_of_cost(t, refusal),
                Err(error) => return failed(&error, &NEEDED),
            }
        }
    };
    let shown = (keeps.then_some(typed), Some(refused(said)));
    page(&state, (&session, &port), id, shown).await
}

/// Why nothing was changed, with what to do about it.
fn said_of_cost(t: &I18n, refusal: CostRefusal) -> String {
    match refusal {
        CostRefusal::UnknownPackage => t.get("online-refused-package-unknown"),
        CostRefusal::UnknownInvoice | CostRefusal::UnknownPayment => {
            t.get("online-cost-refused-changed")
        }
        CostRefusal::OtherVendor => t.get("online-cost-refused-vendor"),
        CostRefusal::Twice => t.get("online-cost-refused-twice"),
        CostRefusal::BadMonths => t.get("online-cost-refused-months"),
        CostRefusal::OverInvoice(left) => {
            let left = balance_text(t, Balance::from_millionths(left.0));
            t.get_with("online-cost-refused-over", "left", &left)
        }
        CostRefusal::TooMany => t.get_with(
            "online-cost-refused-many",
            "most",
            &MAX_PAYMENTS.to_string(),
        ),
        CostRefusal::InvoicesDenied => t.get("online-cost-refused-invoices"),
    }
}

/// What a command did, for the History of the package and of the invoice (item 58).
pub(super) fn logged(t: &I18n, command: &CostCommand) -> String {
    match command {
        CostCommand::Add {
            number,
            amount,
            months,
            ..
        } => {
            let months = stretch(t, *months);
            match amount {
                Some(amount) => t.get_texts(
                    "trail-online-cost-added",
                    &[
                        ("number", number),
                        ("amount", &amount_text(t, *amount)),
                        ("months", &months),
                    ],
                ),
                None => t.get_texts(
                    "trail-online-cost-added-whole",
                    &[("number", number), ("months", &months)],
                ),
            }
        }
        CostCommand::Remove { number, .. } => {
            t.get_with("trail-online-cost-removed", "number", number)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_month_is_typed_as_people_write_it() {
        let read = |text: &str| {
            let mut form = Typed::default();
            form.put("de", text);
            typed_month(&form, "de", "rotulo")
        };
        let january = Ok(Month::new(2026, 1).unwrap());
        for text in ["01/2026", " 1/2026 ", "2026-01", "jan/2026"] {
            assert_eq!(read(text), january, "{text}");
        }
        for text in ["", "13/2026", "2026", "01/26x"] {
            assert_eq!(read(text), Err(Unread("rotulo")), "{text}");
        }
    }
}
