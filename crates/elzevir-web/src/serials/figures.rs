// SPDX-License-Identifier: GPL-3.0-or-later
//! The way from a number of a subscription's page to its rows, as a report
//! (docs/specs/serials/subscriptions.md, item 24.10). Which rows they are is
//! [`elzevir_app::subscription_figures`]'s.

use elzevir_app::subscription_figures::{Figure, opens, report};
use elzevir_app::subscriptions::Subscription;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::FigureRows;

use crate::AppState;
use crate::session::ActiveSession;

/// The longest name of a report, as the library of reports takes it.
const MAX_NAME: usize = 100;

/// What a staff member opens from the numbers of a subscription.
pub(crate) struct Opened<'a> {
    session: &'a ActiveSession,
    subscription: &'a Subscription,
    title: &'a str,
    branches: Vec<BranchId>,
}

impl<'a> Opened<'a> {
    /// Without the reports, or when what they read of the branches cannot be known, no number
    /// opens, and the page still says it.
    pub(super) async fn read(
        state: &AppState,
        session: &'a ActiveSession,
        subscription: &'a Subscription,
        title: &'a str,
    ) -> Self {
        let operator = session.identity.id;
        let branches = match state.reports.clone() {
            None => Vec::new(),
            Some(reader) => {
                tokio::task::spawn_blocking(move || reader.granted_branches(operator))
                    .await
                    .map_or_else(|_| Vec::new(), Result::unwrap_or_default)
            }
        };
        Self {
            session,
            subscription,
            title,
            branches,
        }
    }

    /// The rows of `figure`, called `label` on the page, for who reads every one of them.
    pub(crate) fn rows(&self, figure: Figure, label: &str) -> Option<FigureRows> {
        let may = &self.session.identity.permissions;
        opens(figure, self.subscription.draft.branch, may, &self.branches).then(|| {
            let about = format!("{}: {label}", self.title);
            FigureRows {
                name: about.chars().take(MAX_NAME).collect(),
                definition: report(figure, self.subscription.id).to_string(),
                about,
            }
        })
    }
}
