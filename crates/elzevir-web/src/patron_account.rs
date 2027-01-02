// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's account on their record: the lines, and paying or writing off
//! (docs/specs/circulation/account.md).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::accounts::{
    AccountLine, AccountLineId, AlreadyRecorded, LineKind, MAX_LINES_PER_PAYMENT,
    ManualEntryRefusal, PayRefusal, PaymentRequest, ReduceRefusal, SendId, UseCredits, VoidRequest,
};
use elzevir_app::cash::CashRegisterId;
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::loans::LoanDesk;
use elzevir_app::patron_payment_methods::PaymentMethodId;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_data::policy_choice::ChoiceKey;
use elzevir_domain::account::{CreditType, PaymentKind};
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{AccountRow, I18n, Notice, PatronSection};

use crate::AppState;
use crate::circulation::{Outcome, answer, money, now, ok, open, refusal_notices, refused};
use crate::loan_refusals::{Setting, setting_source};
use crate::patron_loans::paid_renewals;
use crate::patrons::{clock, shown};
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// Most characters of an amount typed at the desk.
const MAX_AMOUNT_LENGTH: usize = 12;

/// The message that names a type of line: `account-` and Koha's code, in lowercase with
/// hyphens (`RENT_DAILY` is `account-rent-daily`).
pub(crate) fn label_key(kind: LineKind) -> String {
    let code = match kind {
        LineKind::Debit(debit) => debit.code(),
        LineKind::Credit(credit) => credit.code(),
    };
    format!("account-{}", code.to_ascii_lowercase().replace('_', "-"))
}

/// The lines of the account as shown.
pub(crate) fn account_rows(t: &I18n, lines: &[AccountLine]) -> Vec<AccountRow> {
    lines
        .iter()
        .map(|line| {
            let mut what = t.get(&label_key(line.kind));
            if line.void {
                what = t.get_texts("account-voided", &[("what", &what)]);
            }
            AccountRow {
                id: line.id.0,
                day: shown(t, line.day),
                description: [Some(&what), line.barcode.as_ref(), line.method.as_ref()]
                    .into_iter()
                    .flatten()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(" · "),
                reason: line.reason.clone(),
                amount: money(t, line.amount),
                outstanding: money(t, line.outstanding),
                payable: matches!(line.kind, LineKind::Debit(_)) && line.outstanding.0 > 0,
                discountable: line.discountable.0 > 0,
                refundable: line.refundable.0 > 0,
                // A sale is given back, not voided (sales.md, item 19).
                voidable: matches!(line.kind, LineKind::Credit(kind) if kind != CreditType::Purchase)
                    && !line.void,
                asks_if_handed: line.handed,
                given_back: (line.given_back.0 > 0).then(|| money(t, line.given_back)),
                receipt: matches!(line.kind, LineKind::Credit(_)),
                receipt_number: line.receipt_number.clone(),
            }
        })
        .collect()
}

/// The digits of `whole`, whose thousands may be grouped in one of the ways an amount is
/// written, but never by the `decimal` mark after it (docs/specs/opac/written-forms.md, item
/// 5); `None` when it is not written like that.
fn ungrouped(whole: &str, decimal: Option<char>) -> Option<String> {
    let digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
    let Some(grouping) = whole.chars().find(|c| !c.is_ascii_digit()) else {
        return Some(whole.to_owned());
    };
    if !matches!(grouping, '.' | ',' | ' ' | '\u{a0}' | '\'') || Some(grouping) == decimal {
        return None;
    }
    let mut groups = whole.split(grouping);
    let first = groups.next()?;
    let well_grouped = (1..=3).contains(&first.len())
        && digits(first)
        && groups.all(|group| group.len() == 3 && digits(group));
    well_grouped.then(|| whole.replace(grouping, ""))
}

/// An amount typed at the desk (`2`, `2,5`, `2.50`, `1.234,56`), in cents, with either
/// decimal mark; `None` when it is not one.
pub(crate) fn typed_amount(text: &str) -> Option<Money> {
    let text = text.trim();
    if text.is_empty() || text.len() > MAX_AMOUNT_LENGTH {
        return None;
    }
    let (whole, cents) = text.rsplit_once([',', '.']).unwrap_or((text, ""));
    let digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || !digits(cents) || cents.len() > 2 {
        return None;
    }
    let mark = text.get(whole.len()..).and_then(|rest| rest.chars().next());
    let whole = ungrouped(whole, mark)?;
    let whole: i64 = whole.parse().ok()?;
    let cents: i64 = match cents.len() {
        0 => 0,
        1 => cents.parse::<i64>().ok()? * 10,
        _ => cents.parse().ok()?,
    };
    whole.checked_mul(100)?.checked_add(cents).map(Money)
}

