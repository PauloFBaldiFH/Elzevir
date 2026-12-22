// SPDX-License-Identifier: GPL-3.0-or-later
//! The return date a check-in desk is working with (docs/specs/circulation/check-in.md,
//! items 22 to 27): now, the return box's day, or a date the operator gave. The choice is
//! only in the page's form, so it ends when the operator leaves the screen; a choice made
//! on another day is refused, so it also ends at midnight. The desk and the header's
//! Check-in scope read it the same way.

use std::sync::Arc;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use elzevir_app::loans::{CheckedIn, CheckinRefusal, LoanDesk, ReturnDate};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::checkin::LoanOutcome;
use elzevir_web_templates::{I18n, Notice, ReturnMode, ReturnWhen};
use jiff::Zoned;
use jiff::civil::{Date, DateTime, Time};
use serde::de::DeserializeOwned;

use crate::circulation::{ok, refused};
use crate::patrons::shown;

/// The form's field for the mode.
pub(crate) const MODE: &str = "devolvido";
/// The form's field for the date given.
pub(crate) const DATE: &str = "devolvido_data";
/// The form's field for the time given, which may stay empty.
pub(crate) const TIME: &str = "devolvido_hora";
/// The form's field for the day the page was drawn on, when the mode was chosen.
pub(crate) const DAY: &str = "devolvido_dia";

/// What the form of a check-in says about the return date.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ReturnChoice {
    mode: String,
    date: String,
    time: String,
    day: String,
}

/// What a choice asks of the check-in.
#[derive(Debug, PartialEq, Eq)]
enum Asked {
    Now,
    ReturnBox,
    On(DateTime),
}

/// Why a choice cannot be used, so the reading is refused and nothing is written.
#[derive(Debug, PartialEq, Eq)]
enum Unusable {
    /// It was made on another day.
    Ended,
    /// The mode asks for a date and none, or no real one, was given.
    NoDate,
    /// The form names a mode that does not exist.
    Unknown,
}

/// The reading's return date, or the notice that refuses it and whether the mode ended.
pub(crate) enum Resolved {
    Use(Option<ReturnDate>),
    Refuse { notice: Notice, ended: bool },
}

/// A form with a return date choice in it: its own fields as `T`, and the choice; `None`
/// when the form is not a `T`.
pub(crate) fn posted<T: DeserializeOwned>(body: &[u8]) -> Option<(T, ReturnChoice)> {
    let form = serde_urlencoded::from_bytes(body).ok()?;
    let pairs: Vec<(String, String)> = serde_urlencoded::from_bytes(body).ok()?;
    Some((form, ReturnChoice::of(&pairs)))
}

