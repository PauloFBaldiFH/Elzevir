// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's side of the wall: loans, lending by barcode, renewing and returning, and
//! the checkin desk (interface §18.3; docs/specs/circulation/checkout.md,
//! devolucao.md, renovacao.md and suspensao.md).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, RawForm, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::code_list::without;
use elzevir_app::desk_exceptions::DeskException;
use elzevir_app::item_status::{LostFound, NoRefund};
use elzevir_app::loans::{
    CheckedIn, CheckedOut, CheckinRefusal, CheckinRequest, CheckoutRefusal, CheckoutRequest,
    DuePreview, LoanDesk, RenewRefusal, RenewRequest, Renewed,
};
use elzevir_app::patrons::{Patron, PatronCommand, PatronDesk, ReadingHistory};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::checkin::Destination;
use elzevir_domain::checkout::{Alert, Confirm};
use elzevir_domain::high_holds::HighHolds;
use elzevir_domain::hold::{HoldMatch, HoldPickup};
use elzevir_domain::patron::PatronId;
use elzevir_domain::suspension::SuspensionEnd;
use elzevir_domain::written_forms::AmountForm;
use elzevir_web_templates::{
    AsideForm, AutomaticRenewalBox, CodeList, DeskOption, ExceptionFields, HoldExceptionForm, I18n,
    MessagesPanel, Notice, NoticeRow, PartsForm, PatronAlertRow, PatronBookingRow,
    PatronRoutingRow, PatronSection, ReadingLine, ReturnWhen, SendForm, StaffCheckin, StaffPatron,
};
use jiff::Zoned;
use serde::Deserialize;

use crate::after_post::{self, Kept};
use crate::bookings::when::begins;
use crate::checkin_line::{ItemRead, facts, next_step, refused_next_step};
use crate::chosen_due::ChosenDue;
use crate::on_the_spot::PostedException;
use crate::patron_account::account_rows;
use crate::patron_card::{ZoomScreen, header, loan_lines, zoom};
use crate::patrons::{clock, failed, full_name, shown, today};
use crate::rental_fee_texts::{self, with_fee};
use crate::return_when::{Resolved, ReturnChoice, refused_date, returned_line};
use crate::security::tokens_match;
use crate::service::CardRead;
use crate::session::ActiveSession;
use crate::undo_checkout::LentNow;
use crate::{AppState, render};

/// What the last circulation action left on the page.
#[derive(Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent marks the page shows, as in the template it fills"
)]
pub(crate) struct Outcome {
    pub(crate) notices: Vec<Notice>,
    /// The barcode to keep in the box, when a checkout waits for confirmation.
    pub(crate) barcode: String,
    pub(crate) confirm: bool,
    /// The confirmation may keep the loan period although many patrons wait
    /// (high-holds.md, item 13).
    pub(crate) keep_offer: bool,
    /// Whether that was chosen already.
    pub(crate) keeps_period: bool,
    /// The fields of the exception form, when the operation needs a desk exception
    /// (desk-exceptions.md, items 10 and 39).
    pub(crate) exception: Option<ExceptionFields>,
    /// What the exception form does: lend (`except`), renew (`renew-except`) or undo a
    /// checkout (`undo`), which asks for a reason too.
    pub(crate) exception_op: &'static str,
    /// The minimal record offered when nothing has the code read (desk-record.md, item 18).
    pub(crate) desk_record: Option<elzevir_web_templates::DeskRecordOffer>,
    /// Whether the focus goes to the exception's reason instead of the barcode field.
    pub(crate) exception_focus: bool,
    /// The on-site box stays ticked while a checkout waits for confirmation.
    pub(crate) on_site: bool,
    /// What the catalog has for a code no Item has (desk-search.md).
    pub(crate) found: Option<elzevir_web_templates::DeskFound>,
    /// Whether the box that marks the loan to renew itself stays ticked.
    pub(crate) automatic_renewal: bool,
    /// The note typed for a hold that was refused.
    pub(crate) hold_note: String,
    /// The hold the rules refuse and a desk exception would place (desk-exceptions.md,
    /// item 37).
    pub(crate) hold_exception: Option<HoldExceptionForm>,
    pub(crate) desk: Option<BranchId>,
    /// The barcode just lent, whose cord is drawn.
    pub(crate) lent: Option<String>,
    /// The credit whose receipt is offered beside the notice (account.md, item 37).
    pub(crate) receipt: Option<i64>,
    /// Whether that receipt goes to the printer by itself (receipts.md, item 13).
    pub(crate) print_receipt: bool,
    /// What the staff asked to see whole, which is logged before it is shown (§18.4).
    pub(crate) reveal: Reveal,
    /// The page of ended messages, and a refused message to keep in its form
    /// (patron-messages.md, item 5 and edge case 1).
    pub(crate) messages: crate::patron_messages::Shown,
    /// The list of codes: what each did, and what to keep in its field (barcode-scan.md,
    /// items 24 and 25).
    pub(crate) codes: CodeList,
    /// The section of the third zone the answer opens: the one asked for by address, or
    /// the one the action belongs to (interface §24.2, item 8).
    pub(crate) section: Option<PatronSection>,
    /// The Item that waits for confirmation and whose due date is told first
    /// (checkout.md, item 31).
    pub(crate) awaiting: Option<String>,
    /// The marks of what the page asks to confirm, which the confirmation sends back
    /// (checkout.md, item 24a).
    pub(crate) asked: Option<String>,
    /// What the answer to a checkout leaves in the "Return by" field; without one, the
    /// field shows what the service keeps (checkout.md, item 35).
    pub(crate) chosen_due: Option<ChosenDue>,
}

/// What the record shows only on an explicit, logged request.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Reveal {
    /// Nothing was asked for.
    #[default]
    Nothing,
    /// The whole CPF (interface §18.4).
    Cpf,
    /// The contacts a library hides at the desk (docs/specs/circulation/patrons.md, item 8a).
    Contacts,
}

impl Outcome {
    /// The answer to an action of `section`, at the desk the form named.
    pub(crate) fn of(section: PatronSection, desk: Option<BranchId>) -> Self {
        Self {
            desk,
            section: Some(section),
            ..Self::default()
        }
    }

    /// The status the record answers with: a minimal record sent back to be corrected or
    /// confirmed is a refusal too.
    fn status(&self) -> StatusCode {
        if self.desk_record.as_ref().is_some_and(|offer| offer.open) {
            StatusCode::UNPROCESSABLE_ENTITY
        } else {
            status_of(&self.notices)
        }
    }

    /// The page as the form left it, with what a refused reading `found`. When the patron
    /// already has the Item nothing is left to lend, so its code leaves the list and the
    /// chosen date goes as after a checkout.
    fn refused(
        mut self,
        found: Self,
        (form, chosen): (&CirculationForm, ChosenDue),
        refusal: &CirculationRefusal,
    ) -> Self {
        if found.done() && on_loan_already(refusal) {
            self.codes.text = without(&form.codes, form.code());
            self.chosen_due = Some(chosen.after_checkout(&self.codes.text));
        }
        Self {
            desk: self.desk,
            section: self.section,
            codes: self.codes,
            chosen_due: self.chosen_due,
            ..found
        }
    }

    /// Whether the operation was done and leaves nothing to answer on the page.
    fn done(&self) -> bool {
        status_of(&self.notices) == StatusCode::OK
            && !self.confirm
            && self.exception.is_none()
            && self.desk_record.is_none()
            && self.reveal == Reveal::Nothing
    }
}

pub(crate) fn now(state: &AppState) -> Zoned {
    jiff::Timestamp::now().to_zoned(state.inner.config.time_zone.clone())
}

/// A due date as shown: the day, and the time unless it is the end of the day.
pub(crate) fn due_text(t: &I18n, due: &Zoned) -> String {
    t.forms().due(t.language(), due.datetime())
}

pub(crate) fn ok(text: String) -> Notice {
    Notice {
        refused: false,
        text,
    }
}

pub(crate) fn refused(text: String) -> Notice {
    Notice {
        refused: true,
        text,
    }
}

pub(crate) fn suspension_text(
    t: &I18n,
    end: SuspensionEnd,
    day_key: &str,
    lifted_key: &str,
) -> String {
    match end {
        SuspensionEnd::Day(day) => t.get_with(day_key, "date", &shown(t, day)),
        SuspensionEnd::WhenLifted => t.get(lifted_key),
    }
}

/// An amount as the interface shows it: two decimals, in the library's form, whose thousands
/// are grouped, or with the language's separator alone while the library has not chosen
/// (docs/specs/opac/written-forms.md, item 3).
pub(crate) fn money(t: &I18n, Money(cents): Money) -> String {
    let form = t.forms().amount;
    if form != AmountForm::Language {
        return form.write(t.language(), i128::from(cents));
    }
    let sign = if cents < 0 { "-" } else { "" };
    let cents = cents.unsigned_abs();
    format!(
        "{sign}{}{}{:02}",
        cents / 100,
        t.decimal_separator(),
        cents % 100
    )
}

/// The notices of a refused command. A refused checkout or renewal is explained by
/// [`crate::loan_refusals::loan_refusal_notices`], which names the rule that decided.
pub(crate) fn refusal_notices(t: &I18n, refusal: &CirculationRefusal) -> Vec<Notice> {
    let most = crate::charge_reduction::most_notice(t, refusal);
    let said = most.or_else(|| crate::cash::no_session(t, refusal));
    let text = || match refusal {
        CirculationRefusal::Checkin(CheckinRefusal::PartsToCheck(parts)) => {
            t.get_with(refusal.message_key(), "parts", parts)
        }
        _ => t.get(refusal.message_key()),
    };
    vec![said.unwrap_or_else(|| refused(text()))]
}

/// What finding a lost Item did to its charges
/// (docs/specs/circulation/lost-items.md, item 15).
pub(crate) fn found_notices(t: &I18n, found: &LostFound) -> Vec<Notice> {
    let mut notices = Vec::new();
    if let Some(amount) = found.lost_refunded {
        notices.push(ok(t.get_with(
            "checkin-lost-refunded",
            "amount",
            &money(t, amount),
        )));
    }
    if let Some(amount) = found.processing_refunded {
        notices.push(ok(t.get_with(
            "checkin-processing-refunded",
            "amount",
            &money(t, amount),
        )));
    }
    if let Some(amount) = found.in_kind {
        notices.push(refused(t.get_with(
            "found-item-settled-in-kind",
            "amount",
            &money(t, amount),
        )));
    }
    if found.restored {
        notices.push(ok(t.get("checkin-lost-fine-restored")));
    }
    if let Some(amount) = found.credits_used {
        notices.push(ok(t.get_with(
            "credits-paid-by-themselves",
            "amount",
            &money(t, amount),
        )));
    }
    if found.renewed > 0 {
        let count = u64::from(found.renewed);
        notices.push(ok(
            t.get_numbers("credits-renewed-loans", &[("count", count)])
        ));
    }
    // A term of the library kept the charge: the fact, the value, the choice and the way out.
    if let Some(kept) = found.no_refund {
        let (key, days, limit) = match kept {
            NoRefund::CameBackLate { days, limit } => ("found-item-came-back-late", days, limit),
            NoRefund::PaidLongAgo { days, limit } => ("found-item-paid-long-ago", days, limit),
        };
        let texts = [("days", days.to_string()), ("limit", limit.to_string())];
        let texts = texts.each_ref().map(|(name, text)| (*name, text.as_str()));
        notices.push(refused(t.get_texts(key, &texts)));
    }
    // A new debt, flagged like the fine of a late checkin; only a checkin charges it.
    if let Some(amount) = found.charged {
        notices.push(refused(t.get_with(
            "checkin-lost-fine-charged",
            "amount",
            &money(t, amount),
        )));
    }
    notices
}

