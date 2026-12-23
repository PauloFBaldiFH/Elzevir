// SPDX-License-Identifier: GPL-3.0-or-later
//! How many loans a patron had, took, brought back and has today, by what the Items are
//! (docs/specs/circulation/loan-counts.md).

use std::collections::BTreeMap;

use jiff::civil::Date;

/// A field of the Item the counts may be split by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoanCountField {
    /// Where the Item is shelved.
    Location,
    /// Its circulation policy, Koha's item type.
    Policy,
    /// Its collection.
    Collection,
    /// The branch it belongs to.
    HomeBranch,
    /// The branch it was last at.
    HoldingBranch,
}

impl LoanCountField {
    /// Every field, in the order of the columns.
    pub const ALL: [Self; 5] = [
        Self::Location,
        Self::Policy,
        Self::Collection,
        Self::HomeBranch,
        Self::HoldingBranch,
    ];

    /// The field for Koha's name; `const` so the registry's default resolves at compile
    /// time.
    #[must_use]
    pub const fn from_koha(value: &str) -> Option<Self> {
        match value.as_bytes() {
            b"location" => Some(Self::Location),
            b"itype" => Some(Self::Policy),
            b"ccode" => Some(Self::Collection),
            b"homebranch" => Some(Self::HomeBranch),
            b"holdingbranch" => Some(Self::HoldingBranch),
            _ => None,
        }
    }

    /// Koha's name of the field.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Location => "location",
            Self::Policy => "itype",
            Self::Collection => "ccode",
            Self::HomeBranch => "homebranch",
            Self::HoldingBranch => "holdingbranch",
        }
    }

    const fn bit(self) -> u8 {
        match self {
            Self::Location => 1,
            Self::Policy => 2,
            Self::Collection => 4,
            Self::HomeBranch => 8,
            Self::HoldingBranch => 16,
        }
    }
}

/// The fields the library splits the counts by: a set, so that the policy stays `Copy`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LoanCountFields(u8);

impl LoanCountFields {
    /// No field: only the totals.
    pub const NONE: Self = Self(0);

    /// The set with `field` added.
    #[must_use]
    pub const fn with(self, field: LoanCountField) -> Self {
        Self(self.0 | field.bit())
    }

    /// Whether `field` is in the set.
    #[must_use]
    pub const fn contains(self, field: LoanCountField) -> bool {
        self.0 & field.bit() != 0
    }

    /// The fields of the set, in the order of the columns.
    pub fn iter(self) -> impl Iterator<Item = LoanCountField> {
        LoanCountField::ALL
            .into_iter()
            .filter(move |field| self.contains(*field))
    }

    /// The set of Koha's `names`, one each; a name that is none of the fields is left out.
    #[must_use]
    pub const fn from_names(names: &[&str]) -> Self {
        let mut set = Self::NONE;
        let mut rest = names;
        while let [name, others @ ..] = rest {
            if let Some(field) = LoanCountField::from_koha(name) {
                set = set.with(field);
            }
            rest = others;
        }
        set
    }

    /// The set of names joined by commas, as the institution row keeps them.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        text.split(',')
            .filter_map(LoanCountField::from_koha)
            .fold(Self::NONE, Self::with)
    }
}

/// What the counts read of the Item of a loan: the names, `None` for what it does not have.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CountedItem {
    /// Where it is shelved.
    pub location: Option<String>,
    /// Its circulation policy.
    pub policy: Option<String>,
    /// Its collection.
    pub collection: Option<String>,
    /// The branch it belongs to.
    pub home_branch: Option<String>,
    /// The branch it was last at.
    pub holding_branch: Option<String>,
}

impl CountedItem {
    fn name(&self, field: LoanCountField) -> Option<&String> {
        match field {
            LoanCountField::Location => self.location.as_ref(),
            LoanCountField::Policy => self.policy.as_ref(),
            LoanCountField::Collection => self.collection.as_ref(),
            LoanCountField::HomeBranch => self.home_branch.as_ref(),
            LoanCountField::HoldingBranch => self.holding_branch.as_ref(),
        }
    }
}

/// A loan the counts may take: open, or returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountedLoan {
    /// Its Item.
    pub item: CountedItem,
    /// The library's day it was issued.
    pub issued_on: Date,
    /// The library's day it was returned, `None` while open.
    pub returned_on: Option<Date>,
}

/// The counts of a day.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DayCounts {
    /// Issued before the day, and open or returned on it.
    pub before: u64,
    /// Issued on the day, returned or not.
    pub lent: u64,
    /// Returned on the day.
    pub returned: u64,
    /// Open now.
    pub now: u64,
}