/// What the account form asked for.
struct PayForm {
    csrf: String,
    kind: Option<PaymentKind>,
    void: Option<AccountLineId>,
    /// The refund to void was not handed to the patron (account.md, item 48a).
    no_money_left: bool,
    use_credits: bool,
    note: String,
    amount: String,
    method: Option<PaymentMethodId>,
    register: Option<CashRegisterId>,
    desk: Option<i64>,
    lines: Vec<AccountLineId>,
    send: Option<SendId>,
}

impl PayForm {
    /// The permission that what the form asks needs.
    fn permission(&self) -> Permission {
        if self.void.is_some() || self.kind == Some(PaymentKind::Writeoff) {
            Permission::WriteOff
        } else {
            Permission::ReceivePayments
        }
    }

    /// The refusal when the account lacks what the form asks: writing off and voiding a credit have their own
    /// (docs/specs/operations/staff-profiles.md, item 41), as the writer checks too.
    fn refused(&self, session: &ActiveSession) -> Option<Response> {
        let needed = self.permission();
        (!session.identity.can(needed)).then(|| crate::refusal::lacks(&[needed]))
    }
}

fn read_form(fields: Vec<(String, String)>) -> Option<PayForm> {
    let mut form = PayForm {
        csrf: String::new(),
        kind: None,
        void: None,
        no_money_left: false,
        use_credits: false,
        note: String::new(),
        amount: String::new(),
        method: None,
        register: None,
        desk: None,
        lines: Vec::new(),
        send: None,
    };
    for (name, value) in fields {
        match name.as_str() {
            "csrf" => form.csrf = value,
            "op" if value == "pay" => form.kind = Some(PaymentKind::Payment),
            "op" if value == "writeoff" => form.kind = Some(PaymentKind::Writeoff),
            "op" if value == "replacement" => form.kind = Some(PaymentKind::Replacement),
            "op" if value == "compensation" => form.kind = Some(PaymentKind::Compensation),
            "op" if value == "credits" => form.use_credits = true,
            "amount" => form.amount = value,
            // The first option says that the method was not stated, or no register chosen.
            "method" | "register" if value.is_empty() => {}
            "method" => form.method = Some(PaymentMethodId(value.parse().ok()?)),
            "register" => form.register = Some(CashRegisterId(value.parse().ok()?)),
            "void" | "void-unpaid" => {
                form.void = Some(AccountLineId(value.parse().ok()?));
                form.no_money_left = name == "void-unpaid";
            }
            "note" => form.note = value,
            "desk" => form.desk = value.parse().ok(),
            "send" => form.send = Some(SendId::parse(&value)?),
            "line" => {
                let line = AccountLineId(value.parse().ok()?);
                // One beyond the most is enough for the writer to refuse them.
                if form.lines.len() <= MAX_LINES_PER_PAYMENT {
                    form.lines.push(line);
                }
            }
            _ => return None,
        }
    }
    Some(form)
}

/// Why the writer did not do what was asked.
pub(crate) struct NotDone {
    /// What to say.
    pub(crate) notices: Vec<Notice>,
    /// The line the same form had already recorded.
    pub(crate) recorded: Option<AccountLineId>,
}

impl From<Vec<Notice>> for NotDone {
    fn from(notices: Vec<Notice>) -> Self {
        Self {
            notices,
            recorded: None,
        }
    }
}

/// The answer to a form sent again: a neutral line when it asked for the same thing, or
/// what was recorded from it when it asks for something else (account.md, item 37).
fn already_recorded(t: &I18n, recorded: &AlreadyRecorded) -> NotDone {
    let texts = [
        ("amount", money(t, recorded.amount)),
        ("day", shown(t, recorded.at.date())),
        ("time", clock(t, recorded.at.time())),
    ];
    let texts: Vec<(&str, &str)> = texts.iter().map(|(name, text)| (*name, &**text)).collect();
    NotDone {
        notices: vec![if recorded.same {
            ok(t.get_texts("account-already-recorded", &texts))
        } else {
            refused(t.get_texts("account-form-used", &texts))
        }],
        recorded: Some(recorded.line),
    }
}

/// Why a payment without a method was refused, from where that was decided, and the next step
/// (account.md, item 54).
fn method_required(t: &I18n, refusal: &PayRefusal) -> String {
    let key = refusal.message_key();
    match refusal {
        PayRefusal::MethodRequired { origin, .. } => {
            let source =
                setting_source(t, Setting::Choice(ChoiceKey::RequirePaymentMethod), *origin);
            t.get_texts(key, &[("source", &source)])
        }
        _ => t.get(key),
    }
}