/// The lines about the overdue fine a late return, or the renewal of a late loan, charged, how
/// much of it is left to pay, and what had been paid over it (docs/specs/circulation/account.md,
/// items 5a and 9). A fine with nothing left to pay asks nothing of the desk.
pub(crate) fn fined(
    t: &I18n,
    (fine, owed, overpaid): (Option<Money>, Money, Option<Money>),
) -> impl Iterator<Item = Notice> {
    let fine = fine.map(|fine| {
        let amount = money(t, fine);
        if owed.0 <= 0 {
            ok(t.get_with("checkin-fined-settled", "amount", &amount))
        } else if owed < fine {
            let texts = [("amount", &*amount), ("owed", &money(t, owed))];
            refused(t.get_texts("checkin-fined-in-part", &texts))
        } else {
            refused(t.get_with("checkin-fined", "amount", &amount))
        }
    });
    let overpaid =
        overpaid.map(|over| ok(t.get_with("checkin-overpaid", "amount", &money(t, over))));
    fine.into_iter().chain(overpaid)
}

/// The branches with their names, and the one the desk is at.
pub(crate) async fn desks(
    state: &AppState,
    at: Option<BranchId>,
) -> Result<Vec<DeskOption>, Response> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let Ok(Ok(codes)) = tokio::task::spawn_blocking(move || catalog.codes()).await else {
        return Err(StatusCode::SERVICE_UNAVAILABLE.into_response());
    };
    let selected = at.or_else(|| codes.branches.first().map(|branch| branch.id));
    Ok(codes
        .branches
        .into_iter()
        .map(|branch| DeskOption {
            id: branch.id.0,
            selected: Some(branch.id) == selected,
            name: branch.name,
        })
        .collect())
}

/// The branches where a hold may be picked up, with `at` chosen when it is one of them
/// (docs/specs/circulation/holds.md, item 5b).
///
/// Koha: `reserve/request.pl`, which lists the libraries with `pickup_location` on.
pub(crate) async fn pickups(
    state: &AppState,
    at: Option<BranchId>,
) -> Result<Vec<DeskOption>, Response> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let Ok(Ok(codes)) = tokio::task::spawn_blocking(move || catalog.codes()).await else {
        return Err(StatusCode::SERVICE_UNAVAILABLE.into_response());
    };
    Ok(codes
        .pickup_branches()
        .map(|branch| DeskOption {
            id: branch.id.0,
            selected: Some(branch.id) == at,
            name: branch.name.clone(),
        })
        .collect())
}

/// Where a desk form starts: the branch the last action named, and otherwise the session's
/// active branch (docs/specs/operations/staff-profiles.md, item 54).
pub(crate) async fn desk_at(
    state: &AppState,
    session: &ActiveSession,
    named: Option<BranchId>,
) -> Option<BranchId> {
    match named {
        Some(desk) => Some(desk),
        None => crate::active_branch::active(state, session).await,
    }
}

/// The session, the patron desk and the loan desk.
pub(crate) type Opened = (ActiveSession, Arc<dyn PatronDesk>, Arc<dyn LoanDesk>);

/// The History pages of patrons, their holds and account lines, and Items
/// (docs/specs/catalog/history.md, sections 5 to 8).
fn history_routes() -> axum::Router<AppState> {
    use axum::routing::get;
    axum::Router::new()
        .route(
            "/equipe/leitores/{id}/historico",
            get(crate::patron_trail::history),
        )
        .route(
            "/equipe/leitores/{id}/reservas/{hold}/historico",
            get(crate::patron_part_trail::hold),
        )
        .route(
            "/equipe/leitores/{id}/conta/{line}/historico",
            get(crate::patron_part_trail::account_line),
        )
        .route(
            "/equipe/circulacao/exemplar/{id}/historico",
            get(crate::item_trail::history),
        )
        .merge(crate::entity_trail::routes())
        .merge(crate::register_trail::routes())
}

/// What is done with the patron's account.
fn account_routes() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route(
            "/equipe/leitores/{id}/conta",
            post(crate::patron_account::pay),
        )
        .route(
            "/equipe/leitores/{id}/conta/{line}/recibo",
            get(crate::credit_receipt::print),
        )
        .route(
            "/equipe/leitores/{id}/conta/debito",
            get(crate::manual_entry::charge_form).post(crate::manual_entry::charge),
        )
        .route(
            "/equipe/leitores/{id}/conta/credito",
            get(crate::manual_entry::credit_form).post(crate::manual_entry::credit),
        )
        .route(
            "/equipe/leitores/{id}/conta/{line}/desconto",
            get(crate::charge_reduction::discount_form).post(crate::charge_reduction::discount),
        )
        .route(
            "/equipe/leitores/{id}/conta/{line}/reembolso",
            get(crate::charge_reduction::refund_form).post(crate::charge_reduction::refund),
        )
        .route(
            "/equipe/circulacao/formas-de-pagamento",
            get(crate::patron_payment_methods::methods).post(crate::patron_payment_methods::change),
        )
}

/// The enrolment of a patron, from their record.
fn enrolment_routes() -> axum::Router<AppState> {
    use axum::routing::post;
    axum::Router::new()
        .route(
            "/equipe/leitores/{id}/matricula",
            post(crate::patron_enrolment::renew),
        )
        .route(
            "/equipe/leitores/{id}/carteirinha",
            post(crate::patron_enrolment::replace_card),
        )
        .route(
            "/equipe/leitores/{id}/mesclar",
            post(crate::patron_enrolment::merge),
        )
}

/// The routes that lend, renew and undo a checkout on the record.
fn loan_routes() -> axum::Router<AppState> {
    use axum::routing::post;
    axum::Router::new()
        .route("/equipe/leitores/{id}/circulacao", post(circulate))
        .route(
            "/equipe/leitores/{id}/registro-minimo",
            post(crate::desk_record_loan::register_and_lend),
        )
        .route(
            "/equipe/leitores/{id}/emprestimos",
            post(crate::patron_loans::renew),
        )
        .route(
            "/equipe/leitores/{id}/desfazer",
            post(crate::undo_checkout::undo),
        )
}

/// The work lists of holds: those waiting for pickup, with their slips, and the queues by
/// title.
fn hold_routes() -> axum::Router<AppState> {
    use axum::routing::get;
    axum::Router::new()
        .route(
            "/equipe/circulacao/reservas/{hold}/papeleta",
            get(crate::hold_slip::slip),
        )
        .route(
            crate::waiting_holds::PATH,
            get(crate::waiting_holds::waiting_holds).post(crate::waiting_holds::act),
        )
        .merge(crate::hold_queue::routes())
        .merge(crate::title_holds::routes())
        .merge(crate::recalls::routes())
        .merge(crate::bookings::routes())
}

/// The statuses of an Item, their names and what the desk changes by itself, and its pieces.
fn status_routes() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route(
            crate::kit_pieces::PATH,
            get(crate::kit_pieces::show).post(crate::kit_pieces::count),
        )
        .route(
            "/equipe/circulacao/pecas/lista",
            post(crate::kit_pieces::write_list),
        )
        .route(
            "/equipe/circulacao/pecas/exemplares",
            post(crate::kit_pieces::change_items),
        )
        .route(
            "/equipe/circulacao/exemplar",
            get(crate::item_status::item_status).post(crate::item_status::change_status),
        )
        .route(
            "/equipe/circulacao/situacoes",
            get(crate::item_status::status_names).post(crate::item_status::change_name),
        )
        .route(
            "/equipe/circulacao/situacoes/balcao",
            post(crate::desk_statuses::change),
        )
        .route(
            "/equipe/circulacao/situacoes/lugares",
            post(crate::shelf_rules::change),
        )
        .route(
            "/equipe/circulacao/situacoes/renovacao",
            post(crate::no_renewal::change),
        )
}

/// The circulation routes.
pub(crate) fn routes() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .merge(history_routes())
        .merge(enrolment_routes())
        .merge(loan_routes())
        .merge(hold_routes())
        .merge(restriction_routes())
        .merge(account_routes())
        .merge(status_routes())
        .merge(network_routes())
        .route("/equipe/leitores/{id}", get(record))
        .route("/equipe/leitores/{id}/cpf", post(reveal_cpf))
        .route("/equipe/leitores/{id}/contatos", post(reveal_contacts))
        .route(
            "/equipe/leitores/{id}/leituras",
            get(crate::staff_reading_history::page),
        )
        .route(
            "/equipe/circulacao/motivos",
            get(crate::hold_reasons::reasons).post(crate::hold_reasons::change),
        )
        .route(
            "/equipe/leitores/{id}/reservas",
            post(crate::patron_holds::change),
        )
        .route(
            "/equipe/leitores/{id}/reservas/historico",
            get(crate::hold_history::history),
        )
        .route(
            "/equipe/leitores/{id}/contagens",
            get(crate::loan_counts::page),
        )
        .route(
            "/equipe/leitores/{id}/recibo",
            get(crate::checkout_slip::slip),
        )
        .route(
            "/equipe/leitores/{id}/mensagens",
            post(crate::patron_messages::change),
        )
        .route(
            "/equipe/circulacao/devolucao",
            get(checkin_desk).post(check_in),
        )
        .route(
            "/equipe/circulacao/renovacao",
            get(crate::renewal_desk::desk).post(crate::renewal_desk::renew),
        )
        .route(
            "/equipe/circulacao/limites",
            get(crate::transfer_limits::limits).post(crate::transfer_limits::change),
        )
        .route(
            "/equipe/circulacao/transferencias",
            get(crate::transfers::transfers).post(crate::transfers::change),
        )
        .route(
            crate::holds_to_pull::PATH,
            get(crate::holds_to_pull::holds_to_pull),
        )
        .route(
            crate::branch_shipments::PATH,
            get(crate::branch_shipments::show_list).post(crate::branch_shipments::change),
        )
        .route(
            "/equipe/circulacao/remessas/{id}",
            get(crate::branch_shipments::show_one),
        )
        .route(
            crate::items_not_found::PATH,
            get(crate::items_not_found::show).post(crate::items_not_found::found),
        )
        .route(
            "/equipe/circulacao/separar/{item}/nao-encontrado",
            post(crate::holds_to_pull::not_on_shelf),
        )
        .route(
            "/equipe/circulacao/atrasados",
            get(crate::overdue_loans::list),
        )
        .route(
            "/equipe/circulacao/avisos",
            get(crate::print_notices::print_notices).post(crate::print_notices::mark_printed),
        )
        .route(
            crate::notice_center::PATH,
            get(crate::notice_center::center).post(crate::notice_center::resend),
        )
        .route(
            "/equipe/circulacao/devolucao/reserva",
            post(crate::patron_holds::set_aside),
        )
        .route("/equipe/acervo/emprestar", post(crate::pill_loans::lend))
        .route(
            "/equipe/circulacao/exemplar/{id}",
            get(crate::pill_loans::to_patron),
        )
}

