// SPDX-License-Identifier: GPL-3.0-or-later
//! The names that `elzevir.toml` writes for rows the library may rename on a screen
//! (docs/specs/operations/system-health.md, item 12a).

use elzevir_app::system_health::{FiledName, FiledNameOf};

use crate::AppState;

impl AppState {
    /// The names the server's file writes for patron categories and branches, which the
    /// screens that rename them show (docs/specs/operations/system-health.md, item 12a).
    #[must_use]
    pub fn with_filed_names(mut self, names: Vec<FiledName>) -> Self {
        self.filed_names = names.into();
        self
    }

    /// Whether the server's file has this name for a branch, or else for a patron category.
    pub(crate) fn in_the_file(&self, name: &str, branch: bool) -> bool {
        self.filed_names.iter().any(|filed| {
            filed.name == name && (filed.of == FiledNameOf::RegistrationBranch) == branch
        })
    }
}
