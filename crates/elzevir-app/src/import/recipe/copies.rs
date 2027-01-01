// SPDX-License-Identifier: GPL-3.0-or-later
//! The branch and the circulation policy a person chooses for every copy of
//! a recipe (spec `import-recipe.md`, "Values for every copy and rows left
//! out", point 1).
use super::ready::CopiesAt;
use super::{ITEM_PREFIX, Recipe};

const HOME: &str = "home_branch";
const HOLDING: &str = "holding_branch";
const POLICY: &str = "policy";

/// What can be chosen for every copy, with what the recipe has now. `None`
/// for what a column gives to each one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CopyChoices {
    /// The branch, when a column does not give both the home and the holding
    /// one; empty while none is chosen.
    pub branch: Option<String>,
    /// The circulation policy; empty while none is chosen.
    pub policy: Option<String>,
}

impl Recipe {
    /// What can be chosen for every copy; `None` in a recipe without copies.
    #[must_use]
    pub fn copy_choices(&self) -> Option<CopyChoices> {
        if !self.has_items() {
            return None;
        }
        let first = |fields: &[&str]| {
            let open = fields.iter().filter(|field| !self.column_gives(field));
            let mut values = open.map(|field| self.for_every_copy(field));
            let first = values.next()?;
            Some(
                first
                    .or_else(|| values.flatten().next())
                    .unwrap_or_default()
                    .to_owned(),
            )
        };
        Some(CopyChoices {
            branch: first(&[HOME, HOLDING]),
            policy: first(&[POLICY]),
        })
    }

    /// Whether the copies still lack a branch or a policy, and so cannot be
    /// written.
    #[must_use]
    pub fn copies_lack_place(&self) -> bool {
        self.has_items()
            && [HOME, HOLDING, POLICY]
                .iter()
                .any(|field| !self.column_gives(field) && self.for_every_copy(field).is_none())
    }

    /// Gives every copy the branch and the policy chosen on the screen; an
    /// empty name takes away what there is. The caller validates the recipe.
    ///
    /// What [`Self::copy_choices`] shows, sent back, changes nothing that is
    /// written. A column chosen for one of these fields takes the place of
    /// its single value, and a recipe left without copies keeps none.
    pub fn choose_copies(&mut self, chosen: &CopiesAt) {
        if !self.has_items() {
            self.mapping.fixed.clear();
            return;
        }
        for field in [HOME, HOLDING, POLICY] {
            if self.column_gives(field) {
                self.mapping.fixed.remove(&target(field));
            }
        }
        let shown = self.copy_choices().unwrap_or_default();
        let branch = (chosen.branch.trim(), shown.branch.as_deref());
        let policy = (chosen.policy.trim(), shown.policy.as_deref());
        for (field, (name, shown)) in [(HOME, branch), (HOLDING, branch), (POLICY, policy)] {
            if self.column_gives(field) {
                continue;
            }
            if name.is_empty() {
                self.mapping.fixed.remove(&target(field));
            } else if shown != Some(name) || self.for_every_copy(field).is_none() {
                self.mapping.fixed.insert(target(field), name.to_owned());
            }
        }
    }

    /// Whether a column, of the titles or of the copies, gives this field.
    fn column_gives(&self, field: &str) -> bool {
        let copies = self.mapping.items.iter().flat_map(|items| &items.columns);
        let mut decisions = self.mapping.columns.iter().chain(copies);
        decisions.any(|decision| decision.target.strip_prefix(ITEM_PREFIX) == Some(field))
    }

    fn for_every_copy(&self, field: &str) -> Option<&str> {
        self.mapping.fixed.get(&target(field)).map(String::as_str)
    }
}

fn target(field: &str) -> String {
    format!("{ITEM_PREFIX}{field}")
}
