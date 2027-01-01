// SPDX-License-Identifier: GPL-3.0-or-later
//! Renewing several loans of the patron record at once: the marked ones, or all of them
//! (docs/specs/circulation/renewal.md, items 16 to 19; interface §24.2, items 8 and 9).
//!
//! Each loan goes through the record's own renewal command, one by one, so a batch gets
//! for each loan the answer its own "Renew" button gives, and one audit entry per renewal.

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::accounts::PaidRenewal;
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::loans::{LoanDesk, RenewRequest};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{Notice, PatronSection};
use jiff::Zoned;

use crate::AppState;
use crate::circulation::{Outcome, answer, due_text, fined, now, ok, open, refused};
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// Which loans the form renews.
#[derive(Debug, PartialEq, Eq)]
enum Which {
    /// Every loan the patron has now.
    All,
    /// The loans of these barcodes.
    Marked(Vec<String>),
}

/// Reads the form: the token, the desk and the loans; `None` when a field is unknown or
/// missing.
fn read_form(fields: Vec<(String, String)>) -> Option<(String, Option<BranchId>, Which)> {
    let (mut csrf, mut desk, mut op) = (String::new(), None, None);
    let mut marked = Vec::new();
    for (name, value) in fields {
        match name.as_str() {
            "csrf" => csrf = value,
            "desk" => desk = value.parse().ok().map(BranchId),
            "loan" => marked.push(value),
            "op" => op = Some(value),
            _ => return None,
        }
    }
    let which = match op?.as_str() {
        "renew-all" => Which::All,
        "renew-marked" => Which::Marked(marked),
        _ => return None,
    };
    Some((csrf, desk, which))
}

/// A loan that was not renewed.
pub(crate) struct NotRenewed {
    pub(crate) barcode: String,
    pub(crate) title: String,
    pub(crate) refusal: CirculationRefusal,
}

/// What a batch did, in the order of the record's list.
#[derive(Default)]
pub(crate) struct Batch {
    /// The new due date of each renewed loan.
    renewed: Vec<Zoned>,
    /// The overdue fines of the loans renewed late.
    fines: i64,
    /// What is left to pay of those fines.
    fines_owed: i64,
    /// What had been paid over those fines, now the patron's credit.
    overpaid: i64,
    /// The fees of the renewals.
    fees: i64,
    not_renewed: Vec<NotRenewed>,
    /// Marked barcodes that are not on loan to this patron any more.
    gone: Vec<String>,
    /// Loans left untouched because the writer had no room; they can be sent again.
    left: usize,
}

/// Renews the loans of `patron` that `which` names, each by its own command. The loans are
/// read now, so a mark never reaches a loan of someone else.
fn renew_each(
    loans: &dyn LoanDesk,
    (actor, patron): (StaffId, PatronId),
    (desk, at): (Option<BranchId>, &Zoned),
    which: Which,
) -> Result<Batch, CirculationDeskError> {
    let mut gone = Vec::new();
    let mut chosen = loans.loans(patron, desk, at.date())?;
    if let Which::Marked(marked) = which {
        gone = marked
            .iter()
            .filter(|barcode| !chosen.iter().any(|loan| &loan.barcode == *barcode))
            .cloned()
            .collect();
        chosen.retain(|loan| marked.contains(&loan.barcode));
    }
    let requests = chosen.into_iter().map(|loan| {
        let request = RenewRequest {
            barcode: loan.barcode,
            override_limit: false,
            exception: None,
            desk,
            at: at.clone(),
            by_patron: None,
            as_shown: None,
            self_check: false,
            at_desk: false,
            through_api: false,
            chosen_due: None,
        };
        (loan.title, request)
    });
    let batch = renew_all(loans, actor, requests.collect())?;
    Ok(Batch { gone, ..batch })
}

/// Sends each renewal, with the title of what it renews, as a command of its own.
pub(crate) fn renew_all(
    loans: &dyn LoanDesk,
    actor: StaffId,
    requests: Vec<(String, RenewRequest)>,
) -> Result<Batch, CirculationDeskError> {
    let mut batch = Batch::default();
    let total = requests.len();
    for (done, (title, request)) in requests.into_iter().enumerate() {
        let barcode = request.barcode.clone();
        match loans.circulate(actor, CirculationCommand::Renew(request)) {
            Ok(CirculationOutput::Renewed(renewed)) => {
                batch.fines += renewed.fine.map_or(0, |fine| fine.0);
                batch.fines_owed += renewed.fine_owed.0;
                batch.overpaid += renewed.overpaid.map_or(0, |over| over.0);
                batch.fees += renewed.rental.total().map_or(0, |fee| fee.0);
                batch.renewed.push(renewed.due);
            }
            Ok(_) => {}
            Err(CirculationDeskError::Refused(refusal)) => batch.not_renewed.push(NotRenewed {
                barcode,
                title,
                refusal,
            }),
            // What was renewed stays renewed, so the answer says how far it went.
            Err(CirculationDeskError::Busy) => {
                batch.left = total - done;
                break;
            }
            Err(error @ CirculationDeskError::Unavailable(_)) => return Err(error),
        }
    }
    Ok(batch)
}

/// What happened to the loans whose fine was paid whole (docs/specs/circulation/renewal.md,
/// item 6d), told as for a batch.
pub(crate) async fn paid_renewals(
    state: &AppState,
    session: &ActiveSession,
    renewals: Vec<PaidRenewal>,
) -> Vec<Notice> {
    let mut batch = Batch::default();
    for loan in renewals {
        match loan.outcome {
            Ok(renewed) => {
                batch.fines += renewed.fine.map_or(0, |fine| fine.0);
                batch.fines_owed += renewed.fine_owed.0;
                batch.overpaid += renewed.overpaid.map_or(0, |over| over.0);
                batch.fees += renewed.rental.total().map_or(0, |fee| fee.0);
                batch.renewed.push(renewed.due);
            }
            Err(refusal) => batch.not_renewed.push(NotRenewed {
                barcode: loan.barcode,
                title: loan.title,
                refusal: CirculationRefusal::Renew(refusal),
            }),
        }
    }
    lines(state, session, batch).await
}

