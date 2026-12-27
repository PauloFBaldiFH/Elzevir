// SPDX-License-Identifier: GPL-3.0-or-later
//! The copies of an order line shared out among branches, on the line's form and on its
//! receipt (docs/specs/acquisitions/orders.md, item 18a; receiving.md, item 17a).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::response::Response;
use elzevir_app::catalog::CodeLists;
use elzevir_app::order_lines::StoredLine;
use elzevir_domain::acquisitions::distribution::BranchCopies;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{BasketFact, I18n, OrderLineShare, OrderLineShares};

use crate::AppState;
use crate::baskets::blocking;

/// What the name of each branch's field starts with; the branch's number follows.
const PREFIX: &str = "branch_copies_";

/// The field a refusal of the shares marks.
pub(crate) const FIELD: &str = "branch_copies";

/// Most branches a form may name.
const MAX_BRANCHES: usize = 1_000;

/// What staff typed for each branch.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct SharesTyped(BTreeMap<i64, String>);

impl SharesTyped {
    /// The fields as `shares` fill them.
    pub(crate) fn of(shares: &[BranchCopies]) -> Self {
        let typed = shares
            .iter()
            .map(|share| (share.branch.0, share.copies.to_string()));
        Self(typed.collect())
    }

    /// Takes the posted field `name`; `false` when it is not a branch's.
    pub(crate) fn read(&mut self, name: &str, value: &str) -> bool {
        let Some(branch) = name.strip_prefix(PREFIX) else {
            return false;
        };
        if let Ok(branch) = branch.parse()
            && self.0.len() < MAX_BRANCHES
        {
            self.0.insert(branch, value.trim().to_owned());
        }
        true
    }

    /// The copies of each branch, a branch left empty with none; `None` when the form had
    /// no such fields, which changes nothing; the field to mark when one is no number.
    pub(crate) fn shares(&self) -> Result<Option<Vec<BranchCopies>>, &'static str> {
        if self.0.is_empty() {
            return Ok(None);
        }
        let mut shares = Vec::new();
        for (branch, typed) in &self.0 {
            let copies = match typed.as_str() {
                "" => 0,
                typed => typed.parse::<u16>().map_err(|_| FIELD)?,
            };
            if copies > 0 {
                shares.push(BranchCopies {
                    branch: BranchId(*branch),
                    copies,
                });
            }
        }
        Ok(Some(shares))
    }

    /// The first branch with copies.
    pub(crate) fn first(&self) -> Option<BranchId> {
        let shares = self.shares().ok().flatten()?;
        shares.first().map(|share| share.branch)
    }
}

/// The part of the form that shares out `copies` copies; none in a library of one branch.
pub(crate) fn part(
    t: &I18n,
    codes: &CodeLists,
    typed: &SharesTyped,
    (copies, hint): (&str, &str),
) -> Option<OrderLineShares> {
    if codes.branches.len() < 2 {
        return None;
    }
    let shared: u32 = typed
        .shares()
        .ok()
        .flatten()
        .unwrap_or_default()
        .iter()
        .map(|share| u32::from(share.copies))
        .sum();
    Some(OrderLineShares {
        hint: t.get(hint),
        open: shared > 0,
        summary: (shared > 0).then(|| {
            t.get_texts(
                "order-line-shares-summary",
                &[("shared", &shared.to_string()), ("copies", copies.trim())],
            )
        }),
        branches: codes
            .branches
            .iter()
            .map(|branch| OrderLineShare {
                name: format!("{PREFIX}{}", branch.id.0),
                label: branch.name.clone(),
                copies: typed.0.get(&branch.id.0).cloned().unwrap_or_default(),
            })
            .collect(),
    })
}

/// What the page of `line` says of its branches: how many copies each gets and how many
/// have none yet; nothing for a line never shared out.
pub(crate) async fn facts(
    state: &AppState,
    line: &StoredLine,
) -> Result<Vec<BasketFact>, Box<Response>> {
    if line.branches.is_empty() {
        return Ok(Vec::new());
    }
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let codes = blocking(move || catalog.codes()).await?;
    let t = &state.inner.i18n;
    let mut parts: Vec<String> = Vec::new();
    let mut undecided = u32::from(line.terms.quantity);
    for share in &line.branches {
        undecided = undecided.saturating_sub(u32::from(share.copies));
        let branch = codes.branches.iter().find(|it| it.id == share.branch);
        parts.push(t.get_texts(
            "order-line-shares-branch",
            &[
                ("branch", branch.map_or("", |branch| branch.name.as_str())),
                ("copies", &share.copies.to_string()),
            ],
        ));
    }
    if undecided > 0 {
        parts.push(t.get_with(
            "order-line-shares-undecided",
            "copies",
            &undecided.to_string(),
        ));
    }
    Ok(vec![BasketFact {
        label: t.get("order-line-shares-title"),
        value: parts.join("; "),
    }])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_branches_with_copies_are_sent() {
        let mut typed = SharesTyped::default();
        assert_eq!(typed.shares(), Ok(None));
        for (name, value) in [("branch_copies_1", "2"), ("branch_copies_2", " ")] {
            assert!(typed.read(name, value));
        }
        assert!(!typed.read("quantity", "3"));
        let two = BranchCopies {
            branch: BranchId(1),
            copies: 2,
        };
        assert_eq!(typed.shares(), Ok(Some(vec![two])));
        assert_eq!(typed.first(), Some(BranchId(1)));
        assert_eq!(SharesTyped::of(&[two]).shares(), Ok(Some(vec![two])));
        typed.read("branch_copies_2", "many");
        assert_eq!(typed.shares(), Err(FIELD));
    }
}