/// What the branches of a network keep together.
fn network_routes() -> axum::Router<AppState> {
    use axum::routing::get;
    axum::Router::new()
        .route(
            crate::branch_groups::PATH,
            get(crate::branch_groups::show).post(crate::branch_groups::change),
        )
        .route(
            crate::branch_desks::PATH,
            get(crate::branch_desks::show).post(crate::branch_desks::change),
        )
        .route(
            crate::pull_order::PATH,
            get(crate::pull_order::show).post(crate::pull_order::change),
        )
}

/// The restrictions of a patron, and the types the library keeps.
fn restriction_routes() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route(
            "/equipe/leitores/{id}/restricoes",
            get(crate::patron_restrictions::restrictions)
                .post(crate::patron_holds::lift_restriction),
        )
        .route(
            "/equipe/leitores/{id}/restricoes/nova",
            post(crate::patron_restrictions::place),
        )
        .route(
            "/equipe/leitores/{id}/restricoes/{restriction}/retirar",
            post(crate::patron_restrictions::lift),
        )
        .route(
            "/equipe/circulacao/restricoes",
            get(crate::patron_restrictions::types).post(crate::patron_restrictions::change_type),
        )
}

/// The desks, for who operates the desk.
pub(crate) fn open(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    open_for(state, headers, Permission::OperateDesk)
}

/// The desks, for who does the back office of circulation (staff-profiles.md, item 41).
pub(crate) fn back_office(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    open_for(state, headers, Permission::CirculationBackOffice)
}

/// The desks, for who holds `needed`: the back office of circulation opens them without
/// operating the desk (docs/specs/operations/staff-profiles.md, item 41).
pub(crate) fn open_for(
    state: &AppState,
    headers: &HeaderMap,
    needed: Permission,
) -> Result<Opened, Box<Response>> {
    let (session, patrons) =
        crate::patrons::open(state, headers, |session| session.identity.can(needed))?;
    let Some(loans) = state.loans.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    Ok((session, patrons, loans))
}

/// Query string of the record.
#[derive(serde::Deserialize)]
pub(crate) struct RecordParams {
    /// `1` right after the patron was registered (patrons.md, item 18a).
    novo: Option<String>,
    /// `trocado` when reading this patron's card ended the service before (interface §24.4,
    /// item 5).
    atendimento: Option<String>,
    /// The page of the ended messages (patron-messages.md, item 5).
    mensagens: Option<String>,
    /// The section to open, by its name in the address (interface §24.2, item 8).
    secao: Option<String>,
}

impl RecordParams {
    /// The section the address names, if the record knows it.
    fn section(&self) -> Option<PatronSection> {
        self.secao.as_deref().and_then(PatronSection::from_slug)
    }
}

/// `GET /equipe/leitores/{id}`: the record, only with the circulation permission, and every
/// opening in the audit log (interface §18.1).
pub(crate) async fn record(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<RecordParams>,
) -> Response {
    match open(&state, &headers) {
        Ok((session, patrons, loans)) => {
            let page_of = after_post::record_page(PatronId(id));
            let mut outcome = match after_post::take(&state, &headers, &session, &page_of) {
                Some(Kept::Record(outcome)) => *outcome,
                _ => Outcome::default(),
            };
            outcome.messages = crate::patron_messages::Shown::page(params.mensagens.as_deref());
            outcome.section = params.section();
            if params.novo.as_deref() == Some("1") {
                outcome
                    .notices
                    .push(ok(state.inner.i18n.get("patron-registered")));
            }
            if params.atendimento.as_deref() == Some("trocado") {
                outcome
                    .notices
                    .push(ok(state.inner.i18n.get("service-changed")));
            }
            page(
                &state,
                &session,
                &headers,
                (patrons, loans),
                PatronId(id),
                outcome,
            )
            .await
        }
        Err(response) => *response,
    }
}

/// The record's links that depend on what the operator may do: edit the patron, suggest a
/// purchase for them, add them to a card batch and print their card through the print
/// form (docs/specs/circulation/patron-cards.md, items 35 and 40).
fn record_links(state: &AppState, session: &ActiveSession, id: PatronId) -> [Option<String>; 4] {
    let keeps = crate::card_batches::keeps_card_batches(state, session);
    [
        session
            .identity
            .can(Permission::EditPatrons)
            .then(|| format!("/equipe/leitores/{}/editar", id.0)),
        crate::staff_bar::works_suggestions(state, session)
            .then(|| format!("/equipe/aquisicao/sugestoes/nova?leitor={}", id.0)),
        keeps.then(|| crate::card_batch_ways::choose_url([id.0])),
        keeps.then(|| crate::card_print::listed_url([id.0])),
    ]
}

/// What the record shows, read through the ports.
type RecordRead = (
    Patron,
    (
        Vec<elzevir_app::loans::PatronLoan>,
        Vec<elzevir_domain::catalog::ItemId>,
    ),
    (
        Vec<elzevir_app::restrictions::HeldRestriction>,
        Vec<elzevir_domain::situation::SituationLine>,
        [Option<DuePreview>; 2],
    ),
    (
        Money,
        Vec<elzevir_app::accounts::AccountLine>,
        Vec<elzevir_app::holds::PatronHold>,
        Vec<elzevir_app::hold_reasons::CancellationReason>,
        // The payment methods, by id and name.
        Vec<(i64, String)>,
    ),
);

/// Logs the opening (and what was asked to be shown), then reads the record; `None` for an unknown
/// patron.
fn read_record(
    (patrons, loans): (&dyn PatronDesk, &dyn LoanDesk),
    (actor, id, reveal): (StaffId, PatronId, Reveal),
    (day, at, instant): (jiff::civil::Date, Option<BranchId>, &Zoned),
    awaiting: Option<&str>,
) -> Result<Option<RecordRead>, elzevir_app::patrons::PatronDeskError> {
    // The opening is logged before the data leaves the server.
    patrons.apply(actor, PatronCommand::View(id))?;
    let asked = match reveal {
        Reveal::Nothing => None,
        Reveal::Cpf => Some(PatronCommand::RevealCpf(id)),
        Reveal::Contacts => Some(PatronCommand::RevealContacts(id)),
    };
    if let Some(asked) = asked {
        patrons.apply(actor, asked)?;
    }
    let Some(patron) = patrons.patron(id)? else {
        return Ok(None);
    };
    let held = loans
        .loans_held_by_others(id, instant)
        .map_err(unavailable)?;
    let suspended = loans.restrictions(id, day).map_err(unavailable)?;
    let owed = loans.owed(id).map_err(unavailable)?;
    let account = loans.account(id).map_err(unavailable)?;
    // Offered beside the amount, so only while something is owed.
    let methods = if owed.0 > 0 {
        let methods = loans.payment_methods().map_err(unavailable)?;
        methods
            .into_iter()
            .map(|one| (one.id.0, one.name))
            .collect()
    } else {
        Vec::new()
    };
    let holds = loans.holds(id, day).map_err(unavailable)?;
    let reasons = if holds.is_empty() {
        Vec::new()
    } else {
        loans.cancellation_reasons().map_err(unavailable)?
    };
    // At the desk's branch, which the checkout box names (patrons.md, item 39).
    let branch = at.unwrap_or(patron.fields.branch);
    let current = loans
        .loans_with_fees(id, Some(branch), instant)
        .map_err(unavailable)?;
    let situation = loans
        .situation(id, branch, instant)
        .map_err(unavailable)?
        .unwrap_or_default();
    let due = |barcode| {
        loans
            .due_preview(id, branch, barcode, instant)
            .map_err(unavailable)
    };
    let dues = [
        due(None)?,
        awaiting.map_or(Ok(None), |code| due(Some(code)))?,
    ];
    Ok(Some((
        patron,
        (current, held),
        (suspended, situation, dues),
        (owed, account, holds, reasons, methods),
    )))
}

/// The zoom the record opens in, its sections and the open one. A section asked for shows
/// only in the full view, so it opens that view; one the record does not have, or none
/// asked for, leaves Registration open (interface §24.2, item 8).
fn sections(
    headers: &HeaderMap,
    session: &ActiveSession,
    asked: Option<PatronSection>,
    has_content: impl Fn(PatronSection) -> bool,
) -> (&'static str, Vec<PatronSection>, PatronSection) {
    let present = PatronSection::present(has_content);
    let open = asked.filter(|section| present.contains(section));
    let zoom = if open.is_some() {
        "full"
    } else {
        zoom(headers, session, ZoomScreen::PatronRecord)
    };
    (zoom, present, open.unwrap_or(PatronSection::Registration))
}

/// Runs `read` off the async threads.
async fn blocking<T: Send + 'static>(
    read: impl FnOnce() -> Result<T, elzevir_app::patrons::PatronDeskError> + Send + 'static,
) -> Result<T, elzevir_app::patrons::PatronDeskError> {
    tokio::task::spawn_blocking(read)
        .await
        .unwrap_or_else(|error| {
            Err(elzevir_app::patrons::PatronDeskError::Unavailable(
                error.to_string(),
            ))
        })
}

/// The status the record answers with, from what is said above it. Only a refusal comes
/// first; an action that went through may still ask for attention.
fn status_of(notices: &[Notice]) -> StatusCode {
    if notices.first().is_some_and(|notice| notice.refused) {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    }
}

/// The due date before any reading, and the one of the Item that waits for confirmation
/// (checkout.md, items 30 and 31).
fn due_told(t: &I18n, [usual, awaited]: [Option<DuePreview>; 2]) -> [Option<String>; 2] {
    [
        usual.map(|usual| {
            let due = due_text(t, &usual.due);
            let told = t.get_texts(
                "checkout-due-preview",
                &[("policy", usual.policy.as_str()), ("date", &due)],
            );
            with_fee(t, told, usual.rental)
        }),
        awaited.map(|item| {
            let told = t.get_with("checkout-due-awaiting", "date", &due_text(t, &item.due));
            with_fee(t, told, item.rental)
        }),
    ]
}

/// [`read_record`] off the async workers.
async fn read_record_aside(
    (patrons, loans): (Arc<dyn PatronDesk>, Arc<dyn LoanDesk>),
    who: (StaffId, PatronId, Reveal),
    (day, at, instant): (jiff::civil::Date, Option<BranchId>, Zoned),
    awaiting: Option<String>,
) -> Result<Option<RecordRead>, elzevir_app::patrons::PatronDeskError> {
    blocking(move || {
        let when = (day, at, &instant);
        read_record((&*patrons, &*loans), who, when, awaiting.as_deref())
    })
    .await
}

/// The record read off the async workers, or the answer without it.
fn opened(
    read: Result<Option<RecordRead>, elzevir_app::patrons::PatronDeskError>,
) -> Result<RecordRead, Box<Response>> {
    match read {
        Ok(Some(read)) => Ok(read),
        Ok(None) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Err(error) => Err(Box::new(failed(&error))),
    }
}

/// The record as answered: with the status its notices ask for, and kept by no cache when it
/// shows what was hidden.
fn answered(mut response: Response, status: StatusCode, reveal: Reveal) -> Response {
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    if reveal == Reveal::Nothing {
        response
    } else {
        crate::patron_login::no_store(response)
    }
}