/// Runs `command` at the writer: its output, why it was not done, or the response when the
/// writer cannot answer.
pub(crate) async fn circulate(
    loans: &Arc<dyn LoanDesk>,
    actor: StaffId,
    command: CirculationCommand,
    t: &I18n,
) -> Result<Result<CirculationOutput, NotDone>, Response> {
    let writer = Arc::clone(loans);
    match tokio::task::spawn_blocking(move || writer.circulate(actor, command)).await {
        Ok(Ok(output)) => Ok(Ok(output)),
        Ok(Err(CirculationDeskError::Refused(
            CirculationRefusal::Pay(PayRefusal::AlreadyRecorded(recorded))
            | CirculationRefusal::Manual(ManualEntryRefusal::AlreadyRecorded(recorded))
            | CirculationRefusal::Reduce(ReduceRefusal::AlreadyRecorded(recorded)),
        ))) => Ok(Err(already_recorded(t, &recorded))),
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Pay(
            required @ PayRefusal::MethodRequired { .. },
        )))) => Ok(Err(vec![refused(method_required(t, &required))].into())),
        Ok(Err(CirculationDeskError::Refused(refusal))) => {
            Ok(Err(refusal_notices(t, &refusal).into()))
        }
        Ok(Err(CirculationDeskError::Busy)) => {
            Ok(Err(vec![refused(t.get("circulation-busy"))].into()))
        }
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            Err(StatusCode::SERVICE_UNAVAILABLE.into_response())
        }
    }
}

/// The notices of a void (account.md, items 28 to 31 and 48a), which says `done` when it
/// happened.
async fn void_notices(
    loans: &Arc<dyn LoanDesk>,
    actor: StaffId,
    (command, done): (CirculationCommand, &str),
    t: &I18n,
) -> Result<Vec<Notice>, Response> {
    Ok(match circulate(loans, actor, command, t).await? {
        Ok(CirculationOutput::Voided(voided)) => vec![ok(t.get_texts(
            done,
            &[
                ("amount", &money(t, voided.amount)),
                ("owed", &money(t, voided.owed)),
            ],
        ))],
        Ok(_) => Vec::new(),
        Err(not_done) => not_done.notices,
    })
}

/// Uses the credits waiting (account.md, item 40): what to say of it and of the loans that
/// this renewed.
async fn credit_notices(
    (state, session): (&AppState, &ActiveSession),
    loans: &Arc<dyn LoanDesk>,
    command: CirculationCommand,
) -> Result<Vec<Notice>, Response> {
    let t = &state.inner.i18n;
    Ok(
        match circulate(loans, session.identity.id, command, t).await? {
            Ok(CirculationOutput::CreditsUsed(done)) => {
                let mut notices = vec![ok(t.get_texts(
                    "account-credits-used",
                    &[
                        ("amount", &money(t, done.used)),
                        ("owed", &money(t, done.owed)),
                    ],
                ))];
                notices.extend(paid_renewals(state, session, done.renewals).await);
                notices
            }
            Ok(_) => Vec::new(),
            Err(not_done) => not_done.notices,
        },
    )
}

/// Whether credits wait on an account that owes, so that using them does something
/// (account.md, item 40).
pub(crate) fn credits_wait(lines: &[AccountLine]) -> bool {
    lines.iter().any(|line| line.outstanding.0 < 0)
        && lines.iter().any(|line| line.outstanding.0 > 0)
}

/// `POST /equipe/leitores/{id}/conta`: pays or writes off, and shows the record again.
pub(crate) async fn pay(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, patrons, loans) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(form) = read_form(fields) else {
        return (StatusCode::BAD_REQUEST, "unknown field").into_response();
    };
    if let Some(refusal) = form.refused(&session) {
        return refusal;
    }
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(desk) = form.desk else {
        return (StatusCode::BAD_REQUEST, "unknown action").into_response();
    };
    let patron = PatronId(id);
    let desk = BranchId(desk);
    if let Err(refusal) =
        crate::active_branch::within_reach(&state, &session, desk, form.permission()).await
    {
        return refusal;
    }
    let outcome = match recorded(&state, &session, &loans, form, (patron, desk)).await {
        Ok(outcome) => outcome,
        Err(response) => return response,
    };
    answer(
        &state,
        &session,
        &headers,
        (patrons, loans),
        patron,
        outcome,
    )
    .await
}

