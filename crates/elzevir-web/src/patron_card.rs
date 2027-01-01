// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's card and loan cards on the staff side of the wall, and the zoom the page
//! opens in (interface §24).

use std::collections::BTreeSet;

use axum::http::HeaderMap;
use axum::response::Response;
use elzevir_app::loans::{LoanUrgency, PatronLoan};
use elzevir_app::patrons::{Patron, PatronRow, ReadingHistory};
use elzevir_app::staff_preferences::OpeningView;
use elzevir_domain::catalog::{ItemId, Money};
use elzevir_domain::patron::is_expired;
use elzevir_web_templates::{
    ExtraValueLine, GuarantorRow, I18n, LoanLine, PatronHeader, PatronLine, StatusChip,
};
use jiff::Zoned;
use jiff::civil::Date;

use crate::circulation::{Reveal, due_text, money};
use crate::patrons::{full_name, shown};
use crate::session::ActiveSession;
use crate::staff::{cookie, set_cookie};
use crate::staff_bar::query_value;

/// The screens that remember their zoom, each in its own cookie.
#[derive(Debug, Clone, Copy)]
pub(crate) enum ZoomScreen {
    /// The patron's record, which opens full.
    PatronRecord,
    /// The patron search, which opens compact.
    PatronList,
    /// The catalog listing, which opens compact (interface §24.5).
    Catalog,
}

impl ZoomScreen {
    const ALL: [Self; 3] = [Self::PatronRecord, Self::PatronList, Self::Catalog];

    const fn cookie(self) -> &'static str {
        match self {
            Self::PatronRecord => "elzevir_zoom_patron",
            Self::PatronList => "elzevir_zoom_patrons",
            Self::Catalog => "elzevir_zoom_catalog",
        }
    }

    const fn default(self) -> &'static str {
        match self {
            Self::PatronRecord => "full",
            Self::PatronList | Self::Catalog => "compact",
        }
    }
}

/// The zoom `screen` opens in: what this browser chose last, else the view the account
/// prefers (docs/specs/interface/account-preferences.md, items 11 and 12), else the
/// screen's own.
pub(crate) fn zoom(
    headers: &HeaderMap,
    session: &ActiveSession,
    screen: ZoomScreen,
) -> &'static str {
    match cookie(headers, screen.cookie()).as_deref() {
        Some("full") => "full",
        Some("compact") => "compact",
        _ => session
            .preferences
            .opening_view
            .map_or(screen.default(), OpeningView::as_str),
    }
}

/// Makes the browser forget the zoom of every screen, so that the account's preference
/// counts again.
pub(crate) fn forget_zooms(response: &mut Response) {
    for screen in ZoomScreen::ALL {
        set_cookie(
            response,
            &format!(
                "{}=; Path=/equipe; SameSite=Lax; Max-Age=0",
                screen.cookie()
            ),
        );
    }
}

/// Up to two initials: the first name's and the surname's last word's.
fn initials(surname: &str, first_name: Option<&str>) -> String {
    let first_letter = |word: &str| word.chars().next().into_iter().flat_map(char::to_uppercase);
    let words = surname.split_whitespace();
    let last = words.clone().next_back().unwrap_or_default();
    match first_name.and_then(|name| name.split_whitespace().next()) {
        Some(first) => first_letter(first).chain(first_letter(last)).collect(),
        None => words.take(2).flat_map(first_letter).collect(),
    }
}

/// How the patron stands: overdue loans, what they owe and an expired enrolment, or a
/// single "in good standing". Restrictions keep their own line with the lift button.
fn status(t: &I18n, overdue: usize, owed: Money, expired: bool) -> Vec<StatusChip> {
    let mut chips = Vec::new();
    if overdue > 0 {
        chips.push(StatusChip {
            tone: "late",
            icon: "circ-alert",
            text: t.get_numbers(
                "patron-status-overdue",
                &[("count", u64::try_from(overdue).unwrap_or(u64::MAX))],
            ),
        });
    }
    if owed.0 > 0 {
        chips.push(StatusChip {
            tone: "soon",
            icon: "circ-owed",
            text: t.get_with("patron-status-owes", "amount", &money(t, owed)),
        });
    }
    if expired {
        chips.push(StatusChip {
            tone: "late",
            icon: "circ-clock",
            text: t.get("patron-status-expired"),
        });
    }
    if chips.is_empty() {
        chips.push(StatusChip {
            tone: "ok",
            icon: "circ-ok",
            text: t.get("patron-status-clear"),
        });
    }
    chips
}

