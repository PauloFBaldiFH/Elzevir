// SPDX-License-Identifier: GPL-3.0-or-later
//! What the forms of the online collection hold, by the name of each field, whether it was
//! typed or is kept already.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::vendors::VendorId;
use elzevir_web_templates::{I18n, OnlineField, OnlineInput, OnlineOption};
use jiff::civil::Date;

use crate::AppState;

/// Most fields a form may bring: more than the longest agreement has.
const MOST_FIELDS: usize = 2_000;

/// A field whose value could not be read; it holds the name of its label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Unread(pub(super) &'static str);

/// The values of a form.
#[derive(Debug, Clone, Default)]
pub(super) struct Typed(BTreeMap<String, String>);

impl Typed {
    /// What was sent; `None` when it is more than a page of ours sends.
    pub(super) fn sent(pairs: Vec<(String, String)>) -> Option<Self> {
        (pairs.len() <= MOST_FIELDS).then(|| Self(pairs.into_iter().collect()))
    }

    pub(super) fn put(&mut self, name: impl Into<String>, value: impl Into<String>) {
        self.0.insert(name.into(), value.into());
    }

    /// A tick, which is only there when it is ticked.
    pub(super) fn tick(&mut self, name: &str, ticked: bool) {
        if ticked {
            self.put(name, "1");
        }
    }

    pub(super) fn text(&self, name: &str) -> String {
        self.0.get(name).cloned().unwrap_or_default()
    }

    pub(super) fn is_ticked(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    /// The number in the field; `None` when it is empty.
    pub(super) fn number<N: std::str::FromStr>(
        &self,
        name: &str,
        label: &'static str,
    ) -> Result<Option<N>, Unread> {
        match self.text(name).trim() {
            "" => Ok(None),
            typed => typed.parse().map(Some).map_err(|_| Unread(label)),
        }
    }

    /// The day in the field; `None` when it is empty.
    pub(super) fn day(&self, name: &str, label: &'static str) -> Result<Option<Date>, Unread> {
        self.number(name, label)
    }

    /// The word in the field, which `read` knows.
    pub(super) fn word<T>(
        &self,
        name: &str,
        label: &'static str,
        read: impl FnOnce(&str) -> Option<T>,
    ) -> Result<T, Unread> {
        read(&self.text(name)).ok_or(Unread(label))
    }

    /// The numbers that follow `prefix` in the names of the fields that are there.
    pub(super) fn numbers_after(&self, prefix: &str) -> Vec<i64> {
        self.0
            .keys()
            .filter_map(|name| name.strip_prefix(prefix)?.parse().ok())
            .collect()
    }

    /// The numbers of the lines of `list` with a field filled in, not counting
    /// `choices`, which always are.
    pub(super) fn lines(&self, list: &str, choices: &[&str]) -> Vec<usize> {
        let prefix = format!("{list}-");
        let numbers: BTreeSet<usize> = self
            .0
            .iter()
            .filter(|(_, value)| !value.trim().is_empty())
            .filter_map(|(name, _)| {
                let (number, field) = name.strip_prefix(&prefix)?.split_once('-')?;
                (!choices.contains(&field)).then(|| number.parse().ok())?
            })
            .collect();
        numbers.into_iter().collect()
    }

    /// The same values with the lines of `list` numbered from 1, without the empty ones.
    pub(super) fn renumbered(&mut self, list: &str, choices: &[&str]) -> usize {
        let numbers = self.lines(list, choices);
        let prefix = format!("{list}-");
        let old: BTreeMap<String, String> = self
            .0
            .iter()
            .filter(|(name, _)| name.starts_with(&prefix))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        self.0.retain(|name, _| !name.starts_with(&prefix));
        for (new, number) in (1_usize..).zip(&numbers) {
            let from = format!("{prefix}{number}-");
            for (name, value) in old.range(from.clone()..) {
                let Some(field) = name.strip_prefix(&from) else {
                    break;
                };
                self.put(format!("{prefix}{new}-{field}"), value.clone());
            }
        }
        numbers.len()
    }

    /// A field of the form, with what it holds.
    pub(super) fn field(
        &self,
        t: &I18n,
        name: impl Into<String>,
        label: &str,
        input: OnlineInput,
    ) -> OnlineField {
        let name = name.into();
        OnlineField {
            value: self.text(&name),
            name,
            label: t.get(label),
            input,
            hint: None,
            is_required: false,
            has_focus: false,
        }
    }
}

/// Says more of a field.
pub(super) trait Said: Sized {
    /// It helps with the text of `key`.
    fn helped(self, t: &I18n, key: &str) -> Self;
    /// It must be filled in.
    fn required(self) -> Self;
    /// The focus starts on it, when `starts`.
    fn focused(self, starts: bool) -> Self;
}

impl Said for OnlineField {
    fn helped(mut self, t: &I18n, key: &str) -> Self {
        self.hint = Some(t.get(key));
        self
    }

