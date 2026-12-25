// SPDX-License-Identifier: GPL-3.0-or-later
//! The first zone of a subscription's page: its situation and what it says at a glance
//! (docs/specs/serials/subscriptions.md, item 24.5). The rules are
//! [`elzevir_app::subscription_panel`]'s; here they get their words and links.

use elzevir_app::serial_issues::Issue;
use elzevir_app::staff::Permission;
use elzevir_app::subscription_expiry::expiry_of;
use elzevir_app::subscription_figures::Figure;
use elzevir_app::subscription_panel::{Attention, panel};
use elzevir_web_templates::{SubscriptionFigure, SubscriptionPanel, SubscriptionSituation};
use jiff::civil::Date;

use super::claims::{claims_issues, vendor_url};
use super::figures::Opened;
use super::issues::receive_link;
use super::renewal::{renew_link, warning_text};
use super::subscription_page::{Read, end_text};
use super::subscriptions::{LIST, expected_issue};
use crate::AppState;
use crate::patrons::shown;
use crate::session::ActiveSession;

/// How a line stands out, as a class of the patron card's situation.
const WARN: &str = "tone-warn";
const REFUSED: &str = "tone-refused";
const PLAIN: &str = "tone-plain";

fn numbers(count: usize) -> [(&'static str, u64); 1] {
    [("count", u64::try_from(count).unwrap_or(u64::MAX))]
}

/// The panel of `found`, from `issues`, all of its issues, on `today`. The numbers `opened` lets
/// the staff member open lead to their rows.
pub(super) fn drawn(
    state: &AppState,
    session: &ActiveSession,
    found: &Read,
    issues: &[Issue],
    opened: &Opened<'_>,
    today: Date,
) -> SubscriptionPanel {
    let t = &state.inner.i18n;
    let subscription = &found.line.subscription;
    let expiry = found
        .frequency
        .as_ref()
        .and_then(|frequency| expiry_of(subscription, frequency.rule, issues));
    let panel = panel(subscription, issues, expiry, today);
    let claim_url = subscription
        .draft
        .vendor
        .filter(|_| claims_issues(state, session))
        .filter(|_| {
            panel
                .attention
                .iter()
                .any(|line| matches!(line, Attention::ToClaim { .. }))
        })
        .map(vendor_url);
    let situation = panel
        .attention
        .iter()
        .map(|line| situation(state, session, found, claim_url.as_deref(), *line))
        .collect();
    let figure = |key: &str, value: String, note: Option<String>| SubscriptionFigure {
        label: t.get(key),
        value,
        note,
        rows: None,
    };
    let counted = |key: &str, count: usize, of: Figure, note: Option<String>| {
        let figure = figure(key, count.to_string(), note);
        let rows = (count > 0)
            .then(|| opened.rows(of, &figure.label))
            .flatten();
        SubscriptionFigure { rows, ..figure }
    };
    let (expected, day) = subscription.expected.map_or_else(
        || (t.get("subscription-page-none-expected"), None),
        |issue| {
            let (number, day) =
                expected_issue(t, found.pattern.as_ref(), &subscription.draft, issue);
            (number, Some(day))
        },
    );
    SubscriptionPanel {
        situation,
        figures: vec![
            counted(
                "subscription-panel-came",
                panel.came,
                Figure::Came,
                panel
                    .latest
                    .map(|day| t.get_with("subscription-panel-latest", "date", &shown(t, day))),
            ),
            counted(
                "subscription-panel-absent",
                panel.absent,
                Figure::Absent,
                None,
            ),
            figure("subscription-page-expected", expected, day),
            figure("subscription-page-end", end_text(t, subscription), None),
        ],
        claim_url,
    }
}

/// The words and the action of one line of the situation.
fn situation(
    state: &AppState,
    session: &ActiveSession,
    found: &Read,
    claim_url: Option<&str>,
    line: Attention,
) -> SubscriptionSituation {
    let t = &state.inner.i18n;
    let subscription = &found.line.subscription;
    let (tone, text, more, action) = match line {
        Attention::Closed => (PLAIN, t.get("subscription-situation-closed"), None, None),
        Attention::ToClaim { issues } => (
            WARN,
            t.get_numbers("subscription-situation-to-claim", &numbers(issues)),
            found.vendor.as_ref().map(|stored| {
                t.get_with("subscription-situation-vendor", "name", &stored.vendor.name)
            }),
            claim_url.map(|url| (url.to_owned(), t.get("subscription-claim"))),
        ),
        Attention::NoVendor { issues } => (
            WARN,
            t.get("subscription-situation-no-vendor"),
            (issues > 0).then(|| t.get_numbers("subscription-situation-absent", &numbers(issues))),
            session
                .identity
                .can(Permission::EditSubscriptions)
                .then(|| {
                    (
                        format!("{LIST}/{}/editar", subscription.id.0),
                        t.get("subscription-situation-choose-vendor"),
                    )
                }),
        ),
        Attention::Ending { on, days, ended } => (
            if ended { REFUSED } else { WARN },
            warning_text(t, on, ended),
            days.map(|days| {
                let key = if ended {
                    "subscription-situation-days-past"
                } else {
                    "subscription-situation-days-left"
                };
                t.get_numbers(key, &[("count", u64::from(days.unsigned_abs()))])
            }),
            renew_link(session, subscription).map(|url| (url, t.get("subscription-renew"))),
        ),
        Attention::NothingExpected => (
            WARN,
            t.get("subscription-situation-nothing-expected"),
            None,
            receive_link(session, found, subscription.id).map(|url| (url, t.get("issue-receive"))),
        ),
    };
    SubscriptionSituation {
        tone,
        text,
        more,
        action,
    }
}