/// The answer to an operation on the record: once done, the record itself says it, opened
/// again, so reloading never repeats the operation; a refusal shows the record at once
/// (docs/specs/catalog/barcode-scan.md, item 31).
pub(crate) async fn answer(
    state: &AppState,
    session: &ActiveSession,
    headers: &HeaderMap,
    ports: (Arc<dyn PatronDesk>, Arc<dyn LoanDesk>),
    id: PatronId,
    mut outcome: Outcome,
) -> Response {
    if outcome.done() {
        let page_of = after_post::record_page(id);
        let address = match outcome.section {
            Some(section) => format!("{page_of}?secao={}", section.slug()),
            None => page_of.clone(),
        };
        let kept = Kept::Record(Box::new(outcome));
        match after_post::see_other(state, (headers, session), (&page_of, &address), kept) {
            Ok(response) => return response,
            Err(Kept::Record(back)) => outcome = *back,
            Err(_) => outcome = Outcome::default(),
        }
    }
    // Boxed: the record reads much, and every operation on it awaits this.
    Box::pin(page(state, session, headers, ports, id, outcome)).await
}

/// What the hold form of the record starts with (holds.md, items 3b and 9).
struct HoldForm {
    pickup: HoldPickup,
    /// Whether it asks for the first day of the hold.
    later: bool,
    /// Whether it takes a request for any edition (any-edition.md, item 22).
    any_edition: bool,
    /// Whether it asks for any Item of one volume (volume-holds.md, item 4).
    volumes: bool,
}

/// What the record shows beside the operations: whether an Item may be used in the library
/// without leaving it, what the hold form starts with, the branches the desk may stand at, the
/// messages of the patron, the loans as lines, what the patron says they already returned,
/// what was sent to them or waits to be, and the name of the account form (account.md, item
/// 37).
struct Beside {
    send: String,
    on_site: bool,
    may_discharge: bool,
    hold_form: HoldForm,
    set_renewal: bool,
    desks: Vec<DeskOption>,
    pickups: Vec<DeskOption>,
    messages: Option<MessagesPanel>,
    loans: Vec<elzevir_web_templates::LoanLine>,
    claims: elzevir_web_templates::PatronClaims,
    sent_notices: Vec<NoticeRow>,
    serial_alerts: Vec<PatronAlertRow>,
    routing_lists: Vec<PatronRoutingRow>,
    /// The Items kept for them between two days (bookings.md, item 20).
    bookings: Vec<PatronBookingRow>,
}

impl Beside {
    /// Whether the section of the notices has something to show.
    fn told(&self) -> bool {
        !(self.sent_notices.is_empty()
            && self.serial_alerts.is_empty()
            && self.routing_lists.is_empty())
    }
}

async fn beside(
    state: &AppState,
    session: &ActiveSession,
    (at, patron): (Option<BranchId>, &Patron),
    loans: Vec<elzevir_web_templates::LoanLine>,
    messages: crate::patron_messages::Shown,
) -> Result<Beside, Response> {
    let id = patron.id;
    // Only the choices asked for are kept: the whole policy would live through every wait below.
    let (on_site, discharges, hold_form, set_renewal) = crate::policy_in_force::read(state)
        .await
        .map(|policy| {
            (
                policy.on_site_checkouts().value,
                policy.use_discharge().value,
                HoldForm {
                    pickup: policy.default_pickup().value,
                    later: policy.holds_for_later_day().value,
                    any_edition: policy.any_edition().value,
                    volumes: policy.hold_by_volume().value,
                },
                policy.staff_set_automatic_renewal().value,
            )
        })
        .map_err(IntoResponse::into_response)?;
    // The patron's own branch stands in only without branches to read.
    let at = at.or(Some(patron.fields.branch));
    let desks = desks(state, at).await?;
    let pickups = pickups(state, at).await?;
    let messages = crate::patron_messages::panel(state, patron, messages).await?;
    let (serial_alerts, routing_lists) = crate::serials::patron_rows(state, session, id).await;
    let (loans, claims) = crate::return_claims::on_record(state, id, loans).await;
    let loans = crate::offline::on_record(state, id, loans).await;
    let send = crate::security::random_token()
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE.into_response())?;
    Ok(Beside {
        send,
        on_site,
        may_discharge: crate::discharges::offered(state, session, discharges),
        hold_form,
        set_renewal,
        desks,
        pickups,
        messages,
        loans,
        claims,
        sent_notices: crate::notice_center::patron_rows(state, session.identity.id, id).await,
        serial_alerts,
        routing_lists,
        bookings: crate::bookings::patron_rows(state, session, id).await?,
    })
}