impl ReturnChoice {
    /// The choice among the fields of a form or of the header's address.
    pub(crate) fn of(pairs: &[(String, String)]) -> Self {
        let field = |name: &str| {
            pairs
                .iter()
                .rev()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.trim().to_owned())
                .unwrap_or_default()
        };
        Self {
            mode: field(MODE),
            date: field(DATE),
            time: field(TIME),
            day: field(DAY),
        }
    }

    /// Whether `field` belongs to the choice and to nothing else in a form.
    pub(crate) fn owns(field: &str) -> bool {
        [MODE, DATE, TIME, DAY].contains(&field)
    }

    /// The fields, for a form that goes on with the same choice.
    pub(crate) fn carried(&self) -> Vec<(&'static str, String)> {
        [
            (MODE, &self.mode),
            (DATE, &self.date),
            (TIME, &self.time),
            (DAY, &self.day),
        ]
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .map(|(name, value)| (name, value.clone()))
        .collect()
    }

    fn asked(&self, now: &Zoned) -> Result<Asked, Unusable> {
        let mode = match ReturnMode::from_key(&self.mode) {
            Some(ReturnMode::Now) => return Ok(Asked::Now),
            None if self.mode.is_empty() => return Ok(Asked::Now),
            None => return Err(Unusable::Unknown),
            Some(mode) => mode,
        };
        let today = now.date();
        if self.day.parse::<Date>().ok() != Some(today) {
            return Err(Unusable::Ended);
        }
        if mode == ReturnMode::ReturnBox {
            return Ok(Asked::ReturnBox);
        }
        let date: Date = self.date.parse().map_err(|_| Unusable::NoDate)?;
        if self.time.is_empty() {
            // Without a time, today is now and a past day counts whole: a loan due that day,
            // or made that day, is not later than its own return.
            return Ok(if date == today {
                Asked::Now
            } else {
                Asked::On(date.at(23, 59, 0, 0))
            });
        }
        let time: Time = self.time.parse().map_err(|_| Unusable::NoDate)?;
        Ok(Asked::On(date.to_datetime(time)))
    }

    /// The return date for a reading at `desk` at `now`.
    ///
    /// # Errors
    ///
    /// The answer to send when the form is not one of ours or storage fails.
    pub(crate) async fn resolve(
        &self,
        t: &I18n,
        loans: &Arc<dyn LoanDesk>,
        desk: BranchId,
        now: &Zoned,
        barcode: &str,
    ) -> Result<Resolved, Response> {
        let refuse = |key: &str, ended| Resolved::Refuse {
            notice: refused(t.get_with(key, "barcode", barcode)),
            ended,
        };
        Ok(match self.asked(now) {
            Ok(Asked::Now) => Resolved::Use(None),
            Ok(Asked::On(at)) => match at.to_zoned(now.time_zone().clone()) {
                Ok(at) => Resolved::Use(Some(ReturnDate::Given(at))),
                Err(_) => refuse("return-when-no-date", false),
            },
            Ok(Asked::ReturnBox) => match box_date(loans, desk, now).await? {
                Some(at) => Resolved::Use(Some(ReturnDate::ReturnBox(at))),
                None => refuse("return-when-no-open-day", false),
            },
            Err(Unusable::Ended) => refuse("return-when-ended", true),
            Err(Unusable::NoDate) => refuse("return-when-no-date", false),
            Err(Unusable::Unknown) => return Err(StatusCode::BAD_REQUEST.into_response()),
        })
    }

    /// The control as a page drawn at `now` shows it, with this choice in it while it still
    /// holds.
    pub(crate) fn shown(&self, t: &I18n, now: &Zoned, box_date: Option<&Zoned>) -> ReturnWhen {
        let box_date = box_date.map(|at| shown(t, at.date()));
        let mode = match self.asked(now) {
            Ok(Asked::On(_)) => ReturnMode::Given,
            Ok(Asked::ReturnBox) if box_date.is_some() => ReturnMode::ReturnBox,
            // The date field stays open for who chose the mode and gave no date yet, or
            // gave today's.
            Ok(Asked::Now) | Err(Unusable::NoDate)
                if ReturnMode::from_key(&self.mode) == Some(ReturnMode::Given) =>
            {
                ReturnMode::Given
            }
            _ => ReturnMode::Now,
        };
        let given = mode == ReturnMode::Given;
        ReturnWhen {
            mode,
            box_date,
            today: now.date().to_string(),
            date: self
                .date
                .clone()
                .parse::<Date>()
                .ok()
                .filter(|_| given)
                .map(|date| date.to_string())
                .unwrap_or_default(),
            time: self
                .time
                .clone()
                .parse::<Time>()
                .ok()
                .filter(|_| given)
                .map(|time| time.strftime("%H:%M").to_string())
                .unwrap_or_default(),
        }
    }
}