/// Rows with a value only.
fn present<const N: usize>(
    rows: [(&'static str, Option<String>); N],
) -> Vec<(&'static str, String)> {
    rows.into_iter()
        .filter_map(|(label, value)| value.map(|value| (label, value)))
        .collect()
}

/// The patron's card: name, marks and the three columns of the full view.
pub(crate) fn header(
    t: &I18n,
    patron: &Patron,
    loans: &[PatronLoan],
    now: &Zoned,
    (owed, today): (Money, Date),
    (reveal, hides_contacts): (Reveal, bool),
) -> PatronHeader {
    let fields = &patron.fields;
    let hidden = hides_contacts && reveal != Reveal::Contacts;
    let contact = |value: &Option<String>| value.clone().filter(|_| !hidden);
    let reveal_cpf = reveal == Reveal::Cpf;
    let expired = fields.expires.is_some_and(|day| is_expired(day, today));
    let overdue = loans
        .iter()
        .filter(|loan| loan.urgency(now) == LoanUrgency::Overdue)
        .count();
    let display_name = match fields.called() {
        Some(first) => format!("{first} {}", fields.surname),
        None => fields.surname.clone(),
    };
    PatronHeader {
        initials: initials(&fields.surname, fields.called()),
        display_name,
        cardnumber: fields.cardnumber.clone(),
        category: patron.category_name.clone(),
        branch: patron.branch_name.clone(),
        expires: fields.expires.map(|day| shown(t, day)),
        status: status(t, overdue, owed, expired),
        contact: present([
            ("patron-email", contact(&fields.email)),
            ("patron-second-email", contact(&fields.second_email)),
            ("patron-phone", contact(&fields.phone)),
            ("patron-address", contact(&fields.address)),
            (
                "patron-date-of-birth",
                fields.date_of_birth.map(|day| shown(t, day)),
            ),
        ]),
        usage: present([
            ("patron-enrolled", Some(shown(t, fields.enrolled))),
            ("patron-expires", fields.expires.map(|day| shown(t, day))),
            (
                "patron-last-active",
                patron.last_active.map(|day| shown(t, day)),
            ),
            (
                "patron-reading-history",
                Some(t.get(match fields.reading_history {
                    ReadingHistory::Kept => "patron-history-kept",
                    ReadingHistory::NotKept => "patron-history-not-kept",
                })),
            ),
        ]),
        contacts_hidden: hidden,
        cpf_hidden: fields.cpf.is_some() && !reveal_cpf,
        identity: present([
            ("patron-cardnumber", Some(fields.cardnumber.clone())),
            // Only when the page calls the person by another name (patrons.md, item 70).
            (
                "patron-first-name",
                fields
                    .preferred_name
                    .as_ref()
                    .and(fields.first_name.clone()),
            ),
            (
                "patron-cpf",
                fields.cpf.as_ref().map(|cpf| {
                    if reveal_cpf {
                        cpf.formatted()
                    } else {
                        cpf.masked()
                    }
                }),
            ),
            ("patron-external-id", fields.external_id.clone()),
            ("patron-staff-note", fields.staff_note.clone()),
        ]),
        extra: patron
            .extra_lines
            .iter()
            .map(|line| ExtraValueLine {
                name: line.name.clone(),
                value: if line.covered {
                    t.get("patron-extra-covered")
                } else {
                    line.value.clone()
                },
                other_category: line.other_category.clone(),
            })
            .collect(),
        extra_of_other_category: patron
            .extra_lines
            .iter()
            .filter(|line| line.other_category.is_some())
            .map(|line| &line.name)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .fold(0, |fields, _| fields + 1),
        guarantors: family(&patron.guarantors.guarantors),
        guarantees: family(&patron.guarantors.guarantees),
        guarantor_missing: patron.guarantors.missing,
        may_have_dependents: patron.guarantors.may_have_dependents,
    }
}

/// The links as the page shows them, each patron with their page.
fn family(lines: &[elzevir_app::guarantors::GuarantorLine]) -> Vec<GuarantorRow> {
    lines
        .iter()
        .map(|line| GuarantorRow {
            link: line.patron.map(|id| format!("/equipe/leitores/{}", id.0)),
            name: line.name.clone(),
            relationship: line.relationship.clone(),
        })
        .collect()
}

/// One patron of the search: a line in the compact view, a card in the full one. Nothing
/// personal beyond the name and card number, and no titles (interface §24.6).
pub(crate) fn patron_line(
    t: &I18n,
    row: PatronRow,
    now: &Zoned,
    shows_first_name: bool,
) -> PatronLine {
    let overdue = row
        .loans_due
        .iter()
        .filter(|due| LoanUrgency::of(due, now) == LoanUrgency::Overdue)
        .count();
    let expired = is_expired(row.expires, now.date());
    let count = |key: &str, count: u64| t.get_numbers(key, &[("count", count)]);
    let loans = row.loans_due.len();
    PatronLine {
        id: row.id.0,
        initials: initials(&row.surname, row.first_name.as_deref()),
        name: full_name(&row.surname, row.first_name.as_deref()),
        registered_name: row
            .other_first_name
            .filter(|_| shows_first_name)
            .map(|name| t.get_texts("patron-registered-name", &[("name", &name)])),
        status: status(t, overdue, row.owed, expired),
        loans,
        loans_text: count(
            "patron-list-loans",
            u64::try_from(loans).unwrap_or(u64::MAX),
        ),
        next_due: row.loans_due.iter().min().map(|due| due_text(t, due)),
        holds: row.holds,
        holds_text: count("patron-list-holds", u64::from(row.holds)),
        waiting: (row.holds_waiting > 0)
            .then(|| count("patron-list-waiting", u64::from(row.holds_waiting))),
        owed: if row.owed.0 > 0 {
            money(t, row.owed)
        } else {
            "—".to_owned()
        },
        enrolled: shown(t, row.enrolled),
        history_key: match row.reading_history {
            ReadingHistory::Kept => "patron-history-kept",
            ReadingHistory::NotKept => "patron-history-not-kept",
        },
        cardnumber: row.cardnumber,
        category: row.category_name,
        branch: row.branch_name,
        expires: shown(t, row.expires),
    }
}

/// How many renewals a loan has left and, while it is too soon, from when it renews: the
/// same words on the patron record and on the OPAC
/// (docs/specs/circulation/renewal.md, item 20).
pub(crate) fn renewals_left(t: &I18n, loan: &PatronLoan, now: &Zoned) -> String {
    let left = t.get_numbers(
        "opac-renewals-left",
        &[("count", u64::from(loan.renewals_left))],
    );
    let left = match loan.renewal_fee {
        Some(fee) => format!(
            "{left}, {}",
            t.get_with("loan-renewal-fee", "amount", &money(t, fee))
        ),
        None => left,
    };
    match loan.opens_for_renewal(now) {
        Some(from) => format!(
            "{left}, {}",
            t.get_with("loan-renews-from", "date", &due_text(t, from))
        ),
        None => left,
    }
}

/// The loan cards; `marks` has the barcode this answer has just lent and the
/// Items other patrons wait for.
pub(crate) fn loan_lines(
    t: &I18n,
    loans: &[PatronLoan],
    now: &Zoned,
    marks: (Option<&str>, &[ItemId]),
) -> Vec<LoanLine> {
    let line = |loan| loan_line(t, loan, now, marks);
    loans.iter().map(line).collect()
}

/// One loan card.
fn loan_line(
    t: &I18n,
    loan: &PatronLoan,
    now: &Zoned,
    (lent, held): (Option<&str>, &[ItemId]),
) -> LoanLine {
    let date = due_text(t, &loan.due);
    let today = now.with_time_zone(loan.due.time_zone().clone()).date();
    let days = (loan.due.date() - today).get_days();
    let (urgency, key) = match loan.urgency(now) {
        LoanUrgency::Overdue => ("late", "loan-due-late"),
        LoanUrgency::DueSoon if days == 0 => ("soon", "loan-due-today"),
        LoanUrgency::DueSoon if days == 1 => ("soon", "loan-due-tomorrow"),
        LoanUrgency::DueSoon => ("soon", "loan-due-soon"),
        LoanUrgency::OnTime => ("ok", "loan-due-ok"),
    };
    LoanLine {
        barcode: loan.barcode.clone(),
        title: loan.title.clone(),
        item: loan.item.0,
        catalog_url: format!("/equipe/acervo?q={}", query_value(&loan.barcode)),
        due: t.get_with(key, "date", &date),
        urgency,
        place: match &loan.call_number {
            Some(call_number) => format!("{call_number} · {}", loan.branch_name),
            None => loan.branch_name.clone(),
        },
        renewals: (loan.renewals > 0)
            .then(|| t.get_numbers("loans-renewals", &[("count", u64::from(loan.renewals))])),
        // An on-site loan is never renewed (renewal.md, item 2).
        renewals_left: if loan.on_site {
            t.get("loan-on-site")
        } else {
            renewals_left(t, loan, now)
        },
        recalled: loan
            .recalled_from
            .as_ref()
            .map(|before| t.get_with("loan-recalled", "date", &due_text(t, before))),
        auto_renewal: loan
            .auto_renewal
            .map(|scheduled| crate::print_notices::scheduled_text(t, scheduled)),
        late_days: (urgency == "late" && days < 0).then(|| {
            t.get_numbers(
                "loan-late-days",
                &[("count", u64::from(days.unsigned_abs()))],
            )
        }),
        held: held.contains(&loan.item),
        on_site: loan.on_site,
        new: lent == Some(loan.barcode.as_str()),
        claimed: false,
        offline: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_take_the_first_name_and_the_last_surname() {
        assert_eq!(initials("Duarte Lopes", Some("Marina Clara")), "ML");
        assert_eq!(initials("da Costa", Some("ana")), "AC");
        assert_eq!(initials("Biblioteca Municipal", None), "BM");
        assert_eq!(initials("Silva", None), "S");
        assert_eq!(initials("", None), "");
    }
}
