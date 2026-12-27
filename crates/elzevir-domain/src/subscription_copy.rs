// SPDX-License-Identifier: GPL-3.0-or-later
//! The fields that the copy of a subscription leaves empty (docs/specs/serials/
//! subscriptions.md, item 23.11; Koha: `SubscriptionDuplicateDroppedInput`).

/// The fields of the subscription form that a copy may leave empty, each with the names that
/// Koha's form gives it.
///
/// Koha: `subscription-add.tt`
pub const COPIED_FIELDS: [(&str, &[&str]); 22] = [
    ("instance", &["biblionumber", "title"]),
    ("branch", &["branchcode"]),
    ("sublocation", &["location"]),
    ("collection", &["ccode"]),
    ("item_policy", &["itemtype"]),
    ("previous_policy", &["previousitemtype"]),
    ("vendor", &["aqbooksellerid", "aqbooksellername"]),
    ("call_number", &["callnumber"]),
    ("note", &["notes"]),
    ("staff_note", &["internalnotes"]),
    ("staff_issue_count", &["staffdisplaycount"]),
    ("opac_issue_count", &["opacdisplaycount"]),
    ("offers_alerts", &["letter"]),
    ("frequency", &["frequency"]),
    ("pattern", &["numbering_pattern"]),
    (
        "counters",
        &[
            "lastvalue1",
            "lastvalue2",
            "lastvalue3",
            "lastvaluetemp1",
            "lastvaluetemp2",
            "lastvaluetemp3",
            "innerloop1",
            "innerloop2",
            "innerloop3",
            "innerlooptemp1",
            "innerlooptemp2",
            "innerlooptemp3",
        ],
    ),
    ("language", &["locale"]),
    ("first_issue", &["firstacquidate"]),
    ("start", &["startdate"]),
    ("length", &["sublength"]),
    ("end", &["enddate"]),
    ("grace_days", &["graceperiod"]),
];

/// Some of [`COPIED_FIELDS`]: none at first, as in Koha.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LeftEmpty(u32);

impl LeftEmpty {
    /// The fields that `chosen` takes, by their place in [`COPIED_FIELDS`].
    fn pick(chosen: impl Fn(&str, &[&str]) -> bool) -> Self {
        Self(
            (0_u32..)
                .zip(COPIED_FIELDS)
                .filter(|(_, (name, koha))| chosen(name, koha))
                .filter_map(|(place, _)| 1_u32.checked_shl(place))
                .fold(0, |set, field| set | field),
        )
    }

    /// The names joined by commas, as the institution row keeps them; one that is no field is
    /// left out.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        Self::pick(|name, _| text.split(',').any(|chosen| chosen == name))
    }

    /// The fields of Koha's list, joined by bars; `None` when it names only inputs that
    /// Elzevir's form does not have.
    ///
    /// Koha: `serials/subscription-add.pl`, `SubscriptionDuplicateDroppedInput`
    #[must_use]
    pub fn from_koha(text: &str) -> Option<Self> {
        let set = Self::pick(|_, koha| text.split('|').any(|input| koha.contains(&input.trim())));
        (set != Self::default() || text.trim().is_empty()).then_some(set)
    }

    /// The names of the fields, in the order of [`COPIED_FIELDS`].
    pub fn names(self) -> impl Iterator<Item = &'static str> {
        (0_u32..)
            .zip(COPIED_FIELDS)
            .filter(move |(place, _)| {
                1_u32
                    .checked_shl(*place)
                    .is_some_and(|field| self.0 & field != 0)
            })
            .map(|(_, (name, _))| name)
    }

    /// Whether the copy leaves this field empty.
    #[must_use]
    pub fn has(self, name: &str) -> bool {
        self.names().any(|chosen| chosen == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_field_is_kept_by_its_name() {
        let empty = LeftEmpty::from_text("start,branch,no such field");
        assert_eq!(empty.names().collect::<Vec<_>>(), ["branch", "start"]);
        assert!(empty.has("start") && !empty.has("end") && !empty.has("no such field"));
        let all = COPIED_FIELDS.map(|(name, _)| name).join(",");
        assert_eq!(
            LeftEmpty::from_text(&all).names().count(),
            COPIED_FIELDS.len()
        );
        assert_eq!(LeftEmpty::from_text("").names().count(), 0);
    }

    #[test]
    fn koha_names_the_inputs_of_its_form() {
        let names = |text| LeftEmpty::from_koha(text).map(|set| set.names().collect::<Vec<_>>());
        assert_eq!(
            names("callnumber| startdate|lastvaluetemp2|skip_serialseq"),
            Some(vec!["call_number", "counters", "start"])
        );
        assert_eq!(names(""), Some(vec![]));
        assert_eq!(names("skip_serialseq"), None);
    }
}
