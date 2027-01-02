// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's own account page on the OPAC: who they are, their loans, restrictions
//! and debts, and renewing a loan (docs/specs/opac/patron-account.md, items 12 to 20).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::accounts::AccountLine;
use elzevir_app::circulation_rules::{CirculationDeskError, CirculationRefusal};
use elzevir_app::guarantors::SharedGuarantee;
use elzevir_app::holds::{HoldId, PatronHold};
use elzevir_app::loan_notes::{LoanNote, LoanNotes};
use elzevir_app::loans::{LoanDesk, PatronLoan, RenewRefusal, RenewRequest};
use elzevir_app::patron_account::{PatronAccount, PatronAccounts};
use elzevir_app::patron_messages::{PatronMessage, PatronMessages};
use elzevir_app::patrons::ReadingHistory;
use elzevir_app::purchase_suggestions::{PurchaseSuggestions, ReaderStanding};
use elzevir_app::recalls::RowRecall;
use elzevir_app::restrictions::{HeldRestriction, RestrictionCause};
use elzevir_domain::catalog::{ItemId, Money};
use elzevir_domain::expired_patron::OwnAction;
use elzevir_domain::guarantor::GuarantorView;
use elzevir_domain::patron::{PatronId, is_expired};
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::renewal::RenewalRefusal;
use elzevir_domain::suspension::RestrictionKind;
use elzevir_web_templates::{
    DueNoticesForm, I18n, OpacAccount, OpacGuarantorView, OpacHoldRow, OpacLoan, OpacNote,
    OpacNotice, OpacRelative, OwnRenewalOffer,
};
use jiff::Zoned;
use jiff::civil::Date;
use serde::Deserialize;

use crate::circulation::{due_text, money, now, suspension_text};
use crate::patron_account::account_rows;
use crate::patron_login::{current_patron, no_store};
use crate::security::tokens_match;
use crate::{AppState, render, suspension_reason};

/// What the circulation desk knows about the patron.
struct Circulation {
    loans: Vec<PatronLoan>,
    restrictions: Vec<HeldRestriction>,
    owed: Money,
    lines: Vec<AccountLine>,
    holds: Vec<PatronHold>,
    /// The holds that asked, or may ask, for their book back; none while the module is off.
    recalls: BTreeMap<HoldId, RowRecall>,
    /// The notes of the loans, by Item; `None` while the library takes none.
    notes: Option<Vec<(ItemId, LoanNote)>>,
}

/// A guarantee's loans and debts the patron may see (docs/specs/circulation/guarantors.md,
/// item 14).
struct Relative {
    name: String,
    loans: Option<Vec<PatronLoan>>,
    fines: Option<(Money, Vec<AccountLine>)>,
}

/// What `shared` let the patron see of each of them.
fn relatives(
    desk: Option<&dyn LoanDesk>,
    shared: &[SharedGuarantee],
    today: Date,
) -> Result<Vec<Relative>, CirculationDeskError> {
    let Some(desk) = desk else {
        return Ok(Vec::new());
    };
    shared
        .iter()
        .map(|guarantee| {
            let patron = guarantee.patron;
            Ok(Relative {
                name: guarantee.name.clone(),
                loans: if guarantee.view.checkouts {
                    Some(desk.loans(patron, None, today)?)
                } else {
                    None
                },
                fines: if guarantee.view.fines {
                    Some((desk.owed(patron)?, desk.account(patron)?))
                } else {
                    None
                },
            })
        })
        .collect()
}

