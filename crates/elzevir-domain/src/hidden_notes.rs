// SPDX-License-Identifier: GPL-3.0-or-later
//! The kinds of note of a record that the OPAC leaves out (docs/specs/catalog/
//! opac-visibility.md, item 30; Koha: `NotesToHide`).

/// The notes with no type, the contents and the local notes, and then the codes of the
/// `mnotetype` list that the notes of a record have.
pub const NOTE_KINDS: [&str; 31] = [
    "general",
    "contents",
    "local",
    "with",
    "biblio",
    "credits",
    "refcitation",
    "participants",
    "report",
    "issuance",
    "computer",
    "citeas",
    "suppl",
    "addphys",
    "repro",
    "orig",
    "fundinfo",
    "related",
    "adminhist",
    "biogdata",
    "lang",
    "issuing",
    "finding",
    "index",
    "doc",
    "binding",
    "exhibit",
    "award",
    "datasource",
    "datanf",
    "descsource",
];

/// Some of [`NOTE_KINDS`]: none at first, as in Koha.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HiddenNotes(u32);

impl HiddenNotes {
    /// The kinds of `names`; one that is no kind is left out.
    pub fn of<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        Self(names.into_iter().fold(0, |set, name| {
            let place = NOTE_KINDS.iter().position(|kind| *kind == name);
            set | place
                .and_then(|place| u32::try_from(place).ok())
                .and_then(|place| 1_u32.checked_shl(place))
                .unwrap_or(0)
        }))
    }

    /// The kinds joined by commas, as the institution row keeps them.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        Self::of(text.split(','))
    }

    /// The names of the kinds, in the order of [`NOTE_KINDS`].
    pub fn names(self) -> impl Iterator<Item = &'static str> {
        NOTE_KINDS.into_iter().filter(move |kind| self.has(kind))
    }

    /// Whether the OPAC leaves out the notes of this kind.
    #[must_use]
    pub fn has(self, kind: &str) -> bool {
        self.0 & Self::of([kind]).0 != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_is_kept_by_its_name() {
        let hidden = HiddenNotes::from_text("local,biblio,no such kind");
        assert_eq!(hidden.names().collect::<Vec<_>>(), ["local", "biblio"]);
        assert!(hidden.has("biblio") && !hidden.has("general") && !hidden.has("no such kind"));
        assert_eq!(HiddenNotes::from_text("").names().count(), 0);
        assert_eq!(
            HiddenNotes::of(NOTE_KINDS).names().count(),
            NOTE_KINDS.len()
        );
    }
}