/// The return box's date at `desk` at `now`; `None` when its calendar has no open day
/// behind it.
///
/// # Errors
///
/// The answer to send when storage fails.
pub(crate) async fn box_date(
    loans: &Arc<dyn LoanDesk>,
    desk: BranchId,
    now: &Zoned,
) -> Result<Option<Zoned>, Response> {
    let (loans, now) = (Arc::clone(loans), now.clone());
    match tokio::task::spawn_blocking(move || loans.return_box(desk, &now)).await {
        Ok(Ok(date)) => Ok(date),
        _ => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// A moment as a result line says it: the day, with the time unless it is the day's end.
pub(crate) fn moment(t: &I18n, at: DateTime) -> String {
    let day = shown(t, at.date());
    if (at.hour(), at.minute()) == (23, 59) {
        day
    } else {
        format!("{day} {}", at.strftime("%H:%M"))
    }
}

/// The first line of a check-in whose loan ended on another date than the reading's: both
/// dates (item 25). `None` when they are the same.
pub(crate) fn returned_line(
    t: &I18n,
    barcode: &str,
    done: &CheckedIn,
    asked: Option<&ReturnDate>,
    now: &Zoned,
) -> Option<Notice> {
    if let Some(returned) = done.returned {
        return Some(ok(t.get_texts(
            "checkin-done-dated",
            &[
                ("barcode", barcode),
                ("date", &moment(t, returned)),
                ("read", &shown(t, now.date())),
            ],
        )));
    }
    // The box's date did not count, because the loan is newer than it.
    let ended = matches!(done.loan, LoanOutcome::Ended { .. });
    matches!(asked, Some(ReturnDate::ReturnBox(_)) if ended)
        .then(|| ok(t.get_with("checkin-done-lent-after-box", "barcode", barcode)))
}

/// The refusal of a return date, with the date given or the day of the checkout;
/// `None` for any other refusal.
pub(crate) fn refused_date(t: &I18n, refusal: &CheckinRefusal) -> Option<Notice> {
    let (key, date) = match refusal {
        CheckinRefusal::ReturnedInFuture(given) => ("return-when-in-future", moment(t, *given)),
        CheckinRefusal::ReturnedBeforeCheckout(lent) => {
            ("return-when-before-checkout", shown(t, *lent))
        }
        _ => return None,
    };
    Some(refused(t.get_with(key, "date", &date)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Zoned {
        "2026-12-21T10:00:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap()
    }

    fn choice(mode: &str, date: &str, time: &str, day: &str) -> ReturnChoice {
        ReturnChoice {
            mode: mode.to_owned(),
            date: date.to_owned(),
            time: time.to_owned(),
            day: day.to_owned(),
        }
    }

    #[test]
    fn a_choice_holds_for_the_day_it_was_made() {
        let today = "2026-12-21";
        let asked = |mode, date, time, day| choice(mode, date, time, day).asked(&now());
        assert_eq!(asked("", "", "", ""), Ok(Asked::Now));
        assert_eq!(asked("agora", "2026-12-18", "", ""), Ok(Asked::Now));
        assert_eq!(asked("caixa", "", "", today), Ok(Asked::ReturnBox));
        assert_eq!(asked("caixa", "", "", "2026-12-20"), Err(Unusable::Ended));
        assert_eq!(asked("caixa", "", "", ""), Err(Unusable::Ended));
        assert_eq!(asked("outro", "", "", today), Err(Unusable::Unknown));
        let on = |at: &str| Ok(Asked::On(at.parse().unwrap()));
        assert_eq!(
            asked("data", "2026-12-18", "", today),
            on("2026-12-18T23:59:00")
        );
        assert_eq!(
            asked("data", "2026-12-18", "14:30", today),
            on("2026-12-18T14:30:00")
        );
        assert_eq!(asked("data", today, "", today), Ok(Asked::Now));
        assert_eq!(asked("data", "", "", today), Err(Unusable::NoDate));
        assert_eq!(
            asked("data", "2026-02-30", "", today),
            Err(Unusable::NoDate)
        );
        assert_eq!(
            asked("data", "2026-12-18", "25:00", today),
            Err(Unusable::NoDate)
        );
    }

    #[test]
    fn the_control_forgets_a_mode_that_ended_and_keeps_one_that_holds() {
        let t = I18n::portuguese().unwrap();
        let box_date: Zoned = "2026-12-19T10:00:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap();
        let shown = |choice: ReturnChoice| choice.shown(&t, &now(), Some(&box_date));
        let held = shown(choice("caixa", "", "", "2026-12-21"));
        assert_eq!(held.mode, ReturnMode::ReturnBox);
        assert_eq!(held.box_date.as_deref(), Some("19/12/2026"));
        assert_eq!(held.today, "2026-12-21");
        let ended = shown(choice("data", "2026-12-18", "", "2026-12-20"));
        assert_eq!((ended.mode, ended.date.as_str()), (ReturnMode::Now, ""));
        let given = shown(choice("data", "2026-12-18", "14:30", "2026-12-21"));
        assert_eq!(given.mode, ReturnMode::Given);
        assert_eq!(
            (given.date.as_str(), given.time.as_str()),
            ("2026-12-18", "14:30")
        );
        // No open day: the mode cannot be on.
        let none = choice("caixa", "", "", "2026-12-21").shown(&t, &now(), None);
        assert_eq!((none.mode, none.box_date), (ReturnMode::Now, None));
    }
}