fn circulation(
    desk: Option<&dyn LoanDesk>,
    (notes, recalls): (Option<&dyn LoanNotes>, bool),
    patron: PatronId,
    now: &Zoned,
) -> Result<Circulation, CirculationDeskError> {
    let Some(desk) = desk else {
        return Ok(Circulation {
            loans: Vec::new(),
            restrictions: Vec::new(),
            owed: Money(0),
            lines: Vec::new(),
            holds: Vec::new(),
            recalls: BTreeMap::new(),
            notes: None,
        });
    };
    let notes = match notes {
        Some(port) if port.taken()? => Some(port.of_patron(patron)?),
        _ => None,
    };
    Ok(Circulation {
        notes,
        loans: desk.loans_with_fees(patron, None, now)?,
        restrictions: desk.restrictions(patron, now.date())?,
        owed: desk.owed(patron)?,
        lines: desk.account(patron)?,
        holds: desk.holds(patron, now.date())?,
        recalls: if recalls {
            desk.patron_recalls(patron, now)?
        } else {
            BTreeMap::new()
        },
    })
}

/// The desk's own ports: the loans, the notes about them, and whether books are asked back.
type DeskPorts = (Option<Arc<dyn LoanDesk>>, Option<Arc<dyn LoanNotes>>, bool);

/// What the account page reads: the accounts, the desk, the suggestions and the messages.
type Ports = (
    Arc<dyn PatronAccounts>,
    DeskPorts,
    Option<Arc<dyn PurchaseSuggestions>>,
    Option<Arc<dyn PatronMessages>>,
);

/// The patron's own data, read through the ports.
type OwnRead = (
    PatronAccount,
    Circulation,
    Vec<Relative>,
    Option<ReaderStanding>,
    Vec<PatronMessage>,
);

/// Reads the account page of `patron`; `None` for a patron removed while signed in.
fn read_own(
    (accounts, (desk, notes, recalls), suggestions, messages): &Ports,
    patron: PatronId,
    now: &Zoned,
) -> Result<Option<OwnRead>, String> {
    let Some(account) = accounts
        .account(patron)
        .map_err(|error| error.to_string())?
    else {
        return Ok(None);
    };
    let circulation = circulation(desk.as_deref(), (notes.as_deref(), *recalls), patron, now)
        .map_err(|error| error.to_string())?;
    let relatives = relatives(desk.as_deref(), &account.shared, now.date())
        .map_err(|error| error.to_string())?;
    // The link waits on the patron's category (suggestions.md, item 5).
    let standing = match suggestions {
        Some(port) => port.standing(patron).map_err(|error| error.to_string())?,
        None => None,
    };
    let messages = match messages {
        Some(port) => port
            .open_messages(patron)
            .map_err(|error| error.to_string())?,
        None => Vec::new(),
    };
    Ok(Some((account, circulation, relatives, standing, messages)))
}

/// Query string of `/conta` after a renewal.
#[derive(Deserialize)]
pub(crate) struct AccountParams {
    /// The barcode just renewed.
    renovado: Option<String>,
    /// Why the renewal was refused, as one of the codes of [`refusal_code`].
    recusa: Option<String>,
    /// What a hold or history form did, as one of the codes of [`done_key`].
    aviso: Option<String>,
}

/// What the account says of an enrolment that ended or is about to end
/// (docs/specs/circulation/expiry-notices.md, item 13).
async fn enrolment(
    state: &AppState,
    expires: Date,
    today: Date,
    renewable: bool,
) -> Option<String> {
    let t = &state.inner.i18n;
    let (ended_key, ending_key) = if renewable {
        (
            "opac-enrolment-ended-renewable",
            "opac-enrolment-ending-renewable",
        )
    } else {
        ("opac-enrolment-ended", "opac-enrolment-ending")
    };
    if is_expired(expires, today) {
        let ended = crate::patrons::shown(t, expires);
        return Some(t.get_with(ended_key, "date", &ended));
    }
    let ending = crate::enrolment_ending::warning(state, expires, today).await?;
    Some(ending.text(t, ending_key))
}

/// The patron's automatic renewal, on or off, when the library lets patrons change it.
fn own_auto_renewal(policy: &CirculationPolicy, on: bool) -> Option<bool> {
    policy
        .patrons_control_automatic_renewal()
        .value
        .then_some(on)
}

