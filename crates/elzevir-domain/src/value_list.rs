// SPDX-License-Identifier: GPL-3.0-or-later
//! A list of values of the library, which a record template offers for a field of text
//! (docs/specs/catalog/record-templates.md, items 21 to 24). A value is the text the record
//! keeps: the list is no part of the record.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::form_template::MAX_NAME;

/// The most values of a list.
pub const MAX_VALUES: usize = 500;
/// The longest value, in characters.
pub const MAX_VALUE: usize = 200;

/// The id of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ValueListId(pub i64);

/// What a library writes of a list.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ValueList {
    /// Its name, unlike any other list's.
    pub name: String,
    /// Its values, in the library's order.
    pub values: Vec<String>,
}

/// Why a list cannot be kept as written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ListProblem {
    /// It has no name.
    #[error("the list has no name")]
    Unnamed,
    /// It has no value: a field that takes its values from it could not be filled.
    #[error("the list has no value")]
    Empty,
    /// The name or a value is longer than the limit.
    #[error("a text has more than {limit} characters: {text}")]
    TooLong {
        /// How the text starts.
        text: String,
        /// The most characters it may have.
        limit: usize,
    },
    /// It has more values than [`MAX_VALUES`].
    #[error("the list has more than {MAX_VALUES} values")]
    TooMany,
}

impl ValueList {
    /// The list as it is kept: texts without spaces around, no empty value, and each value
    /// once.
    ///
    /// # Errors
    ///
    /// The first [`ListProblem`] in it.
    pub fn checked(self) -> Result<Self, ListProblem> {
        let name = short(&self.name, MAX_NAME)?;
        if name.is_empty() {
            return Err(ListProblem::Unnamed);
        }
        let mut seen = HashSet::new();
        let mut values = Vec::new();
        for value in &self.values {
            let value = short(value, MAX_VALUE)?;
            if !value.is_empty() && seen.insert(value.clone()) {
                values.push(value);
            }
        }
        if values.is_empty() {
            return Err(ListProblem::Empty);
        }
        if values.len() > MAX_VALUES {
            return Err(ListProblem::TooMany);
        }
        Ok(Self { name, values })
    }

    /// Whether `text` is one of its values.
    #[must_use]
    pub fn has(&self, text: &str) -> bool {
        let text = text.trim();
        self.values.iter().any(|value| value == text)
    }
}

/// `text` without the spaces around it, when it has at most `limit` characters.
fn short(text: &str, limit: usize) -> Result<String, ListProblem> {
    let text = text.trim();
    if text.chars().count() > limit {
        return Err(ListProblem::TooLong {
            text: text.chars().take(40).collect(),
            limit,
        });
    }
    Ok(text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(name: &str, values: &[&str]) -> ValueList {
        ValueList {
            name: name.to_owned(),
            values: values.iter().map(|value| (*value).to_owned()).collect(),
        }
    }

    #[test]
    fn a_list_keeps_each_value_once_in_the_order_written() {
        let kept = list(" Editoras ", &["Cais ", "", "Aurora", "Cais"]).checked();
        assert_eq!(kept, Ok(list("Editoras", &["Cais", "Aurora"])));
        let kept = kept.unwrap();
        assert!(kept.has(" Cais "));
        assert!(!kept.has("cais"));
    }

    #[test]
    fn a_list_without_a_name_or_a_value_is_refused() {
        assert_eq!(list(" ", &["A"]).checked(), Err(ListProblem::Unnamed));
        assert_eq!(list("A", &["", " "]).checked(), Err(ListProblem::Empty));
        let long = "a".repeat(MAX_VALUE + 1);
        assert!(matches!(
            list("A", &[&long]).checked(),
            Err(ListProblem::TooLong {
                limit: MAX_VALUE,
                ..
            })
        ));
        let many = ValueList {
            name: "A".to_owned(),
            values: (0..=MAX_VALUES).map(|value| value.to_string()).collect(),
        };
        assert_eq!(many.checked(), Err(ListProblem::TooMany));
    }
}
