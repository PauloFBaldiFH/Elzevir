// SPDX-License-Identifier: GPL-3.0-or-later
//! The titles before and after the one of a subscription, and the title that continued a
//! closed one (docs/specs/catalog/linking-entries.md, item 21).

use elzevir_app::host_view::ShownHost;
use elzevir_app::linking::{ChainTitle, Side};
use elzevir_app::subscriptions::Subscription;
use elzevir_web_templates::SuccessorView;

use super::subscriptions::{LIST, sees_subscriptions};
use crate::host_parts::family;
use crate::session::ActiveSession;
use crate::{AppState, link_lines};

/// What the page says of the titles before and after the subscription's own.
#[derive(Default)]
pub(super) struct Titles {
    pub(super) successor: Option<SuccessorView>,
    pub(super) history: String,
}

/// The titles of the serial of `subscription`; none when they cannot be read, so the page
/// still draws.
pub(super) async fn read(
    state: &AppState,
    session: &ActiveSession,
    subscription: &Subscription,
) -> Titles {
    let state = state.clone();
    let (instance, closed) = (subscription.draft.instance, subscription.closed);
    let opens = sees_subscriptions(&state, session);
    tokio::task::spawn_blocking(move || {
        let chain = link_lines::titles(&state, instance);
        Titles {
            successor: closed.then(|| successor(&state, &chain, opens)).flatten(),
            history: link_lines::title_history(&state.inner.i18n, chain, link_lines::Reader::Staff),
        }
    })
    .await
    .unwrap_or_default()
}

/// The first later title with an open subscription, else the first later title.
fn successor(state: &AppState, chain: &[ChainTitle], opens: bool) -> Option<SuccessorView> {
    let later: Vec<&ShownHost> = chain
        .iter()
        .filter(|step| step.side == Some(Side::Later))
        .map(|step| &step.other)
        .collect();
    let with_open = later.iter().find_map(|other| {
        let ShownHost::Linked(linked) = other else {
            return None;
        };
        let open = state
            .subscriptions
            .as_ref()?
            .subscriptions_of(linked.instance)
            .ok()?
            .into_iter()
            .find(|subscription| !subscription.closed)?;
        Some((*other, Some(open.id)))
    });
    let (other, open) = with_open.or_else(|| later.first().map(|other| (*other, None)))?;
    let (title, href) = match other {
        ShownHost::Linked(linked) => (linked.title.clone(), Some(family(linked))),
        ShownHost::Described(described) => (
            described
                .title
                .clone()
                .unwrap_or_else(|| described.numbers.join(", ")),
            None,
        ),
    };
    let subscription = open.filter(|_| opens).map(|id| {
        let number = u64::try_from(id.0).unwrap_or(0);
        (
            format!("{LIST}/{}", id.0),
            state
                .inner
                .i18n
                .get_numbers("instance-subscriptions-heading", &[("number", number)]),
        )
    });
    Some(SuccessorView {
        title,
        href,
        subscription,
    })
}