/// `GET /conta`: the patron's own account (spec, items 12 to 16).
pub(crate) async fn account(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<AccountParams>,
) -> Response {
    let Some(accounts) = state.accounts.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    let patron = session.identity.id;
    let desk = (
        state.loans.clone(),
        state.loan_words.notes.clone(),
        state.modules.has_recalls(),
    );
    let suggestions = state.suggestions.clone();
    let messages = state.messages.clone();
    let moment = now(&state);
    let today = moment.date();
    let ports = (accounts, desk, suggestions, messages);
    let at = moment.clone();
    let read = tokio::task::spawn_blocking(move || read_own(&ports, patron, &at)).await;
    let (account, circulation, relatives, standing, messages) = match read {
        Ok(Ok(Some(read))) => read,
        // The patron was removed while signed in.
        Ok(Ok(None)) => return Redirect::to("/conta/entrar").into_response(),
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let (Ok(policy), Ok(offers)) = tokio::join!(
        crate::policy_in_force::read(&state),
        crate::policy_in_force::read_opac(&state)
    ) else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let routing_lists = crate::serials::routing_patron::account_link(&state, patron).await;
    let savings = crate::opac_virtual_card::savings(&state, patron, |pages| pages.account).await;
    let privacy = crate::policy_consent::on_account(&state, patron).await;
    let expired = left_to_the_desk(&policy, account.expires, today);
    let t = &state.inner.i18n;
    let own_renewal = crate::opac_self_renewal::offer(&state, patron).await;
    let renewable = matches!(own_renewal, Some(OwnRenewalOffer::Open(_)));
    let enrolment = enrolment(&state, account.expires, today, renewable).await;
    no_store(render(&OpacAccount {
        t,
        policy: privacy.link,
        policy_reminder: privacy.link.filter(|_| privacy.reminds),
        csrf: &session.csrf,
        name: account.name,
        cardnumber: account.cardnumber,
        branch_name: account.branch_name,
        category_name: account.category_name,
        expires: crate::patrons::shown(t, account.expires),
        extra: account
            .extra_lines
            .iter()
            .map(|line| (line.name.clone(), line.value.clone()))
            .collect(),
        enrolment,
        own_renewal,
        messages: crate::patron_messages::own_rows(&state, &messages),
        restrictions: restriction_lines(t, &circulation.restrictions, expired),
        owed: (circulation.owed.0 > 0)
            .then(|| t.get_with("opac-owes", "amount", &money(t, circulation.owed))),
        notice: notice(t, &params, &circulation.loans, account.expires),
        can_renew: t.portal().renewals && circulation.restrictions.is_empty() && !expired,
        loans: own_loans(t, &circulation, &moment),
        account: account_rows(t, &circulation.lines),
        holds: own_holds(t, &circulation, &policy),
        keeps_history: account.reading_history == ReadingHistory::Kept,
        due: due_form(&state, account.due_notices, account.notice_language).await,
        has_email: account.has_email,
        auto_renew: own_auto_renewal(&policy, account.auto_renew),
        guarantor_view: account.guarantor_view.map(|view| OpacGuarantorView {
            checkouts: view.checkouts,
            fines: view.fines,
        }),
        relatives: relatives
            .iter()
            .map(|relative| relative_line(t, relative, &moment))
            .collect(),
        ways: crate::institutional_login::ways_of(&state, patron).await,
        details: (state.details.is_some() && offers.patron_details().value)
            .then_some("/conta/dados"),
        password: (state.own_passwords.is_some() && offers.password_change().value)
            .then_some("/conta/senha/trocar"),
        card: offers
            .virtual_card()
            .value
            .then_some(crate::opac_virtual_card::PAGE),
        savings,
        suggestions: crate::opac_suggestions::offers(&state, standing)
            .then_some("/conta/sugestoes"),
        interlibrary: crate::interlibrary::portal::link(&state, patron).await,
        copies: crate::copies::link(&state, patron).await,
        bookings: crate::bookings::own::link(&state),
        own_device: crate::self_service::own_device::link(&state, &policy),
        works: crate::academic_deposits::link(&state, patron).await,
        discharges: crate::opac_discharges::link(&state, patron, &policy).await,
        lists: state.patron_lists.is_some().then_some("/conta/listas"),
        serial_alerts: serial_alerts_link(&state),
        routing_lists,
    }))
}

/// The boxes of the notices the patron takes, and the language they take them in.
async fn due_form(
    state: &AppState,
    chosen: elzevir_domain::due_notice::DueNotices,
    language: Option<elzevir_domain::language::Language>,
) -> DueNoticesForm {
    DueNoticesForm {
        languages: crate::due_notices::languages(state, language),
        ..crate::due_notices::form_of(
            chosen,
            String::new(),
            crate::due_notices::Boxes::of(state).await,
        )
    }
}

/// The patron's loans, each with the note the patron may write.
fn own_loans(t: &I18n, circulation: &Circulation, now: &Zoned) -> Vec<OpacLoan> {
    circulation
        .loans
        .iter()
        .map(|loan| OpacLoan {
            note: own_note(loan, circulation.notes.as_deref()),
            ..loan_line(t, loan, now)
        })
        .collect()
}

/// The patron's holds as the page shows them.
fn own_holds(t: &I18n, circulation: &Circulation, policy: &CirculationPolicy) -> Vec<OpacHoldRow> {
    let may = (
        policy.patrons_suspend_holds().value,
        policy.patron_hold_notes().value,
    );
    let mut rows = crate::opac_any_edition::rows(t, &circulation.holds, may);
    crate::opac_recalls::mark(t, &mut rows, &circulation.recalls);
    rows
}

/// Where the patron's new-issue alerts are, while the library keeps subscriptions.
fn serial_alerts_link(state: &AppState) -> Option<&'static str> {
    (state.serial_alerts.is_some() && state.subscriptions.is_some())
        .then_some("/conta/avisos-de-fasciculos")
}