/// Adds `item` to the group of `key`, keeping the order in which the groups appeared.
fn group(groups: &mut Vec<(String, Vec<String>)>, key: String, item: String) {
    match groups.iter_mut().find(|(known, _)| *known == key) {
        Some((_, items)) => items.push(item),
        None => groups.push((key, vec![item])),
    }
}

/// Each reason not to renew, with the loans that have it. Loans refused for the same reason
/// share its line, which names them all.
pub(crate) async fn reasons(
    state: &AppState,
    session: &ActiveSession,
    refused: Vec<NotRenewed>,
) -> Vec<(String, String)> {
    let mut reasons = Vec::new();
    for loan in refused {
        let why = crate::loan_refusals::explained(state, session, &loan.refusal)
            .await
            .into_iter()
            .map(|notice| notice.text)
            .collect::<Vec<_>>()
            .join(" ");
        let named = format!("{} ({})", loan.title, loan.barcode);
        group(&mut reasons, why, named);
    }
    let reasons = reasons.into_iter();
    reasons
        .map(|(why, loans)| (why, loans.join("; ")))
        .collect()
}

/// The lines of a batch: how many were renewed until each date, then why each of the
/// others was not.
pub(crate) async fn lines(state: &AppState, session: &ActiveSession, batch: Batch) -> Vec<Notice> {
    let t = &state.inner.i18n;
    let mut notices = Vec::new();
    let mut dates: Vec<(String, u64)> = Vec::new();
    for due in &batch.renewed {
        let date = due_text(t, due);
        match dates.iter_mut().find(|(known, _)| *known == date) {
            Some((_, count)) => *count += 1,
            None => dates.push((date, 1)),
        }
    }
    for (date, count) in &dates {
        notices.push(ok(t.get_numbers_and_texts(
            "loans-batch-renewed",
            &[("count", *count)],
            &[("date", date)],
        )));
    }
    let total = |cents: i64| (cents > 0).then_some(Money(cents));
    let left = Money(batch.fines_owed);
    notices.extend(fined(t, (total(batch.fines), left, total(batch.overpaid))));
    notices.extend(crate::rental_fee_texts::renewed(t, total(batch.fees)));
    let reasons = reasons(state, session, batch.not_renewed).await;
    for (why, loans) in reasons {
        notices.push(refused(t.get_texts(
            "loans-batch-not-renewed",
            &[("loans", &loans), ("why", &why)],
        )));
    }
    notices.extend(
        batch
            .gone
            .iter()
            .map(|barcode| refused(t.get_with("loans-batch-gone", "barcode", barcode))),
    );
    if batch.left > 0 {
        let left = u64::try_from(batch.left).unwrap_or(u64::MAX);
        notices.push(refused(
            t.get_numbers("loans-batch-left", &[("count", left)]),
        ));
    }
    notices
}

/// `POST /equipe/leitores/{id}/emprestimos`: renews the marked loans, or all, and shows the
/// record again in the Loans section with what happened to each.
pub(crate) async fn renew(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, patrons, loans) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some((csrf, desk, which)) = read_form(fields) else {
        return (StatusCode::BAD_REQUEST, "unknown field").into_response();
    };
    if !tokens_match(&session.csrf, &csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let patron = PatronId(id);
    let mut outcome = Outcome::of(PatronSection::Loans, desk);
    if which == Which::Marked(Vec::new()) {
        outcome.notices.push(refused(t.get("loans-batch-none")));
    } else {
        let (at, actor) = (now(&state), session.identity.id);
        let writer = std::sync::Arc::clone(&loans);
        let done = tokio::task::spawn_blocking(move || {
            renew_each(&*writer, (actor, patron), (desk, &at), which)
        })
        .await;
        let Ok(Ok(batch)) = done else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        outcome.notices = lines(&state, &session, batch).await;
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn read(pairs: &[(&str, &str)]) -> Option<(String, Option<BranchId>, Which)> {
        read_form(
            pairs
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
        )
    }

    #[test]
    fn the_form_names_the_marked_loans_or_all() {
        assert_eq!(
            read(&[
                ("csrf", "t"),
                ("desk", "2"),
                ("loan", "01"),
                ("loan", "02"),
                ("op", "renew-marked"),
            ]),
            Some((
                "t".to_owned(),
                Some(BranchId(2)),
                Which::Marked(vec!["01".to_owned(), "02".to_owned()])
            ))
        );
        // "All" ignores the marks: it is every loan the patron has.
        assert_eq!(
            read(&[("loan", "01"), ("op", "renew-all")]),
            Some((String::new(), None, Which::All))
        );
        assert_eq!(read(&[("loan", "01")]), None);
        assert_eq!(read(&[("op", "return-all")]), None);
        assert_eq!(read(&[("op", "renew-all"), ("override", "1")]), None);
    }

    #[test]
    fn loans_with_the_same_reason_share_its_line() {
        let mut groups = Vec::new();
        for (why, loan) in [("debt", "A"), ("hold", "B"), ("debt", "C")] {
            group(&mut groups, why.to_owned(), loan.to_owned());
        }
        assert_eq!(
            groups,
            [
                ("debt".to_owned(), vec!["A".to_owned(), "C".to_owned()]),
                ("hold".to_owned(), vec!["B".to_owned()]),
            ]
        );
    }
}