impl DayCounts {
    fn add(&mut self, loan: &CountedLoan, today: Date) {
        if loan.issued_on < today {
            self.before += 1;
        } else {
            self.lent += 1;
        }
        if loan.returned_on.is_some() {
            self.returned += 1;
        } else {
            self.now += 1;
        }
    }
}

/// The counts of a patron's day.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoanCounts {
    /// The fields the lines are split by.
    pub fields: LoanCountFields,
    /// One line for each combination of the names of the fields, sorted by them.
    pub lines: Vec<(Vec<Option<String>>, DayCounts)>,
    /// All of them together.
    pub total: DayCounts,
}

/// Counts `loans` on `today` by `fields`. A loan returned on another day is in no count.
///
/// Koha: `C4::Members::Statistics`, `members/statistics.pl` (which counts Items, so one lent
/// twice in the day counts once there; loan-counts.md, section 3).
#[must_use]
pub fn count_loans(loans: &[CountedLoan], fields: LoanCountFields, today: Date) -> LoanCounts {
    let mut lines: BTreeMap<Vec<Option<String>>, DayCounts> = BTreeMap::new();
    let mut total = DayCounts::default();
    for loan in loans {
        if loan.returned_on.is_some_and(|day| day != today) {
            continue;
        }
        let names = fields
            .iter()
            .map(|field| loan.item.name(field).cloned())
            .collect();
        lines.entry(names).or_default().add(loan, today);
        total.add(loan, today);
    }
    LoanCounts {
        fields,
        lines: lines.into_iter().collect(),
        total,
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use proptest::prelude::*;

    use super::*;

    const TODAY: Date = date(2026, 3, 10);

    fn loan(collection: &str, issued: i8, returned: Option<i8>) -> CountedLoan {
        CountedLoan {
            item: CountedItem {
                collection: (!collection.is_empty()).then(|| collection.to_owned()),
                policy: Some("Books".to_owned()),
                ..CountedItem::default()
            },
            issued_on: date(2026, 3, issued),
            returned_on: returned.map(|day| date(2026, 3, day)),
        }
    }

    #[test]
    fn the_day_is_split_by_the_chosen_fields() {
        let loans = [
            loan("Local", 2, None),
            loan("Local", 2, Some(10)),
            loan("Local", 10, Some(10)),
            loan("Local", 10, None),
            loan("", 10, None),
            // Returned on another day: in no count.
            loan("Local", 2, Some(9)),
        ];
        let by = LoanCountFields::NONE.with(LoanCountField::Collection);
        let counts = count_loans(&loans, by, TODAY);
        assert_eq!(
            counts.lines,
            [
                (
                    vec![None],
                    DayCounts {
                        before: 0,
                        lent: 1,
                        returned: 0,
                        now: 1
                    }
                ),
                (
                    vec![Some("Local".to_owned())],
                    DayCounts {
                        before: 2,
                        lent: 2,
                        returned: 2,
                        now: 2
                    }
                ),
            ]
        );
        assert_eq!(
            counts.total,
            DayCounts {
                before: 2,
                lent: 3,
                returned: 2,
                now: 3
            }
        );
        let whole = count_loans(&loans, LoanCountFields::NONE, TODAY);
        assert_eq!(whole.lines, [(vec![], counts.total)]);
        assert!(count_loans(&[], by, TODAY).lines.is_empty());
    }

    #[test]
    fn koha_names_round_trip() {
        for field in LoanCountField::ALL {
            assert_eq!(LoanCountField::from_koha(field.koha_name()), Some(field));
        }
        let set = LoanCountFields::from_text("ccode,location,barcode");
        assert_eq!(
            set.iter().collect::<Vec<_>>(),
            [LoanCountField::Location, LoanCountField::Collection]
        );
        assert_eq!(LoanCountFields::from_names(&["ccode", "location"]), set);
    }

    proptest! {
        /// What there was, plus what went out, minus what came back is what is out.
        #[test]
        fn the_counts_always_close(
            days in prop::collection::vec((1_i8..=10, prop::option::of(1_i8..=10), 0_u8..3), 0..20),
            fields in 0_u8..32,
        ) {
            let loans: Vec<CountedLoan> = days
                .into_iter()
                .map(|(issued, returned, collection)| {
                    loan(["", "A", "B"][usize::from(collection)], issued, returned.map(|day| day.max(issued)))
                })
                .collect();
            let counts = count_loans(&loans, LoanCountFields(fields), TODAY);
            for day in counts.lines.iter().map(|line| line.1).chain([counts.total]) {
                prop_assert_eq!(day.before + day.lent, day.now + day.returned);
            }
            let open = loans.iter().filter(|loan| loan.returned_on.is_none()).count();
            prop_assert_eq!(counts.total.now, u64::try_from(open).unwrap());
            prop_assert_eq!(counts.lines.iter().map(|line| line.1.now).sum::<u64>(), counts.total.now);
        }
    }
}