/// The box that marks a loan to renew itself, for a patron who has automatic renewal on or
/// off (docs/specs/circulation/automatic-renewal.md, item 1).
fn automatic_box(staff_set: bool, patron_on: bool, ticked: bool) -> AutomaticRenewalBox {
    if !staff_set {
        AutomaticRenewalBox::Hidden
    } else if patron_on {
        AutomaticRenewalBox::Offered(ticked)
    } else {
        AutomaticRenewalBox::TurnedOff
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one line for each field of the record"
)]
pub(crate) async fn page(
    state: &AppState,
    session: &ActiveSession,
    headers: &HeaderMap,
    (patrons, loans): (Arc<dyn PatronDesk>, Arc<dyn LoanDesk>),
    id: PatronId,
    outcome: Outcome,
) -> Response {
    let (reveal, status) = (outcome.reveal, outcome.status());
    let (day, moment, t) = (today(state), now(state), &state.inner.i18n);
    let at = desk_at(state, session, outcome.desk).await;
    let who = (session.identity.id, id, reveal);
    let when = (day, at, moment.clone());
    let read = read_record_aside((patrons, loans), who, when, outcome.awaiting);
    let (
        patron,
        (current, held),
        (suspended, situation, dues),
        (owed, account, holds, reasons, methods),
    ) = match opened(read.await) {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let sight = match crate::staff_reading_history::Sight::read(state).await {
        Ok(sight) => sight,
        Err(status) => return status.into_response(),
    };
    // The record is open: this patron is the service in progress (interface §24.4, item 5).
    crate::service::begin(state, session, headers, id).await;
    let lines = loan_lines(t, &current, &moment, (outcome.lent.as_deref(), &held));
    let desk = at.unwrap_or(patron.fields.branch).0;
    let cash = crate::cash::choice(state, session, Some(desk)).await;
    let beside = match beside(state, session, (at, &patron), lines, outcome.messages).await {
        Ok(beside) => beside,
        Err(response) => return response,
    };
    let may_hold = session.identity.can(Permission::Holds);
    let (zoom, sections, section) =
        sections(headers, session, outcome.section, |kind| match kind {
            PatronSection::Loans => !current.is_empty(),
            PatronSection::Holds => may_hold || !holds.is_empty() || !beside.bookings.is_empty(),
            PatronSection::Notices => beside.told(),
            PatronSection::Account | PatronSection::History | PatronSection::Registration => true,
        });
    let situation = crate::patron_situation::shown(state, session, &situation, &suspended).await;
    let [due_preview, due_awaiting] = due_told(t, dues);
    let [edit_url, suggest_url, card_batch_url, card_print_url] = record_links(state, session, id);
    let response = render(&StaffPatron {
        t,
        name: full_name(&patron.fields.surname, patron.fields.called()),
        header: header(
            t,
            &patron,
            &current,
            &moment,
            (owed, day),
            (reveal, sight.hides_contacts()),
        ),
        zoom,
        edit_url,
        suggest_url,
        card_batch_url,
        card_print_url,
        id: id.0,
        csrf: &session.csrf,
        situation,
        warnings: crate::patron_situation::warnings(state, session, &patron, day).await,
        card_length: crate::patron_form_rules::card_length(state).await,
        messages: beside.messages,
        sections,
        section,
        keeps_history: patron.fields.reading_history == ReadingHistory::Kept,
        reading_history: sight.link(session, &patron),
        owed: (owed.0 > 0).then(|| t.get_with("patron-owes", "amount", &money(t, owed))),
        loans: beside.loans,
        claims: beside.claims,
        desks: beside.desks,
        pickups: beside.pickups,
        due_preview,
        due_awaiting,
        chosen_due: crate::chosen_due::field(state, session, headers, (id, outcome.chosen_due)),
        lent_now: crate::undo_checkout::rows(state, session, headers, (id, &current)),
        barcode: outcome.barcode,
        codes: crate::code_list::shown(outcome.codes, &current),
        notices: outcome.notices,
        receipt: outcome.receipt,
        print_receipt: outcome.print_receipt,
        send: beside.send,
        confirm: outcome.confirm,
        keep_offer: outcome.keep_offer,
        keeps_period: outcome.keeps_period,
        asked: outcome.asked,
        exception: outcome.exception,
        exception_op: outcome.exception_op,
        desk_record: outcome.desk_record,
        takes_words: crate::desk_search::chosen(state).await,
        found: outcome.found,
        exception_focus: outcome.exception_focus,
        on_site: beside.on_site.then_some(outcome.on_site),
        automatic_renewal: automatic_box(
            beside.set_renewal,
            patron.auto_renew,
            outcome.automatic_renewal,
        ),
        credits_wait: crate::patron_account::credits_wait(&account),
        may_discount: session.identity.can(Permission::Discount),
        may_refund: session.identity.can(Permission::Refund),
        may_charge: session.identity.can(Permission::ManualCharges),
        account: account_rows(t, &account),
        ready: crate::patron_holds::ready_lines(t, &holds, day),
        payment_methods: methods,
        cash,
        holds: crate::patron_holds::hold_rows(t, &holds),
        held: crate::patron_holds::counted(&holds),
        takes_any_edition: beside.hold_form.any_edition,
        takes_volumes: beside.hold_form.volumes,
        cancel_reasons: reasons.into_iter().map(by_id_and_name).collect(),
        may_hold,
        hold_note: outcome.hold_note,
        hold_exception: outcome.hold_exception,
        hold_later: beside.hold_form.later,
        pickup_of_item: crate::patron_holds::pickup_of_item(beside.hold_form.pickup)
            .map(|(value, name)| (value, t.get(name))),
        sent_notices: beside.sent_notices,
        may_pay: session.identity.can(Permission::ReceivePayments),
        may_write_off: session.identity.can(Permission::WriteOff),
        may_merge: session.identity.can(Permission::MergePatrons),
        may_restrict: session.identity.can(Permission::ManageRestrictions),
        may_discharge: beside.may_discharge,
        at_home: crate::home_delivery::offered(state, session),
        serial_alerts: beside.serial_alerts,
        bookings: beside.bookings,
        routing_lists: beside.routing_lists,
    });
    answered(response, status, reveal)
}

/// Fields of the buttons that show what the record hides, which submit the record's form.
#[derive(serde::Deserialize)]
pub(crate) struct RevealFields {
    csrf: String,
    desk: Option<i64>,
}

/// `POST /equipe/leitores/{id}/cpf`: the record again with the whole CPF, after logging
/// that the staff member asked for it (interface §18.4).
pub(crate) async fn reveal_cpf(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<RevealFields>,
) -> Response {
    revealed(&state, &headers, (PatronId(id), Reveal::Cpf), &form).await
}

/// `POST /equipe/leitores/{id}/contatos`: the record again with the contacts the library
/// hides, after logging that the staff member asked for them (patrons.md, item 8a).
async fn reveal_contacts(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<RevealFields>,
) -> Response {
    revealed(&state, &headers, (PatronId(id), Reveal::Contacts), &form).await
}

/// The record of the patron with what `reveal` names shown.
async fn revealed(
    state: &AppState,
    headers: &HeaderMap,
    (id, reveal): (PatronId, Reveal),
    form: &RevealFields,
) -> Response {
    let (session, patrons, loans) = match open(state, headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let outcome = Outcome {
        reveal,
        ..Outcome::of(PatronSection::Registration, form.desk.map(BranchId))
    };
    page(state, &session, headers, (patrons, loans), id, outcome).await
}

pub(crate) fn unavailable(error: CirculationDeskError) -> elzevir_app::patrons::PatronDeskError {
    match error {
        CirculationDeskError::Busy => elzevir_app::patrons::PatronDeskError::Busy,
        other => elzevir_app::patrons::PatronDeskError::Unavailable(other.to_string()),
    }
}

/// One posted circulation form of the patron's record.
#[derive(Deserialize)]
pub(crate) struct CirculationForm {
    csrf: String,
    op: String,
    #[serde(default)]
    barcode: String,
    desk: i64,
    /// The list of codes, sent with every operation of the record so that what is in it
    /// stays (barcode-scan.md, items 23 and 25).
    #[serde(default)]
    codes: String,
    /// The on-site box (checkout.md, item 19), honoured only when the library lends on site.
    #[serde(default)]
    on_site: Option<String>,
    /// The box that marks the loan to renew itself (automatic-renewal.md, item 1), honoured
    /// only where the library lets the desk choose.
    #[serde(default)]
    automatic_renewal: Option<String>,
    /// The exception's reason as `{id}|{name}`, empty when none was picked.
    #[serde(default)]
    exception_reason: String,
    /// The exception's free text.
    #[serde(default)]
    exception_note: String,
    /// The operation the exception shown on the page is for, as its button names it.
    #[serde(default)]
    exception_for: String,
    /// Who authorizes the exception, and their password.
    #[serde(default)]
    authorizer_login: String,
    #[serde(default)]
    authorizer_password: String,
    /// "Keep the loan period" at a confirmation (Koha: `override_high_holds_tmp`).
    #[serde(default)]
    keep_loan_period: Option<String>,
    /// The "Return by" field, empty for the loan period (checkout.md, item 33).
    #[serde(default)]
    due: String,
    /// "Keep for this service".
    #[serde(default)]
    keep_due: Option<String>,
    /// The marks of what the page asked to confirm (checkout.md, item 24a).
    #[serde(default)]
    asked: Option<String>,
}

impl CirculationForm {
    /// Lending `barcode` at `desk`, as the barcode box does.
    pub(crate) fn lending(
        barcode: String,
        desk: BranchId,
        (on_site, automatic_renewal): (bool, bool),
        codes: String,
        (due, keep_due): (String, Option<String>),
    ) -> Self {
        Self {
            csrf: String::new(),
            op: "lend".to_owned(),
            barcode,
            desk: desk.0,
            codes,
            on_site: on_site.then(|| "1".to_owned()),
            automatic_renewal: automatic_renewal.then(|| "1".to_owned()),
            exception_reason: String::new(),
            exception_note: String::new(),
            exception_for: String::new(),
            authorizer_login: String::new(),
            authorizer_password: String::new(),
            keep_loan_period: None,
            due,
            keep_due,
            asked: None,
        }
    }

    /// The code this form acts on: the one its button carries (`confirm:`, `renew:`,
    /// `return:`), or else what is in the field.
    fn code(&self) -> &str {
        self.op
            .split_once(':')
            .map_or(self.barcode.as_str(), |(_, code)| code)
    }

    /// The form as meant: Enter in the field of the authorizer's password presses the first
    /// button of the page, "Lend", with no code to lend.
    fn meant(mut self) -> Self {
        if self.op == "lend" && self.barcode.trim().is_empty() && !self.authorizer_login.is_empty()
        {
            self.op = std::mem::take(&mut self.exception_for);
        }
        self
    }

    /// The exception as posted, when the form opens one.
    fn exception(&self) -> Option<PostedException> {
        let opens = matches!(
            self.op.split_once(':'),
            Some(("except" | "renew-except", _))
        );
        opens.then(|| PostedException {
            reason: self.exception_reason.clone(),
            note: self.exception_note.clone(),
            login: self.authorizer_login.clone(),
            password: self.authorizer_password.clone(),
        })
    }
}

/// The command the desk form asks for: lend, confirm, renew or return.
fn desk_command(
    (form, exception): (&CirculationForm, Option<DeskException>),
    (patron, desk): (PatronId, BranchId),
    at: Zoned,
    (on_site, chosen_due): (bool, Option<jiff::civil::Date>),
) -> Option<CirculationCommand> {
    Some(match form.op.split_once(':') {
        // An Item of the list the catalog search offers has its own code (desk-search.md,
        // item 5); the field's is read otherwise.
        lend @ (None | Some(("lend", _))) if lend.is_some() || form.op == "lend" => {
            CirculationCommand::Checkout(CheckoutRequest {
                patron,
                barcode: form.code().to_owned(),
                desk,
                on_site,
                confirmed: false,
                exception: None,
                keep_loan_period: false,
                later_in_list: false,
                chosen_due,
                automatic_renewal: form.automatic_renewal.is_some(),
                at,
            })
        }
        // The confirmation carries the refused code, so the field is free for the next
        // reading (docs/specs/catalog/barcode-scan.md, item 13).
        Some(("confirm", barcode)) => CirculationCommand::Checkout(CheckoutRequest {
            patron,
            barcode: barcode.to_owned(),
            desk,
            on_site,
            confirmed: true,
            exception: None,
            keep_loan_period: form.keep_loan_period.is_some(),
            later_in_list: false,
            chosen_due,
            automatic_renewal: form.automatic_renewal.is_some(),
            at,
        }),
        // The exception confirms too: it is asked only of what needs confirming.
        Some(("except", barcode)) => CirculationCommand::Checkout(CheckoutRequest {
            patron,
            barcode: barcode.to_owned(),
            desk,
            on_site,
            confirmed: true,
            exception,
            keep_loan_period: form.keep_loan_period.is_some(),
            later_in_list: false,
            chosen_due,
            automatic_renewal: form.automatic_renewal.is_some(),
            at,
        }),
        // The exception passes the rows the library opened (desk-exceptions.md, item 46).
        Some(("renew-except", barcode)) => CirculationCommand::Renew(RenewRequest {
            barcode: barcode.to_owned(),
            override_limit: false,
            exception,
            desk: Some(desk),
            at,
            by_patron: None,
            as_shown: None,
            self_check: false,
            at_desk: false,
            through_api: false,
            chosen_due,
        }),
        Some(("renew", barcode)) => CirculationCommand::Renew(RenewRequest {
            barcode: barcode.to_owned(),
            override_limit: false,
            exception: None,
            desk: Some(desk),
            at,
            by_patron: None,
            as_shown: None,
            self_check: false,
            at_desk: false,
            through_api: false,
            chosen_due: None,
        }),
        Some(("return", barcode)) => CirculationCommand::Checkin(CheckinRequest {
            barcode: barcode.to_owned(),
            desk,
            at,
            returned: None,
            at_desk: true,
            parts_checked: false,
            fill_hold: true,
            branch_desk: None,
        }),
        _ => return None,
    })
}

/// The notices of a checkout: the due date, then each alert.
pub(crate) fn checkout_notices(t: &I18n, barcode: &str, lent: &CheckedOut) -> Vec<Notice> {
    let done = ok(t.get_texts(
        "checkout-done",
        &[("date", &due_text(t, &lent.due)), ("barcode", barcode)],
    ));
    let alerts = lent.alerts.iter().map(|alert| alert_notice(t, alert));
    let fee = lent
        .hold_fee
        .map(|fee| ok(t.get_with("checkout-hold-fee", "amount", &money(t, fee))));
    std::iter::once(done)
        .chain(alerts)
        .chain(fee)
        .chain(rental_fee_texts::lent(t, lent.rental))
        .chain(taken_from_others(t, &lent.before))
        .collect()
}

/// What the checkout undid for others: the hold that had the Item is in the queue again, or
/// the transfer of the Item ended (docs/specs/circulation/holds.md, item 16a). It names
/// nobody.
fn taken_from_others(
    t: &I18n,
    before: &elzevir_app::undo_checkout::BeforeCheckout,
) -> Option<Notice> {
    let key = match (&before.put_back, before.transfer) {
        (Some(_), _) => "checkout-hold-put-back",
        (None, Some(_)) => "checkout-transfer-ended",
        (None, None) => return None,
    };
    Some(ok(t.get(key)))
}

/// What the desk is told of an Item that went out.
pub(crate) fn alert_notice(t: &I18n, alert: &Alert) -> Notice {
    ok(match alert {
        Alert::Lost(_) => t.get("checkout-alert-lost"),
        Alert::Parts(parts) => t.get_with("checkout-alert-parts", "parts", parts),
        Alert::PiecesMissing(pieces) => t.get_with("checkout-alert-missing", "pieces", pieces),
        Alert::LoanShortened(shortened) => shortened_text(t, "checkout-alert-shortened", shortened),
        Alert::LoanNotShortened(shortened) => {
            shortened_text(t, "checkout-alert-not-shortened", shortened)
        }
        Alert::ReturnedFromAnother => t.get("checkout-alert-returned"),
        Alert::ReturnedFromPartner => t.get("checkout-alert-returned-from-partner"),
        Alert::SwitchedFromOnSite => t.get("checkout-alert-switched-from-on-site"),
        Alert::OnSiteAnyway(reason) => crate::loan_refusals::on_site_anyway(t, reason),
        Alert::LoanBeforeBooking(from) => {
            t.get_with("checkout-alert-before-booking", "date", &begins(t, *from))
        }
        Alert::BookingCollected => t.get("checkout-alert-booking-collected"),
        // The library chose to warn only below the limit (desk-exceptions.md, item 9).
        Alert::Debt(owed) => t.get_with("checkout-alert-debt", "amount", &money(t, owed.owed)),
    })
}

/// Whether nothing in the collection has the code read, so it may be a patron's card.
const fn is_unknown_code(refusal: &CirculationRefusal) -> bool {
    matches!(
        refusal,
        CirculationRefusal::Checkout(CheckoutRefusal::UnknownBarcode)
    )
}

/// What a renewal from the record says: the new due date, and the fine it closed.
fn renewed_notices(t: &I18n, renewed: &Renewed) -> Vec<Notice> {
    let until = due_text(t, &renewed.due);
    let mut notices = vec![ok(t.get_with("renew-done", "date", &until))];
    notices.extend(fined(
        t,
        (renewed.fine, renewed.fine_owed, renewed.overpaid),
    ));
    notices
}

/// The exception the form opens, or the page that says why nobody authorized it: the form
/// again, with what was typed (desk-exceptions.md, item 40).
async fn exception_given(
    state: &AppState,
    session: &ActiveSession,
    parts: &Parts,
    form: &CirculationForm,
) -> Result<Option<DeskException>, Result<Outcome, Response>> {
    let Some(posted) = form.exception() else {
        return Ok(None);
    };
    let from = (crate::staff::origin(parts), Some(BranchId(form.desk)));
    let message = match crate::on_the_spot::given(state, session, from, &posted).await {
        Ok(exception) => return Ok(Some(exception)),
        Err(message) => message,
    };
    let op = match form.op.split_once(':') {
        Some(("renew-except", _)) => "renew-except",
        _ => "except",
    };
    let reasons = offered_reasons(state).await.map_err(Err)?;
    Err(Ok(Outcome {
        notices: vec![refused(message)],
        barcode: form.code().trim().to_owned(),
        exception: Some(posted.fields(state, session, reasons)),
        exception_op: op,
        exception_focus: true,
        ..Outcome::default()
    }))
}

/// `POST /equipe/leitores/{id}/circulacao`: lends, confirms, renews or returns, and shows
/// the record again with what happened. A button of a section names it in the address, so
/// the answer stays there.
pub(crate) async fn circulate(
    State(state): State<AppState>,
    parts: Parts,
    Path(id): Path<i64>,
    Query(params): Query<RecordParams>,
    Form(form): Form<CirculationForm>,
) -> Response {
    let headers = &parts.headers;
    let form = form.meant();
    let (session, patrons, loans) = match open(&state, headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let patron = PatronId(id);
    let desk = BranchId(form.desk);
    if let Err(refusal) =
        crate::active_branch::within_reach(&state, &session, desk, Permission::OperateDesk).await
    {
        return refusal;
    }
    let Some(chosen) = ChosenDue::posted(&form.due, form.keep_due.is_some()) else {
        return (StatusCode::BAD_REQUEST, "invalid due date").into_response();
    };
    let on_site = match lends_on_site(&state, form.on_site.is_some()).await {
        Ok(on_site) => on_site,
        Err(status) => return status.into_response(),
    };
    if form.op == crate::code_list::LEND {
        let lending = crate::code_list::Lending {
            patron,
            desk,
            on_site,
            chosen,
        };
        let outcome =
            crate::code_list::lend((&state, &session, headers), &loans, lending, form.codes).await;
        let desks = (patrons, loans);
        return answer(&state, &session, headers, desks, patron, outcome).await;
    }
    let exception = match exception_given(&state, &session, &parts, &form).await {
        Ok(exception) => exception,
        Err(refused) => {
            let found = match refused {
                Ok(found) => found,
                Err(response) => return response,
            };
            let outcome = Outcome {
                desk: Some(desk),
                section: params.section(),
                chosen_due: Some(chosen),
                codes: CodeList::kept(form.codes.clone()),
                on_site,
                automatic_renewal: form.automatic_renewal.is_some(),
                ..found
            };
            let desks = (patrons, loans);
            return answer(&state, &session, headers, desks, patron, outcome).await;
        }
    };
    let opened = (session, patrons, loans);
    operate(
        &state,
        headers,
        opened,
        (patron, params.section()),
        (&form, exception),
        None,
    )
    .await
}

/// Whether the loan is on site: the desk `asked` for it and the library lends that way
/// (checkout.md, item 19), or 503 when its choices cannot be read.
pub(crate) async fn lends_on_site(state: &AppState, asked: bool) -> Result<bool, StatusCode> {
    Ok(asked
        && crate::policy_in_force::read(state)
            .await?
            .on_site_checkouts()
            .value)
}

/// Whether the box of an on-site loan stays checked for the next Item of the patron after
/// one was made (checkout.md, item 23c); it does not when the choices cannot be read.
pub(crate) async fn keeps_on_site(state: &AppState, on_site: bool) -> bool {
    on_site
        && crate::policy_in_force::read(state)
            .await
            .is_ok_and(|policy| policy.keep_on_site().value)
}

/// Runs what `form` asks for on the record of `patron`, whose access was checked already,
/// with the `exception` given for it, and answers with what happened, then `said`.
pub(crate) async fn operate(
    state: &AppState,
    headers: &HeaderMap,
    (session, patrons, loans): Opened,
    (patron, section): (PatronId, Option<PatronSection>),
    (form, exception): (&CirculationForm, Option<DeskException>),
    said: Option<Notice>,
) -> Response {
    let desk = BranchId(form.desk);
    let on_site = match lends_on_site(state, form.on_site.is_some()).await {
        Ok(on_site) => on_site,
        Err(status) => return status.into_response(),
    };
    let Some(chosen) = ChosenDue::posted(&form.due, form.keep_due.is_some()) else {
        return (StatusCode::BAD_REQUEST, "invalid due date").into_response();
    };
    let (at, how) = (now(state), (on_site, chosen.day));
    let Some(command) = desk_command((form, exception), (patron, desk), at.clone(), how) else {
        return (StatusCode::BAD_REQUEST, "unknown action").into_response();
    };
    let actor = session.identity.id;
    let writer = Arc::clone(&loans);
    let asked = form.asked.clone();
    let done = tokio::task::spawn_blocking(move || {
        if let (Some(asked), CirculationCommand::Checkout(request)) = (&asked, &command)
            && let Some(done) = asked_since(writer.as_ref(), actor, request, asked)
        {
            return done;
        }
        writer.circulate(actor, command)
    })
    .await;
    if let Ok(Ok(CirculationOutput::CheckedOut(lent))) = &done {
        let kept = LentNow::of((desk, at), lent);
        crate::undo_checkout::note(state, &session, headers, patron, [kept]).await;
    }
    let outcome = Outcome {
        desk: Some(desk),
        section,
        chosen_due: Some(chosen),
        codes: CodeList::kept(form.codes.clone()),
        ..Outcome::default()
    };
    let desks = (patrons, loans);
    let asked = (form, patron, on_site);
    match told_after(
        state,
        &session,
        (&desks.0, &desks.1),
        asked,
        (outcome, chosen),
        done,
    )
    .await
    {
        Ok(mut outcome) => {
            outcome.notices.extend(said);
            answer(state, &session, headers, desks, patron, outcome).await
        }
        Err(response) => response,
    }
}

/// What a confirmed checkout answers instead when what it asks to confirm is no longer what the
/// page `asked`: the question again, with what came up since, or the loan itself when nothing
/// needs confirming any more (checkout.md, item 24a). `None` when the yes still holds.
///
/// Koha has only one yes for whatever it finds (`issueconfirmed`).
fn asked_since(
    loans: &dyn LoanDesk,
    actor: StaffId,
    request: &CheckoutRequest,
    asked: &str,
) -> Option<Result<CirculationOutput, CirculationDeskError>> {
    if !request.confirmed {
        return None;
    }
    let asking = CheckoutRequest {
        confirmed: false,
        exception: None,
        ..request.clone()
    };
    let answer = loans.circulate(actor, CirculationCommand::Checkout(asking));
    let again = match &answer {
        Ok(_) => true,
        Err(CirculationDeskError::Refused(CirculationRefusal::Checkout(
            CheckoutRefusal::NeedsConfirmation(now),
        ))) => {
            let asked: Vec<&str> = asked.split_whitespace().collect();
            now.iter()
                .any(|reason| !asked.contains(&reason.mark().as_str()))
        }
        Err(_) => false,
    };
    again.then_some(answer)
}

/// The marks of what `refusal` asks to confirm; `None` when it asks nothing of the kind.
fn marks(refusal: &CirculationRefusal) -> Option<String> {
    let CirculationRefusal::Checkout(
        CheckoutRefusal::NeedsConfirmation(asked)
        | CheckoutRefusal::NeedsException(asked)
        | CheckoutRefusal::ExceptionNotPermitted(asked),
    ) = refusal
    else {
        return None;
    };
    Some(
        asked
            .iter()
            .map(Confirm::mark)
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// What the page says of a desk operation just asked for.
async fn told_after(
    state: &AppState,
    session: &ActiveSession,
    (patrons, loans): (&Arc<dyn PatronDesk>, &Arc<dyn LoanDesk>),
    asked: (&CirculationForm, PatronId, bool),
    (mut outcome, chosen): (Outcome, ChosenDue),
    done: Result<Result<CirculationOutput, CirculationDeskError>, tokio::task::JoinError>,
) -> Result<Outcome, Response> {
    let t = &state.inner.i18n;
    let form = asked.0;
    match done {
        Ok(Ok(CirculationOutput::CheckedOut(lent))) => {
            outcome.notices = checkout_notices(t, form.code().trim(), &lent);
            outcome.lent = Some(form.code().trim().to_owned());
            outcome.on_site = keeps_on_site(state, asked.2).await;
            outcome.codes.text = without(&form.codes, form.code());
            outcome.chosen_due = Some(chosen.after_checkout(&outcome.codes.text));
        }
        Ok(Ok(CirculationOutput::Renewed(renewed))) => {
            outcome.notices = renewed_notices(t, &renewed);
            let fee = rental_fee_texts::renewed(t, renewed.rental.total());
            outcome.notices.extend(fee); // Only an exception renewed until the date in the field (desk-exceptions.md, item 46b).
            if form.op.starts_with("renew-except:") {
                outcome.chosen_due = Some(chosen.after_checkout(&outcome.codes.text));
            }
        }
        Ok(Ok(CirculationOutput::CheckedIn(back))) => {
            let barcode = form.op.split_once(':').map_or("", |(_, barcode)| barcode);
            let names = match desks(state, None).await {
                Ok(names) => names,
                Err(response) => return Err(response),
            };
            outcome.notices = crate::checkin_line::card_notices(state, barcode, &back, &names);
            let moved = crate::desk_statuses::moved_notice(state, &back).await;
            outcome.notices.extend(moved);
        }
        Ok(Ok(_)) => {}
        Ok(Err(CirculationDeskError::Refused(refusal))) => {
            match refused_checkout(state, session, (patrons, loans), asked, &refusal).await {
                Ok(found) => outcome = outcome.refused(found, (form, chosen), &refusal),
                Err(response) => return Err(response),
            }
        }
        Ok(Err(CirculationDeskError::Busy)) => {
            outcome.notices.push(refused(t.get("circulation-busy")));
        }
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            return Err(StatusCode::SERVICE_UNAVAILABLE.into_response());
        }
    }
    Ok(outcome)
}

/// A hold cancellation reason as the form offers it.
fn by_id_and_name(reason: elzevir_app::hold_reasons::CancellationReason) -> (i64, String) {
    (reason.id.0, reason.name)
}

/// What a refused checkout waits for at the desk.
pub(crate) enum Pending {
    /// The staff's confirmation.
    Confirm,
    /// A desk exception with its reason, to lend (`except`) or to renew (`renew-except`)
    /// (desk-exceptions.md, items 10 and 17).
    Exception(&'static str),
}

/// Whether the refused checkout asks to confirm a shorter loan, so the confirmation may
/// keep the loan period instead (high-holds.md, item 13; bookings.md, item 11).
fn asks_shorter_loan(refusal: &CirculationRefusal) -> bool {
    matches!(
        refusal,
        CirculationRefusal::Checkout(CheckoutRefusal::NeedsConfirmation(confirms))
            if confirms.iter().any(|reason| matches!(
                reason,
                Confirm::HighHolds { .. } | Confirm::Booked { until: Some(_), .. }
            ))
    )
}

/// Whether confirming can lend the Item, so its due date can be told: a renewal is not a
/// checkout, and an Item on loan is returned first.
fn lends_once_confirmed(refusal: &CirculationRefusal) -> bool {
    match refusal {
        CirculationRefusal::Checkout(
            CheckoutRefusal::NeedsConfirmation(confirms)
            | CheckoutRefusal::NeedsException(confirms)
            | CheckoutRefusal::ExceptionNotPermitted(confirms),
        ) => !confirms.iter().any(|reason| {
            matches!(
                reason,
                Confirm::Renew | Confirm::IssuedToAnother | Confirm::WithPartner
            )
        }),
        CirculationRefusal::Checkout(_) => true,
        _ => false,
    }
}

/// Whether the desk goes on from this refusal in the exception's reason. The loan limit
/// and an Item not for loan stop one reading in a sequence, so the barcode field keeps the
/// focus and the next reading is not written into the reason (desk-exceptions.md, item 21).
fn asks_for_the_reason(refusal: &CirculationRefusal) -> bool {
    match refusal {
        CirculationRefusal::Checkout(
            CheckoutRefusal::NeedsConfirmation(reasons) | CheckoutRefusal::NeedsException(reasons),
        ) => reasons.iter().any(|reason| {
            reason.needs_exception()
                && !matches!(reason, Confirm::TooMany(_) | Confirm::NotForLoan(_))
        }),
        _ => true,
    }
}

/// A line about a loan the waiting holds shorten, or would have shortened.
pub(crate) fn shortened_text(t: &I18n, key: &str, shortened: &HighHolds) -> String {
    t.get_numbers_and_texts(
        key,
        &[
            ("holds", u64::try_from(shortened.holds).unwrap_or(u64::MAX)),
            ("days", u64::from(shortened.duration)),
        ],
        &[("date", &due_text(t, &shortened.due))],
    )
}

/// What the record says of a refusal: the loan made moments ago that this reading repeats,
/// the patron's own card read once more, or the reasons with their sources and what the
/// operator can still do. Another patron's card leads to their record instead.
async fn refused_checkout(
    state: &AppState,
    session: &ActiveSession,
    (patrons, loans): (&Arc<dyn PatronDesk>, &Arc<dyn LoanDesk>),
    (form, patron, on_site): (&CirculationForm, PatronId, bool),
    refusal: &CirculationRefusal,
) -> Result<Outcome, Response> {
    let code = form.code().trim().to_owned();
    if on_loan_already(refusal)
        && let Some(notice) = already_lent(state, loans, (patron, &code)).await?
    {
        return Ok(Outcome {
            notices: vec![notice],
            ..Outcome::default()
        });
    }
    if form.op == "lend" && is_unknown_code(refusal) {
        let actor = session.identity.id;
        match crate::service::read_card(patrons, actor, (patron, &form.barcode)).await {
            Ok(CardRead::Unknown) => {}
            Ok(CardRead::Served) => {
                return Ok(Outcome {
                    notices: vec![ok(state.inner.i18n.get("service-same-card"))],
                    ..Outcome::default()
                });
            }
            Ok(CardRead::Next(next)) => return Err(next),
            Err(response) => return Err(*response),
        }
    }
    let mut outcome = Outcome {
        notices: crate::loan_refusals::explained(state, session, refusal).await,
        ..Outcome::default()
    };
    let waits = match pending(refusal) {
        None => pending_renewal(state, refusal).await,
        waits => waits,
    };
    let Some(pending) = waits else {
        // What the catalog has comes first; the book may also be one nobody cataloged.
        outcome.found = crate::desk_search::offer(state, refusal, &code).await;
        if form.op == "lend" && is_unknown_code(refusal) {
            outcome.desk_record = crate::desk_record_loan::offer(state, session, &code).await;
        }
        // The next form carries the boxes of this reading.
        let offered = outcome.found.is_some() || outcome.desk_record.is_some();
        outcome.on_site = on_site && offered;
        outcome.automatic_renewal = form.automatic_renewal.is_some() && offered;
        return Ok(outcome);
    };
    outcome.barcode = code;
    outcome.on_site = on_site;
    outcome.automatic_renewal = form.automatic_renewal.is_some();
    // Keeping the period over a booking asks for an exception, which carries the choice on.
    outcome.keeps_period = form.keep_loan_period.is_some();
    outcome.keep_offer = outcome.keeps_period || asks_shorter_loan(refusal);
    // A refused reason asks again for the exception the page already explained.
    outcome.asked = marks(refusal).or_else(|| form.asked.clone());
    // A shorter loan says its own dates, a chosen date is in its field, and an on-site loan
    // ends today.
    let regular = !(on_site || outcome.keep_offer || !form.due.trim().is_empty());
    outcome.awaiting = (regular && lends_once_confirmed(refusal)).then(|| outcome.barcode.clone());
    match pending {
        Pending::Confirm => outcome.confirm = true,
        Pending::Exception(op) => {
            outcome.exception_op = op;
            outcome.exception_focus = asks_for_the_reason(refusal);
            let typed = form.exception().unwrap_or_default();
            outcome.exception = Some(typed.fields(state, session, offered_reasons(state).await?));
        }
    }
    Ok(outcome)
}

/// Whether `refusal` says that the patron, or someone, already has the Item.
fn on_loan_already(refusal: &CirculationRefusal) -> bool {
    match refusal {
        CirculationRefusal::Checkout(CheckoutRefusal::NeedsConfirmation(confirms)) => {
            confirms.contains(&Confirm::Renew)
        }
        CirculationRefusal::Checkout(CheckoutRefusal::OnLoan) => true,
        _ => false,
    }
}

/// The line of a checkout that repeats one made moments ago to the same patron: nothing
/// was refused and nothing is left to confirm, so it says when the loan was made and until
/// when it goes (docs/specs/catalog/barcode-scan.md, item 30).
async fn already_lent(
    state: &AppState,
    loans: &Arc<dyn LoanDesk>,
    (patron, code): (PatronId, &str),
) -> Result<Option<Notice>, Response> {
    let at = now(state);
    let reader = Arc::clone(loans);
    let barcode = code.to_owned();
    let read =
        tokio::task::spawn_blocking(move || reader.lent_moments_ago(patron, &barcode, &at)).await;
    let Ok(Ok(loan)) = read else {
        return Err(StatusCode::SERVICE_UNAVAILABLE.into_response());
    };
    let t = &state.inner.i18n;
    Ok(loan.map(|loan| {
        ok(t.get_texts(
            "checkout-already-done",
            &[
                ("barcode", code),
                ("time", &clock(t, loan.issued.time())),
                ("date", &due_text(t, &loan.due)),
            ],
        ))
    }))
}

/// The exception a refused renewal waits for, when the library lets one pass its reason
/// (desk-exceptions.md, item 46).
async fn pending_renewal(state: &AppState, refusal: &CirculationRefusal) -> Option<Pending> {
    let CirculationRefusal::Renew(RenewRefusal::Refused(reason)) = refusal else {
        return None;
    };
    crate::loan_refusals::renewal_exceptions(state)
        .await
        .pass(reason)
        .then_some(Pending::Exception("renew-except"))
}

/// What `refusal` waits for, if a checkout can still go through.
pub(crate) fn pending(refusal: &CirculationRefusal) -> Option<Pending> {
    match refusal {
        CirculationRefusal::Checkout(CheckoutRefusal::NeedsConfirmation(confirms)) => {
            Some(if confirms.iter().any(Confirm::needs_exception) {
                Pending::Exception("except")
            } else {
                Pending::Confirm
            })
        }
        CirculationRefusal::Checkout(
            CheckoutRefusal::NeedsException(_)
            | CheckoutRefusal::ExceptionNotPermitted(_)
            | CheckoutRefusal::ExceptionReason(_),
        ) => Some(Pending::Exception("except")),
        CirculationRefusal::Renew(RenewRefusal::ExceptionReason(_)) => {
            Some(Pending::Exception("renew-except"))
        }
        _ => None,
    }
}

/// The reasons the library offers for an exception, by id and name; retired ones are left
/// out (desk-exceptions.md, item 6).
pub(crate) async fn offered_reasons(state: &AppState) -> Result<Vec<(i64, String)>, Response> {
    let Some(store) = state.circulation_settings.clone() else {
        return Ok(Vec::new());
    };
    match tokio::task::spawn_blocking(move || store.exception_reasons()).await {
        Ok(Ok(reasons)) => Ok(reasons
            .into_iter()
            .filter(|reason| !reason.retired)
            .map(|reason| (reason.id.0, reason.name))
            .collect()),
        _ => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// `GET /equipe/circulacao/devolucao`: the checkin desk.
pub(crate) async fn checkin_desk(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(prefill): Query<CheckinPrefill>,
) -> Response {
    match open(&state, &headers) {
        Ok((session, _, _)) => {
            let barcode = prefill.codigo.trim();
            let (line, desk, returns) =
                match after_post::take(&state, &headers, &session, after_post::CHECKIN_DESK) {
                    Some(Kept::Checkin(kept)) => {
                        let (line, desk, returns) = *kept;
                        (Some(line), desk, returns)
                    }
                    _ => (None, None, ReturnChoice::default()),
                };
            let view = CheckinView {
                line,
                barcode,
                returns,
            };
            checkin_page(&state, &session, desk, view).await
        }
        Err(response) => *response,
    }
}

/// The barcode the staff header sends to the desk (interface §22 item 2).
#[derive(Deserialize)]
pub(crate) struct CheckinPrefill {
    #[serde(default)]
    codigo: String,
}

/// What the desk shows besides its form: the line of the last action and a barcode to fill
/// in.
#[derive(Default)]
pub(crate) struct CheckinView<'a> {
    pub(crate) line: Option<ReadingLine>,
    pub(crate) barcode: &'a str,
    pub(crate) returns: ReturnChoice,
}

/// The control of the return date at `desk` with the choice `returns` in it, while that
/// still holds; `None` without a branch to return at.
///
/// # Errors
///
/// The answer to send when storage fails.
pub(crate) async fn return_control(
    state: &AppState,
    loans: &Arc<dyn LoanDesk>,
    desk: Option<BranchId>,
    returns: &ReturnChoice,
) -> Result<Option<ReturnWhen>, Response> {
    let Some(desk) = desk else {
        return Ok(None);
    };
    let now = now(state);
    let day = crate::return_when::box_date(loans, desk, &now).await?;
    Ok(Some(returns.shown(&state.inner.i18n, &now, day.as_ref())))
}

/// The checkin desk, with what the last action did and, when the Item answers a hold, the
/// button that sets it aside.
pub(crate) async fn checkin_page(
    state: &AppState,
    session: &ActiveSession,
    desk: Option<BranchId>,
    CheckinView {
        line,
        barcode,
        returns,
    }: CheckinView<'_>,
) -> Response {
    let desks = match desks(state, desk_at(state, session, desk).await).await {
        Ok(desks) => desks,
        Err(response) => return response,
    };
    let at = desks
        .iter()
        .find(|desk| desk.selected)
        .map(|desk| BranchId(desk.id));
    let control = match &state.loans {
        Some(loans) => return_control(state, loans, at, &returns).await,
        None => Ok(None),
    };
    let returns = match control {
        Ok(control) => control,
        Err(response) => return response,
    };
    // Only a refusal comes first; a checkin that went through may still ask for attention.
    let refused = line.as_ref().is_some_and(ReadingLine::refused);
    let mut response = render(&StaffCheckin {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        desks,
        line,
        barcode,
        back_office: session.identity.can(Permission::CirculationBackOffice),
        returns,
    });
    if refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// One scanned return.
#[derive(Deserialize)]
pub(crate) struct CheckinForm {
    csrf: String,
    barcode: String,
    desk: i64,
    /// Sent by the button that says that every part is there.
    parts: Option<String>,
}

/// `POST /equipe/circulacao/devolucao`: returns the scanned Item and shows the desk again,
/// at the same branch, with what happened. No patron data is shown.
pub(crate) async fn check_in(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawForm(body): RawForm,
) -> Response {
    let Some((form, returns)) = crate::return_when::posted::<CheckinForm>(&body) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let (session, _, loans) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let desk = BranchId(form.desk);
    if let Err(refusal) =
        crate::active_branch::within_reach(&state, &session, desk, Permission::OperateDesk).await
    {
        return refusal;
    }
    let checked = (loans, form.parts.is_some());
    let at = (desk, returns);
    check_in_code(&state, (&headers, &session), checked, &form.barcode, at).await
}

/// Returns the Item with `barcode` at `desk` and answers with the check-in desk, at the
/// same branch, saying what happened: the desk's own form and the header's Check-in scope
/// without scripts (interface §22 item 2) both end here. No patron data is shown.
pub(crate) async fn check_in_code(
    state: &AppState,
    (headers, session): (&HeaderMap, &ActiveSession),
    (loans, parts_checked): (Arc<dyn LoanDesk>, bool),
    barcode: &str,
    (desk, returns): (BranchId, ReturnChoice),
) -> Response {
    let reader = (&loans, parts_checked);
    let answer = match checked_in(state, session, reader, barcode, (desk, &returns)).await {
        Ok(answer) => answer,
        Err(response) => return response,
    };
    checkin_answer(state, (headers, session), (desk, returns), answer.line).await
}

/// The check-in desk after an operation: once done, the desk itself says it, opened again,
/// so reloading never repeats the operation; a refusal shows the desk at once
/// (docs/specs/catalog/barcode-scan.md, item 31).
pub(crate) async fn checkin_answer(
    state: &AppState,
    (headers, session): (&HeaderMap, &ActiveSession),
    (desk, returns): (BranchId, ReturnChoice),
    line: ReadingLine,
) -> Response {
    let mut left = (line, Some(desk), returns);
    if !left.0.refused() {
        let page = (after_post::CHECKIN_DESK, after_post::CHECKIN_DESK);
        let kept = Kept::Checkin(Box::new(left));
        left = match after_post::see_other(state, (headers, session), page, kept) {
            Ok(response) => return response,
            Err(Kept::Checkin(back)) => *back,
            Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        };
    }
    let (line, desk, returns) = left;
    checkin_page(
        state,
        session,
        desk,
        CheckinView {
            line: Some(line),
            barcode: "",
            returns,
        },
    )
    .await
}

/// What a check-in answers.
#[derive(Default)]
pub(crate) struct CheckinAnswer {
    /// The reading's line: the Item, what the check-in found and what to do next.
    pub(crate) line: ReadingLine,
    /// The reading was refused because the return date mode ended at midnight.
    pub(crate) ended: bool,
}

/// The form that sends the returned Item where it belongs, when no hold waits for it.
fn send_form(back: &CheckedIn, code: &str, desk: BranchId) -> Option<SendForm> {
    let Destination::Needs { to, .. } = back.destination else {
        return None;
    };
    back.hold.is_none().then(|| SendForm {
        barcode: code.to_owned(),
        desk: desk.0,
        to: to.0,
    })
}

/// Checks in the Item with `barcode` at `desk`, on the return date chosen, and says in one
/// line everything the check-in found and what to do with the Item (check-in.md, items 28
/// to 32). The header's result strip shows the same line (interface §22 item 2). None of it
/// names the patron.
pub(crate) async fn checked_in(
    state: &AppState,
    session: &ActiveSession,
    (loans, parts_checked): (&Arc<dyn LoanDesk>, bool),
    barcode: &str,
    (desk, returns): (BranchId, &ReturnChoice),
) -> Result<CheckinAnswer, Response> {
    let t = &state.inner.i18n;
    let at = now(state);
    let code = barcode.trim();
    let returned = match returns.resolve(t, loans, desk, &at, code).await? {
        Resolved::Use(returned) => returned,
        Resolved::Refuse { notice, ended } => {
            return Ok(CheckinAnswer {
                line: ReadingLine::of(code, vec![notice]),
                ended,
            });
        }
    };
    let command = CirculationCommand::Checkin(CheckinRequest {
        barcode: barcode.to_owned(),
        desk,
        at: at.clone(),
        returned: returned.clone(),
        at_desk: true,
        parts_checked,
        fill_hold: true,
        branch_desk: session.desk,
    });
    let actor = session.identity.id;
    let writer = Arc::clone(loans);
    let done = tokio::task::spawn_blocking(move || writer.circulate(actor, command)).await;
    let mut line = ReadingLine::of(code, Vec::new());
    match done {
        Ok(Ok(CirculationOutput::CheckedIn(back))) => {
            let names = desks(state, None).await?;
            let item = ItemRead::of(state, code).await;
            let sets_aside = session.identity.can(Permission::CirculationBackOffice);
            // A hold already waiting here needs nothing more, and setting aside is the
            // back office of circulation (staff-profiles.md, item 41).
            let to_set_aside = back.hold.as_ref().filter(|_| back.set_aside.is_none());
            line.aside = to_set_aside
                .filter(|hold| sets_aside && !matches!(hold.found, HoldMatch::Waiting(_)))
                .map(|hold| AsideForm {
                    hold: hold.found.hold().0,
                    barcode: code.to_owned(),
                    desk: desk.0,
                    carried: returns.carried(),
                });
            // A return that waits for the desk to send the Item, by who may send it.
            line.send = send_form(&back, code, desk).filter(|_| sets_aside);
            // One the check-in set aside by itself may have its slip printed, like any other.
            line.slip = back
                .hold
                .as_ref()
                .filter(|_| sets_aside && back.set_aside.is_some())
                .map(|hold| crate::hold_slip::url(hold.found.hold().0));
            if line.slip.is_some() && crate::hold_slip::printed_at_once(state).await {
                line.print_slip = Some(at.to_string());
            }
            line.notices = facts(t, code, &back, &names, &state.inner.config.time_zone);
            let dated = returned_line(t, code, &back, returned.as_ref(), &at);
            if let (Some(first), Some(dated)) = (line.notices.first_mut(), dated) {
                *first = dated;
            }
            let moved = crate::desk_statuses::moved_notice(state, &back).await;
            line.notices.extend(moved);
            if crate::checkin_line::waits_here(&back) {
                line.notices
                    .extend(crate::branch_desks::put_at(state, session, desk).await);
            }
            line.next = Some(next_step(t, &back, &names, (desk, sets_aside, item.marked)).text);
            line.count = item.count;
            line.title = item.title;
        }
        Ok(Ok(_)) => {}
        Ok(Err(CirculationDeskError::Refused(refusal))) => {
            line.notices = refusal_notices(t, &refusal);
            if let CirculationRefusal::Checkin(refusal) = &refusal {
                if let Some(dated) = refused_date(t, refusal) {
                    line.notices = vec![dated];
                }
                let names = desks(state, None).await?;
                line.next = refused_next_step(t, refusal, &names);
                line.parts =
                    matches!(refusal, CheckinRefusal::PartsToCheck(_)).then(|| PartsForm {
                        barcode: code.to_owned(),
                        desk: desk.0,
                        carried: returns.carried(),
                    });
                let item = ItemRead::of(state, code).await;
                line.count = item.count.filter(|_| line.parts.is_some());
                line.title = item.title;
            }
        }
        Ok(Err(CirculationDeskError::Busy)) => {
            line.notices = vec![refused(t.get("circulation-busy"))];
        }
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            return Err(StatusCode::SERVICE_UNAVAILABLE.into_response());
        }
    }
    Ok(CheckinAnswer { line, ended: false })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_show_two_decimals_with_the_languages_separator() {
        let english = I18n::english().unwrap();
        let portuguese = I18n::portuguese().unwrap();
        assert_eq!(money(&english, Money(250)), "2.50");
        assert_eq!(money(&portuguese, Money(250)), "2,50");
        assert_eq!(money(&english, Money(5)), "0.05");
        assert_eq!(money(&english, Money(-1205)), "-12.05");
        assert_eq!(
            english.get_with("patron-owes", "amount", &money(&english, Money(800))),
            "Owes 8.00."
        );
    }

    #[test]
    fn a_term_that_keeps_the_charge_says_the_days_the_choice_and_the_way_out() {
        let english = I18n::english().unwrap();
        let told = |kept| {
            let found = LostFound {
                no_refund: Some(kept),
                ..LostFound::default()
            };
            let notices = found_notices(&english, &found);
            assert!(notices.len() == 1 && notices[0].refused);
            notices[0].text.clone()
        };
        assert_eq!(
            told(NoRefund::CameBackLate {
                days: 40,
                limit: 30
            }),
            "No money was given back: the item was lost for 40 days, and the library gives \
             nothing back from 30 days on (Administration, Debt and fines). To give it back \
             anyway, refund the charge on the patron's account."
        );
        assert!(
            told(NoRefund::PaidLongAgo {
                days: 40,
                limit: 30
            })
            .contains("was paid 40 days ago, and the library gives it back only up to 30 days")
        );
    }

    #[test]
    fn a_fine_says_what_is_left_to_pay_and_what_had_been_paid_over_it() {
        let english = I18n::english().unwrap();
        let told = |fine: Option<i64>, owed: i64, overpaid: Option<i64>| -> Vec<(bool, String)> {
            fined(
                &english,
                (fine.map(Money), Money(owed), overpaid.map(Money)),
            )
            .map(|notice| (notice.refused, notice.text))
            .collect()
        };
        let over = (
            false,
            "Overpaid: 5.00. It stays as the patron's credit.".to_owned(),
        );
        let owes_whole = (true, "Overdue fine: 3.00.".to_owned());
        assert_eq!(told(Some(300), 300, None), [owes_whole]);
        let owes_part = "Overdue fine: 3.00. Left to pay: 1.00.".to_owned();
        assert_eq!(told(Some(300), 100, None), [(true, owes_part)]);
        // Nothing to ask of whoever returned it, so the line asks for no attention.
        let settled = (false, "Overdue fine: 3.00, already settled.".to_owned());
        assert_eq!(told(Some(300), 0, None), std::slice::from_ref(&settled));
        assert_eq!(told(Some(300), 0, Some(500)), [settled, over.clone()]);
        // The return was not late after all: nothing is charged, and what was paid goes back.
        assert_eq!(told(None, 0, Some(500)), [over]);
        assert!(told(None, 0, None).is_empty());
    }

    #[test]
    fn finding_a_lost_item_says_what_was_given_back_and_charged() {
        let english = I18n::english().unwrap();
        assert!(found_notices(&english, &LostFound::default()).is_empty());
        let notices = found_notices(
            &english,
            &LostFound {
                lost_refunded: Some(Money(4500)),
                processing_refunded: Some(Money(300)),
                restored: true,
                charged: Some(Money(500)),
                no_refund: None,
                in_kind: None,
                credits_used: None,
                renewed: 0,
            },
        );
        let shown: Vec<(bool, &str)> = notices
            .iter()
            .map(|notice| (notice.refused, notice.text.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                (false, "The replacement charge was refunded: 45.00."),
                (false, "The processing fee was refunded: 3.00."),
                (false, "The overdue fine stopped by the loss counts again."),
                (true, "The overdue fine up to today was charged: 5.00."),
            ]
        );
    }
}
