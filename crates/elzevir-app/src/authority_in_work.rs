// SPDX-License-Identifier: GPL-3.0-or-later
//! Correcting a name in one Work only (docs/specs/catalog/authorities.md, items 49 to
//! 54): the Work names another authority, and the authority it named stays as it is.

use serde::{Deserialize, Serialize};

use crate::authorities::MAX_HEADING;
use crate::authority_unlink::{LinkedAuthority, UnlinkedWork};
use crate::editing::FieldError;

/// `catalog.name_in_work`: every link of `authority` in one Work goes to the authority of
/// the same kind headed `heading`, which is created when there is none (item 51).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameInWork {
    /// The authority the Work names now.
    pub authority: LinkedAuthority,
    /// The Work, at the `row_version` the dialog read.
    pub work: UnlinkedWork,
    /// The name the Work should have, trimmed by [`name_in_work`].
    pub heading: String,
}

/// The command for a typed `heading`.
///
/// # Errors
///
/// The heading is empty or too long.
pub fn name_in_work(
    authority: LinkedAuthority,
    work: UnlinkedWork,
    heading: &str,
) -> Result<NameInWork, FieldError> {
    let heading = heading.trim();
    if heading.is_empty() || heading.chars().count() > MAX_HEADING {
        return Err(FieldError {
            field: "heading",
            message_key: "edit-error-heading-empty",
        });
    }
    Ok(NameInWork {
        authority,
        work,
        heading: heading.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::{AgentId, WorkId};

    use super::*;

    #[test]
    fn a_name_is_trimmed_and_an_empty_or_endless_one_is_refused() {
        let asked = |heading: &str| {
            name_in_work(
                LinkedAuthority::Agent(AgentId(1)),
                UnlinkedWork {
                    work: WorkId(2),
                    version: 3,
                },
                heading,
            )
        };
        assert_eq!(asked("  Lima, Ana  ").unwrap().heading, "Lima, Ana");
        assert!(asked(&"a".repeat(MAX_HEADING)).is_ok());
        for refused in ["", "   ", &"a".repeat(MAX_HEADING + 1)] {
            assert_eq!(asked(refused).unwrap_err().field, "heading");
        }
    }
}
