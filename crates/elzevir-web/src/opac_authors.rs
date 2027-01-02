// SPDX-License-Identifier: GPL-3.0-or-later
//! What the record in the OPAC tells of its authors besides their names
//! (docs/specs/catalog/authorities.md, items 86 to 88).

use elzevir_app::author_facts::{Fact, FactKind};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{AuthorBlock, AuthorFactLine, I18n};

use crate::AppState;

/// The authors of `instance` the library tells something of. None when they cannot be read:
/// the page is about the record.
pub(crate) fn of(state: &AppState, instance: InstanceId) -> Vec<AuthorBlock> {
    let t = &state.inner.i18n;
    let shown = t.portal().author_information;
    if shown.is_empty() {
        return Vec::new();
    }
    let known = state.inner.staff_ports.authorities.author_facts(instance);
    known
        .unwrap_or_default()
        .into_iter()
        .filter_map(|author| {
            let facts = marked(t, &author.facts);
            (!facts.is_empty()).then(|| AuthorBlock {
                url: crate::opac_authority::address(LinkedAuthority::Agent(author.agent)),
                heading: author.heading,
                facts,
            })
        })
        .collect()
}

/// Those of `known` whose kind the library marked, one line for each kind.
pub(crate) fn marked(t: &I18n, known: &[Fact]) -> Vec<AuthorFactLine> {
    let shown = t.portal().author_information;
    let line = |kind: &FactKind| {
        let facts = known.iter().filter(|fact| fact.kind == *kind);
        let values: Vec<_> = facts.map(|fact| value(t, fact)).collect();
        (!values.is_empty()).then(|| AuthorFactLine {
            label_key: format!("author-fact-{}", kind.name().replace('_', "-")),
            values,
        })
    };
    let kinds = FactKind::ALL.iter().filter(|kind| shown.has(**kind));
    kinds.filter_map(line).collect()
}

/// A fact in words, with the years it held, and the address it leads to.
fn value(t: &I18n, fact: &Fact) -> (String, Option<String>) {
    if fact.kind == FactKind::Identifiers {
        let named = crate::authorities::dataset(&fact.text).map(|dataset| {
            let number = fact.text.trim_end_matches('/').rsplit('/').next();
            format!("{dataset} {}", number.unwrap_or_default())
        });
        let text = named.unwrap_or_else(|| fact.text.clone());
        return (text, fact.address.clone());
    }
    let period = match (&fact.since, &fact.until) {
        (Some(since), Some(until)) => {
            Some(t.get_texts("author-fact-period", &[("since", since), ("until", until)]))
        }
        (Some(since), None) => Some(t.get_with("author-fact-since", "since", since)),
        (None, Some(until)) => Some(t.get_with("author-fact-until", "until", until)),
        (None, None) => None,
    };
    let text = match period {
        Some(period) => format!("{} ({period})", fact.text),
        None => fact.text.clone(),
    };
    let address = match fact.kind {
        // Only what has the form of an address opens the mail program.
        FactKind::Email if fact.text.contains('@') && !fact.text.contains(['?', '&', ' ']) => {
            Some(format!("mailto:{}", fact.text))
        }
        _ => fact.address.clone(),
    };
    (text, address)
}