    fn required(mut self) -> Self {
        self.is_required = true;
        self
    }

    fn focused(mut self, starts: bool) -> Self {
        self.has_focus = starts;
        self
    }
}

/// The choice among `all`, each with its text at `prefix` and its name.
pub(super) fn words<T: Copy>(
    t: &I18n,
    prefix: &str,
    all: &[T],
    name: impl Fn(T) -> &'static str,
) -> OnlineInput {
    let option = |one: &T| OnlineOption {
        value: name(*one).to_owned(),
        label: t.get(&format!("{prefix}-{}", name(*one).replace('_', "-"))),
    };
    OnlineInput::Choice(all.iter().map(option).collect())
}

/// The choice among `all`, by number, after one that says `none`.
pub(super) fn numbered(none: String, all: impl IntoIterator<Item = (i64, String)>) -> OnlineInput {
    let first = OnlineOption {
        value: String::new(),
        label: none,
    };
    let rest = all.into_iter().map(|(number, label)| OnlineOption {
        value: number.to_string(),
        label,
    });
    OnlineInput::Choice(std::iter::once(first).chain(rest).collect())
}

/// The vendors to choose from: those in use, and the one `chosen` already.
pub(super) async fn vendors(state: &AppState, chosen: Option<VendorId>) -> OnlineInput {
    let vendors = state.vendors.clone();
    let read =
        tokio::task::spawn_blocking(move || vendors.and_then(|vendors| vendors.vendors().ok()));
    // A list that cannot be read offers none, and what is kept is not lost: the writer says
    // when the vendor is not there.
    let lines = read.await.ok().flatten().unwrap_or_default();
    numbered(
        state.inner.i18n.get("online-no-vendor"),
        lines
            .into_iter()
            .filter(|line| line.active || Some(line.id) == chosen)
            .map(|line| (line.id.0, line.name)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(pairs: &[(&str, &str)]) -> Typed {
        let own = |(name, value): &(&str, &str)| ((*name).to_owned(), (*value).to_owned());
        Typed::sent(pairs.iter().map(own).collect()).unwrap()
    }

    #[test]
    fn empty_lines_go_and_the_others_close_up() {
        let mut form = typed(&[
            ("nome", "A"),
            ("periodo-1-inicio", ""),
            ("periodo-1-contrato", "3"),
            ("periodo-2-inicio", "2027-01-01"),
            ("periodo-2-nota", "x"),
            ("periodo-10-inicio", "2028-01-01"),
        ]);
        assert_eq!(form.lines("periodo", &["contrato"]), [2, 10]);
        assert_eq!(form.renumbered("periodo", &["contrato"]), 2);
        assert_eq!(form.text("periodo-1-inicio"), "2027-01-01");
        assert_eq!(form.text("periodo-1-nota"), "x");
        assert_eq!(form.text("periodo-1-contrato"), "");
        assert_eq!(form.text("periodo-2-inicio"), "2028-01-01");
        assert_eq!(form.text("periodo-10-inicio"), "");
        assert_eq!(form.text("nome"), "A");
    }

    #[test]
    fn what_is_not_a_number_or_a_day_says_which_field_it_is() {
        let form = typed(&[("dia", "31/12"), ("vazio", " ")]);
        assert_eq!(form.day("dia", "rotulo"), Err(Unread("rotulo")));
        assert_eq!(form.day("vazio", "rotulo"), Ok(None));
        assert_eq!(form.number::<i64>("outro", "rotulo"), Ok(None));
    }

    #[test]
    fn a_form_no_page_sends_is_not_read() {
        let pairs = vec![("a".to_owned(), String::new()); MOST_FIELDS + 1];
        assert!(Typed::sent(pairs).is_none());
    }
}
