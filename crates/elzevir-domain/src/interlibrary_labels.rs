// SPDX-License-Identifier: GPL-3.0-or-later
//! The names a library gives to where a request to another library is
//! (docs/specs/circulation/interlibrary-loan.md, section 12). A name says more of the state
//! the request is in, and is never a state.

use serde::{Deserialize, Serialize};

use crate::interlibrary_terms::answer_lines;

/// What parts the name the staff reads from the one the patron reads.
const PARTS: char = '|';

/// A name of the library's own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Label {
    /// What the staff reads.
    pub name: String,
    /// What the patron reads; empty when they read nothing.
    pub public: String,
}

impl Label {
    /// The name written on `line`; `None` when it has none for the staff.
    #[must_use]
    pub fn read(line: &str) -> Option<Self> {
        let (name, public) = line.split_once(PARTS).unwrap_or((line, ""));
        let name = name.trim();
        (!name.is_empty()).then(|| Self {
            name: name.to_owned(),
            public: public.trim().to_owned(),
        })
    }

    /// The line it is written on. A character that would part it is written another way.
    #[must_use]
    pub fn line(&self) -> String {
        let plain = |text: &str| text.replace(PARTS, "/");
        if self.public.is_empty() {
            plain(&self.name)
        } else {
            format!("{} {PARTS} {}", plain(&self.name), plain(&self.public))
        }
    }
}

/// The names written one on each line, each once, in the order of the library.
#[must_use]
pub fn labels(text: &str) -> Vec<Label> {
    let mut found: Vec<Label> = Vec::new();
    for label in answer_lines(text).filter_map(Label::read) {
        if found.iter().all(|one| one.name != label.name) {
            found.push(label);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(name: &str, public: &str) -> Label {
        Label {
            name: name.to_owned(),
            public: public.to_owned(),
        }
    }

    #[test]
    fn a_line_has_the_name_of_the_staff_and_may_have_that_of_the_patron() {
        let text =
            " At the binder | Being prepared \r\n\nWith the head\n| Alone\nWith the head | x";
        assert_eq!(
            labels(text),
            [
                label("At the binder", "Being prepared"),
                label("With the head", "")
            ]
        );
    }

    #[test]
    fn what_is_written_is_read_back() {
        for one in [label("a", ""), label("a b", "c")] {
            assert_eq!(Label::read(&one.line()), Some(one));
        }
        assert_eq!(label("a|b", "c").line(), "a/b | c");
    }
}