/// Does what the account form asks at `desk`, and what the page says of it.
async fn recorded(
    state: &AppState,
    session: &ActiveSession,
    loans: &Arc<dyn LoanDesk>,
    form: PayForm,
    (patron, desk): (PatronId, BranchId),
) -> Result<Outcome, Response> {
    let t = &state.inner.i18n;
    let actor = session.identity.id;
    // Even when refused, so the form comes back with the register that was chosen.
    crate::cash::chosen(state, session, (desk, form.register));
    let mut outcome = Outcome::of(PatronSection::Account, Some(desk));
    if let Some(line) = form.void {
        let note = form.note.trim();
        let command = CirculationCommand::VoidCredit(VoidRequest {
            patron,
            line,
            note: (!note.is_empty()).then(|| note.to_owned()),
            desk,
            at: now(state),
            register: form.register,
            no_money_left: form.no_money_left,
        });
        let done = if form.no_money_left {
            "account-void-unpaid-done"
        } else {
            "account-void-done"
        };
        outcome.notices = void_notices(loans, actor, (command, done), t).await?;
        return Ok(outcome);
    }
    if form.use_credits {
        let at = now(state);
        let command = CirculationCommand::UseCredits(UseCredits { patron, desk, at });
        outcome.notices = credit_notices((state, session), loans, command).await?;
        return Ok(outcome);
    }
    let (Some(kind), Some(send)) = (form.kind, form.send) else {
        return Err((StatusCode::BAD_REQUEST, "unknown action").into_response());
    };
    let Some(amount) = typed_amount(&form.amount) else {
        outcome.notices.push(refused(t.get("account-error-amount")));
        return Ok(outcome);
    };
    // As with the method, only a payment puts money in a register.
    let register = form.register.filter(|_| kind == PaymentKind::Payment);
    let command = CirculationCommand::Pay(PaymentRequest {
        patron,
        kind,
        amount,
        lines: form.lines,
        // The field is beside every button; only a payment receives money.
        method: form.method.filter(|_| kind == PaymentKind::Payment),
        desk,
        at: now(state),
        send: Some(send),
        register,
        terminal: None,
    });
    match circulate(loans, actor, command, t).await? {
        Ok(CirculationOutput::Paid(paid)) => {
            let key = match kind {
                PaymentKind::Payment => "account-paid",
                PaymentKind::Writeoff => "account-written-off",
                PaymentKind::Replacement => "account-replaced",
                PaymentKind::Compensation => "account-compensated",
            };
            outcome.notices.push(ok(t.get_texts(
                key,
                &[
                    ("amount", &money(t, amount)),
                    ("owed", &money(t, paid.owed)),
                ],
            )));
            outcome.receipt = Some(paid.credit.0);
            outcome.print_receipt = kind == PaymentKind::Payment
                && crate::policy_in_force::read(state)
                    .await
                    .is_ok_and(|policy| policy.open_receipt_after_payment().value);
            let renewed = paid_renewals(state, session, paid.renewals).await;
            outcome.notices.extend(renewed);
        }
        Ok(_) => {}
        Err(not_done) => {
            outcome.notices = not_done.notices;
            outcome.receipt = not_done.recorded.map(|credit| credit.0);
        }
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use elzevir_domain::account::DebitType;

    use super::*;

    #[test]
    fn every_type_of_line_has_a_name_in_both_languages() {
        let kinds = DebitType::ALL
            .into_iter()
            .map(LineKind::Debit)
            .chain(CreditType::ALL.into_iter().map(LineKind::Credit));
        for kind in kinds {
            for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
                assert!(t.has(&label_key(kind)), "{kind:?}");
            }
        }
        assert_eq!(
            label_key(LineKind::Debit(DebitType::RentDaily)),
            "account-rent-daily"
        );
    }

    #[test]
    fn amounts_are_typed_with_a_comma_or_a_point() {
        assert_eq!(typed_amount("2"), Some(Money(200)));
        assert_eq!(typed_amount(" 2,5 "), Some(Money(250)));
        assert_eq!(typed_amount("2.50"), Some(Money(250)));
        assert_eq!(typed_amount("0,05"), Some(Money(5)));
        // As each form of the library writes it.
        for shown in [
            "1.234,56",
            "1,234.56",
            "1 234,56",
            "1\u{a0}234,56",
            "1'234.56",
        ] {
            assert_eq!(typed_amount(shown), Some(Money(123_456)), "{shown}");
        }
        for wrong in ["1.234", "1,234,56", "12.34,56", "1.234 567,8", ".5.5"] {
            assert_eq!(typed_amount(wrong), None, "{wrong}");
        }
        for wrong in ["", "-1", "2,505", "abc", ",50", "99999999999999"] {
            assert_eq!(typed_amount(wrong), None, "{wrong}");
        }
    }
}
