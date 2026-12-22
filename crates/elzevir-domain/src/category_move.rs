// SPDX-License-Identifier: GPL-3.0-or-later
//! What happens to a patron's end of enrolment and notices when the staff move them to
//! another category (docs/specs/circulation/patrons.md, items 57 to 61).

/// What the library does with a value the category gives, when a patron's category changes
/// (Koha: `UpdateExpiryDateOnCategoryChange` and `UpdateMessagingPrefsOnCategoryChange`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnCategoryChange {
    /// Takes the new category's, without asking (`yes`).
    Always,
    /// Asks, the answer proposed being yes (`softyes`).
    AskYes,
    /// Asks, the answer proposed being no (`softno`).
    AskNo,
    /// Keeps the patron's, without asking (`no`).
    Never,
}

impl OnCategoryChange {
    /// Every value, in Koha's order.
    pub const ALL: [Self; 4] = [Self::Always, Self::AskYes, Self::AskNo, Self::Never];

    /// Koha's name of the value, which the registry and the institution row use.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Always => "yes",
            Self::AskYes => "softyes",
            Self::AskNo => "softno",
            Self::Never => "no",
        }
    }

    /// The value Koha names `name`, if any.
    #[must_use]
    pub const fn from_koha(name: &str) -> Option<Self> {
        match name.as_bytes() {
            b"yes" => Some(Self::Always),
            b"softyes" => Some(Self::AskYes),
            b"softno" => Some(Self::AskNo),
            b"no" => Some(Self::Never),
            _ => None,
        }
    }

    /// The answer proposed, when the library asks.
    const fn proposed(self) -> Option<bool> {
        match self {
            Self::AskYes => Some(true),
            Self::AskNo => Some(false),
            Self::Always | Self::Never => None,
        }
    }

    /// Whether the value is taken, given what was `answered`.
    const fn taken(self, answered: bool) -> bool {
        match self {
            Self::Always => true,
            Self::AskYes | Self::AskNo => answered,
            Self::Never => false,
        }
    }
}

/// What the patron takes from the new category.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Taken {
    /// The end of the enrolment.
    pub expiry: bool,
    /// The notices.
    pub notices: bool,
}

/// The questions a change of category leaves: the answer proposed for each, `None` for one
/// not asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Questions {
    /// Whether to take the end of the enrolment.
    pub expiry: Option<bool>,
    /// Whether to take the notices.
    pub notices: Option<bool>,
}

/// What saving a change of category does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Saves, taking these.
    Save(Taken),
    /// Asks first.
    Ask(Questions),
}

/// The library's two choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CategoryMove {
    /// `circulation.enrolment.update_expiry_date_on_category_change`.
    pub expiry: OnCategoryChange,
    /// `circulation.enrolment.update_messaging_prefs_on_category_change`.
    pub notices: OnCategoryChange,
}

impl CategoryMove {
    /// Saves or asks, for a patron whose category changed. With `own_expiry`, the staff
    /// gave the end of the enrolment in the same form, or the category gives none: it is
    /// neither asked nor replaced. `answer` is what they answered for this category.
    ///
    /// Koha: `messaging-preference-form.js`, the change of `categorycode_entry`.
    #[must_use]
    pub fn decide(self, own_expiry: bool, answer: Option<Taken>) -> Decision {
        let expiry = if own_expiry {
            OnCategoryChange::Never
        } else {
            self.expiry
        };
        let questions = Questions {
            expiry: expiry.proposed(),
            notices: self.notices.proposed(),
        };
        let asks = questions.expiry.is_some() || questions.notices.is_some();
        match answer {
            None if asks => Decision::Ask(questions),
            answer => {
                let answer = answer.unwrap_or_default();
                Decision::Save(Taken {
                    expiry: expiry.taken(answer.expiry),
                    notices: self.notices.taken(answer.notices),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use OnCategoryChange::{Always, AskNo, AskYes, Never};

    fn decide(
        (expiry, notices): (OnCategoryChange, OnCategoryChange),
        own_expiry: bool,
        answer: Option<(bool, bool)>,
    ) -> Decision {
        CategoryMove { expiry, notices }.decide(
            own_expiry,
            answer.map(|(expiry, notices)| Taken { expiry, notices }),
        )
    }

    const fn save(expiry: bool, notices: bool) -> Decision {
        Decision::Save(Taken { expiry, notices })
    }

    const fn ask(expiry: Option<bool>, notices: Option<bool>) -> Decision {
        Decision::Ask(Questions { expiry, notices })
    }

    #[test]
    fn a_library_that_does_not_ask_saves_at_once() {
        assert_eq!(decide((Always, Always), false, None), save(true, true));
        assert_eq!(decide((Never, Never), false, None), save(false, false));
        assert_eq!(decide((Always, Never), true, None), save(false, false));
    }

    #[test]
    fn a_library_that_asks_proposes_its_answer_and_follows_the_one_given() {
        assert_eq!(
            decide((AskYes, AskNo), false, None),
            ask(Some(true), Some(false))
        );
        assert_eq!(decide((Always, AskYes), false, None), ask(None, Some(true)));
        for (expiry, notices) in [(true, true), (true, false), (false, true), (false, false)] {
            assert_eq!(
                decide((AskYes, AskNo), false, Some((expiry, notices))),
                save(expiry, notices)
            );
            // An answer never undoes what the library fixed.
            assert_eq!(
                decide((Always, Never), false, Some((expiry, notices))),
                save(true, false)
            );
        }
    }

    #[test]
    fn a_date_the_staff_gave_is_kept_and_not_asked() {
        assert_eq!(decide((AskYes, AskYes), true, None), ask(None, Some(true)));
        assert_eq!(decide((AskYes, Never), true, None), save(false, false));
        assert_eq!(
            decide((AskYes, AskYes), true, Some((true, true))),
            save(false, true)
        );
    }

    #[test]
    fn the_names_are_kohas() {
        for value in OnCategoryChange::ALL {
            assert_eq!(OnCategoryChange::from_koha(value.koha_name()), Some(value));
        }
        assert_eq!(OnCategoryChange::from_koha(""), None);
    }
}
