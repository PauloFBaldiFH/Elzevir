// SPDX-License-Identifier: GPL-3.0-or-later
//! The fields of an Item that an account which changes only some of them may change
//! (docs/specs/catalog/item-batches.md, items 40 to 44).

/// Some fields of an Item, by the name each has in the choice registry: a set, so that the
/// policy stays `Copy`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ItemFields(u32);

impl ItemFields {
    /// Every field the batch form changes, in its order; the latest ones last.
    pub const NAMES: [&'static str; 20] = [
        "home_branch",
        "holding_branch",
        "policy",
        "location",
        "collection",
        "call_number",
        "copy_number",
        "inventory_number",
        "price",
        "replacement_price",
        "acquired_on",
        "lost",
        "damaged",
        "withdrawn",
        "not_for_loan",
        "restricted",
        "public_note",
        "staff_note",
        "came_from",
        "replacement_price_on",
    ];

    /// No field chosen, which limits nothing.
    pub const NONE: Self = Self(0);

    /// The place of `name` in the set, when it is a field.
    fn bit(name: &str) -> Option<u32> {
        let place = Self::NAMES.iter().position(|field| *field == name)?;
        1_u32.checked_shl(u32::try_from(place).ok()?)
    }

    /// The set of the names joined by commas, as the institution row keeps them; a name
    /// that is no field is left out.
    #[must_use]
    pub fn from_names(names: &str) -> Self {
        let bits = names.split(',').filter_map(Self::bit);
        Self(bits.fold(0, |set, bit| set | bit))
    }

    /// The names of the set, in the order of the form.
    pub fn names(self) -> impl Iterator<Item = &'static str> {
        Self::NAMES
            .into_iter()
            .filter(move |name| Self::bit(name).is_some_and(|bit| self.0 & bit != 0))
    }

    /// Whether an account limited to this set may change the field `name`: one of the set,
    /// or any field while the library chose none.
    ///
    /// Koha: `Koha::UI::Form::Builder::Item::edit_form`, where an empty
    /// `subfields_to_allow` leaves every subfield open.
    #[must_use]
    pub fn allows(self, name: &str) -> bool {
        self == Self::NONE || Self::bit(name).is_some_and(|bit| self.0 & bit != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_chosen_limits_nothing_and_a_choice_limits_to_itself() {
        assert!(
            ItemFields::NAMES
                .iter()
                .all(|name| ItemFields::NONE.allows(name))
        );
        let some = ItemFields::from_names("staff_note,location,barcode");
        assert_eq!(some.names().collect::<Vec<_>>(), ["location", "staff_note"]);
        assert!(some.allows("location"));
        assert!(!some.allows("policy"));
        assert!(!some.allows("barcode"));
    }
}
