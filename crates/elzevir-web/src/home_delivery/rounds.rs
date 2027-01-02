// SPDX-License-Identifier: GPL-3.0-or-later
//! The visits of everybody, and who somebody has to think of
//! (docs/specs/circulation/home-delivery.md, item 13).

use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use elzevir_app::home_delivery::{MAX_DAYS, Period, VisitLine, Waiting};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    BarBranch, HomeDeliveryPage, HomeVisitRow, HomeWaitingRow, I18n, Notice,
};
use jiff::ToSpan as _;
use jiff::civil::Date;
use serde::Deserialize;

use super::{PATH, address, failed, opened, with, words};
use crate::cash::{counted, notice};
use crate::circulation::refused;
use crate::patrons::{shown, today};
use crate::{AppState, render};

/// How many days after the first the list goes to at first.
const DAYS_AFTER: i32 = 6;

/// What is asked of the page.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Asked {
    de: String,
    ate: String,
    ajudante: String,
}

impl Asked {
    /// The days asked for; those of the start, with what to say, when they cannot be used.
    fn days(&self, t: &I18n, today: Date) -> ((Date, Date), Option<Notice>) {
        let start = (today, today.saturating_add(DAYS_AFTER.days()));
        let read = |typed: &str| match typed.trim() {
            "" => Some(None),
            typed => typed.parse::<Date>().ok().map(Some),
        };
        let bad = || {
            let most = MAX_DAYS.to_string();
            let said = refused(t.get_with("at-home-refused-days", "most", &most));
            (start, Some(said))
        };
        let (Some(from), Some(to)) = (read(&self.de), read(&self.ate)) else {
            return bad();
        };
        let from = from.unwrap_or(today);
        let to = to.unwrap_or_else(|| from.saturating_add(DAYS_AFTER.days()));
        let long = from.saturating_add(MAX_DAYS.days()) < to;
        if to < from || long {
            return bad();
        }
        ((from, to), None)
    }
}

/// `GET /equipe/circulacao/entrega-em-casa`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, port) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let (actor, day) = (session.identity.id, today(&state));
    let ((from, to), wrong) = asked.days(t, day);
    let notice = wrong.or_else(|| notice(&state, &headers, &session, PATH));
    let helper = asked.ajudante.trim().parse().ok().map(PatronId);
    let period = Period { from, to, helper };
    let read = with(&port, move |port| {
        Ok((port.rounds(actor, period, day)?, port.helpers(actor, day)?))
    });
    let (rounds, helpers) = match read.await {
        Ok(read) => read,
        Err(error) => return failed(&error),
    };
    render(&HomeDeliveryPage {
        t,
        notice,
        from: from.to_string(),
        to: to.to_string(),
        helpers: (helpers.into_iter())
            .map(|one| BarBranch {
                id: one.person.patron.0,
                selected: Some(one.person.patron) == helper,
                name: one.person.name,
            })
            .collect(),
        total: counted(t, "at-home-visit-count", rounds.visits.len()),
        visits: (rounds.visits.into_iter())
            .map(|line| visit(t, line))
            .collect(),
        waiting: (rounds.waiting.into_iter())
            .map(|one| waiting(t, one))
            .collect(),
    })
}

fn visit(t: &I18n, line: VisitLine) -> HomeVisitRow {
    HomeVisitRow {
        href: address(line.person.patron),
        when: words::when(t, line.visit.day, line.visit.part),
        name: line.person.name,
        reach: line.address.into_iter().chain(line.phones).collect(),
        note: line.note,
        chooser: words::person(t, line.visit.chooser.as_ref()),
        deliverer: words::person(t, line.visit.deliverer.as_ref()),
    }
}

fn waiting(t: &I18n, one: Waiting) -> HomeWaitingRow {
    let until = shown(t, one.until);
    let mut why = Vec::new();
    if one.to_ask {
        why.push(t.get_with("at-home-waiting-to-ask", "day", &until));
    } else if one.ending {
        why.push(t.get_with("at-home-waiting-ending", "day", &until));
    }
    if let Some(next) = one.no_visit {
        why.push(t.get_with("at-home-waiting-no-visit", "day", &shown(t, next)));
    }
    if one.expired {
        why.push(t.get("at-home-waiting-expired"));
    }
    HomeWaitingRow {
        href: address(one.person.patron),
        name: one.person.name,
        why,
    }
}