/// A guarantee's loans and debts as the page shows them; their loans renew at the desk or
/// on their own account, not here.
fn relative_line(t: &I18n, relative: &Relative, now: &Zoned) -> OpacRelative {
    OpacRelative {
        name: relative.name.clone(),
        loans: relative.loans.as_ref().map(|loans| {
            loans
                .iter()
                .map(|loan| OpacLoan {
                    renewable: false,
                    ..loan_line(t, loan, now)
                })
                .collect()
        }),
        owed: relative
            .fines
            .as_ref()
            .map(|(owed, _)| t.get_with("opac-relative-owes", "amount", &money(t, *owed))),
        account: relative
            .fines
            .as_ref()
            .map_or_else(Vec::new, |(_, lines)| account_rows(t, lines)),
    }
}

/// `POST /conta/fiadores`: what the patron lets their guarantors see (guarantors.md,
/// item 13; Koha: `opac/opac-privacy.pl`).
pub(crate) async fn set_guarantor_view(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let Some(accounts) = state.accounts.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    let (csrf, view) = view_fields(&fields);
    if !tokens_match(&session.csrf, csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let patron = session.identity.id;
    match tokio::task::spawn_blocking(move || accounts.set_guarantor_view(patron, view)).await {
        Ok(Ok(())) => Redirect::to("/conta?aviso=fiadores#guarantor-view-title").into_response(),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The posted form's token, and the boxes ticked: `emprestimos` for the loans, `multas`
/// for the fines.
pub(crate) fn view_fields(fields: &[(String, String)]) -> (&str, GuarantorView) {
    let csrf = fields
        .iter()
        .find(|(name, _)| name == "csrf")
        .map_or("", |(_, value)| value.as_str());
    let ticked = |box_name: &str| fields.iter().any(|(name, _)| name == box_name);
    (
        csrf,
        GuarantorView {
            checkouts: ticked("emprestimos"),
            fines: ticked("multas"),
        },
    )
}

/// The note of the patron's own loan, while the library takes notes and the Item leaves the
/// building (loan-notes.md, items 2 and 3).
fn own_note(loan: &PatronLoan, notes: Option<&[(ItemId, LoanNote)]>) -> Option<OpacNote> {
    let notes = notes.filter(|_| !loan.on_site)?;
    Some(OpacNote {
        url: crate::opac_loan_note::address(loan.item),
        text: notes
            .iter()
            .find(|(item, _)| *item == loan.item)
            .map(|(_, note)| note.text.clone()),
    })
}

/// Whether the enrolment ended and the library leaves the renewals of such a patron to the
/// desk (docs/specs/opac/patron-account.md, item 23a).
fn left_to_the_desk(policy: &CirculationPolicy, expires: Date, today: Date) -> bool {
    let closed = policy.expired_patron_may_not().value;
    expires < today && closed.contains(OwnAction::Renew)
}

/// Why the patron does not renew here: each restriction, then the ended enrolment.
fn restriction_lines(t: &I18n, held: &[HeldRestriction], expired: bool) -> Vec<String> {
    held.iter()
        .map(|held| restriction_text(t, held))
        .chain(expired.then(|| t.get("opac-renew-expired")))
        .collect()
}

/// A restriction told to the patron, who cannot lift it. Of one the staff placed they read
/// what the staff wrote for them, and never the staff's own reason; of one a rule made,
/// why and since when (docs/specs/circulation/suspension.md, items 17 and 29).
fn restriction_text(t: &I18n, held: &HeldRestriction) -> String {
    let suspended = || suspension_text(t, held.end, "opac-suspended", "opac-suspended-lifted");
    match &held.cause {
        RestrictionCause::Rule(made) => {
            let stopped = match made.kind {
                RestrictionKind::Overdues => t.get("opac-restricted-overdues"),
                RestrictionKind::FailedNotice => t.get("opac-restricted-failed-notice"),
                RestrictionKind::Suspension => suspended(),
            };
            format!("{stopped} {}", suspension_reason::for_patron(t, made))
        }
        RestrictionCause::Staff(placed) => match &placed.patron_text {
            Some(text) => format!("{} {text}", suspended()),
            None => suspended(),
        },
        RestrictionCause::Closing(closing) => t.get_with(
            "opac-restricted-closing",
            "date",
            &crate::patrons::shown(t, closing.since),
        ),
    }
}

fn loan_line(t: &I18n, loan: &PatronLoan, now: &Zoned) -> OpacLoan {
    OpacLoan {
        record: format!("/record/{}", loan.instance.0),
        barcode: loan.barcode.clone(),
        title: loan.title.clone(),
        due: due_text(t, &loan.due),
        overdue: loan.due.timestamp() < now.timestamp(),
        renewals_left: crate::patron_card::renewals_left(t, loan, now),
        renewable: !loan.on_site && loan.renewals_left > 0 && loan.recalled_from.is_none(),
        asked_back: loan.recalled_from.is_some(),
        auto_renewal: loan
            .auto_renewal
            .map(|scheduled| crate::print_notices::scheduled_text(t, scheduled)),
        // A guarantor does not read it (loan-notes.md, item 13).
        note: None,
    }
}

/// What the page says after a renewal; an unknown code or barcode says nothing.
fn notice(
    t: &I18n,
    params: &AccountParams,
    loans: &[PatronLoan],
    expires: Date,
) -> Option<OpacNotice> {
    if let Some(barcode) = &params.renovado {
        let text = match loans.iter().find(|loan| &loan.barcode == barcode) {
            Some(loan) => t.get_texts(
                "opac-renewed",
                &[("title", &loan.title), ("date", &due_text(t, &loan.due))],
            ),
            None => t.get("opac-renewed-plain"),
        };
        return Some(OpacNotice {
            refused: false,
            text,
        });
    }
    if params.aviso.as_deref() == Some("inscricao") {
        return Some(OpacNotice {
            refused: false,
            text: t.get_with(
                "opac-self-renewal-done",
                "date",
                &crate::patrons::shown(t, expires),
            ),
        });
    }
    if let Some((refused, key)) = params.aviso.as_deref().and_then(done_key) {
        return Some(OpacNotice {
            refused,
            text: t.get(key),
        });
    }
    let key = refusal_key(params.recusa.as_deref()?)?;
    Some(OpacNotice {
        refused: true,
        text: t.get(key),
    })
}

/// The notice of a hold or history form after the redirect: whether it was refused, and
/// its text.
fn done_key(code: &str) -> Option<(bool, &'static str)> {
    Some(match code {
        "reserva" => (false, "opac-hold-placed"),
        "reservas" => (false, "opac-holds-all-placed"),
        "pedido" => (false, "opac-any-edition-placed"),
        "edicao_tirada" => (false, "opac-request-taken-out"),
        "reserva_cancelada" => (false, "opac-hold-cancelled"),
        "reserva_separada" => (true, "opac-hold-set-aside"),
        "cancelamento_pedido" => (false, "opac-hold-cancel-asked"),
        "reserva_na_fila" => (true, "opac-hold-back-in-queue"),
        "reserva_suspensa" => (false, "opac-hold-suspended"),
        "reserva_retomada" => (false, "opac-hold-resumed"),
        "retirada" => (false, "opac-hold-pickup-changed"),
        "retirada_separada" => (true, "opac-hold-pickup-waiting"),
        "retirada_fixa" => (true, "opac-hold-pickup-off"),
        "devolucao_pedida" => (false, "opac-recall-done"),
        "devolucao_retirada" => (false, "opac-recall-withdrawn"),
        "devolucao_mudou" => (true, "opac-recall-changed"),
        "devolucao_sem_pedido" => (true, "opac-recall-none"),
        "devolucao_na_estante" => (true, "opac-recall-on-shelf"),
        "devolucao_limite" => (true, "opac-recall-limit"),
        "devolucao_nao" => (true, "opac-recall-not-now"),
        "nota" => (false, "opac-loan-note-saved"),
        "politica" => (false, "opac-policy-saved"),
        "entrada_desfeita" => (false, "opac-way-undone"),
        "entrada_unica" => (true, "opac-way-only"),
        "nota_tirada" => (false, "opac-loan-note-removed"),
        "nota_desligada" => (true, "loan-note-error-off"),
        "suspensao_separada" => (true, "opac-hold-suspend-set-aside"),
        "historico_sim" => (false, "opac-history-started"),
        "historico_nao" => (false, "opac-history-stopped"),
        "historico_esquecido" => (false, "opac-history-stopped-forgotten"),
        "avisos" => (false, "due-notices-saved"),
        "avisos_dias" => (true, "due-notices-error-days"),
        "fiadores" => (false, "guarantor-view-saved"),
        "mensagem_lida" => (false, "opac-message-was-read"),
        "mensagem_encerrada" => (true, "opac-message-gone"),
        _ => return None,
    })
}

/// The code a refusal travels as in the address after the redirect.
pub(crate) const fn refusal_code(refusal: &RenewRefusal) -> &'static str {
    match refusal {
        RenewRefusal::UnknownBarcode | RenewRefusal::NotOnLoan => "no_loan",
        RenewRefusal::Refused(RenewalRefusal::OnSite) => "on_site",
        RenewRefusal::Refused(RenewalRefusal::LeftOut { .. }) => "left_out",
        RenewRefusal::Refused(RenewalRefusal::WantedBack { .. }) => "wanted_back",
        RenewRefusal::Refused(RenewalRefusal::NoMoreTime { .. }) => "no_more_time",
        RenewRefusal::Refused(RenewalRefusal::TooMany { .. }) => "too_many",
        RenewRefusal::Refused(RenewalRefusal::Overdue { .. }) => "overdue",
        RenewRefusal::Refused(
            RenewalRefusal::TooMuchOwing { .. } | RenewalRefusal::AutomaticDebt { .. },
        ) => "owing",
        RenewRefusal::Refused(RenewalRefusal::AutomaticTooLate { .. }) => "too_late",
        RenewRefusal::Refused(RenewalRefusal::Recalled) => "recalled",
        RenewRefusal::Refused(RenewalRefusal::OnHold) => "on_hold",
        RenewRefusal::Refused(RenewalRefusal::Booked { .. }) => "booked",
        RenewRefusal::Refused(RenewalRefusal::TooSoon { .. }) => "too_soon",
        RenewRefusal::NoDueDate => "no_due_date",
        RenewRefusal::Expired { .. }
        | RenewRefusal::Refused(RenewalRefusal::AutomaticExpired { .. }) => "expired",
        // The OPAC never sends an override or an exception (desk-exceptions.md, item 3),
        // so the next four do not come, nor does a renewal confirmed as it was shown or one
        // read twice at the desk; if they did, the patron is sent to the desk.
        RenewRefusal::Refused(RenewalRefusal::Restricted { .. })
        | RenewRefusal::Restricted
        | RenewRefusal::ExceptionNotPermitted
        | RenewRefusal::ExceptionReason(_)
        | RenewRefusal::DueDateNotPermitted
        | RenewRefusal::MomentsAgo { .. }
        | RenewRefusal::Changed => "restricted",
    }
}

fn refusal_key(code: &str) -> Option<&'static str> {
    Some(match code {
        "no_loan" => "opac-renew-no-loan",
        "on_site" => "opac-renew-on-site",
        "left_out" => "opac-renew-left-out",
        "wanted_back" => "opac-renew-wanted-back",
        "no_more_time" => "opac-renew-no-more-time",
        "too_many" => "opac-renew-too-many",
        "overdue" => "opac-renew-overdue",
        "owing" => "opac-renew-owing",
        "recalled" => "opac-renew-recalled",
        "on_hold" => "opac-renew-on-hold",
        "booked" => "opac-renew-booked",
        "too_soon" => "opac-renew-too-soon",
        "too_late" => "opac-renew-too-late",
        "no_due_date" => "opac-renew-no-due-date",
        "expired" => "opac-renew-expired",
        "restricted" => "opac-renew-restricted",
        "not_offered" => "opac-renew-only-desk",
        _ => return None,
    })
}

/// Fields of a loan's renewal button.
#[derive(Deserialize)]
pub(crate) struct RenewFields {
    csrf: String,
    barcode: String,
}

/// `POST /conta/renovar`: the patron renews one of their loans (spec, items 17 to 20).
pub(crate) async fn renew(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<RenewFields>,
) -> Response {
    let Some(desk) = state.loans.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    if !state.inner.i18n.portal().renewals {
        return Redirect::to("/conta?recusa=not_offered#loans-title").into_response();
    }
    let patron = session.identity.id;
    let barcode = form.barcode.trim().to_owned();
    let request = RenewRequest {
        barcode: barcode.clone(),
        override_limit: false,
        exception: None,
        desk: None,
        at: now(&state),
        by_patron: Some(patron),
        as_shown: None,
        self_check: false,
        at_desk: false,
        through_api: false,
        chosen_due: None,
    };
    let done = tokio::task::spawn_blocking(move || desk.renew_own(patron, request)).await;
    match done {
        Ok(Ok(_)) => {
            // A barcode that would need escaping is left out; the notice is then plainer.
            let plain = barcode
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte));
            let shown = if plain { barcode.as_str() } else { "" };
            Redirect::to(&format!("/conta?renovado={shown}#loans-title")).into_response()
        }
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Renew(refusal)))) => Redirect::to(
            &format!("/conta?recusa={}#loans-title", refusal_code(&refusal)),
        )
        .into_response(),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
