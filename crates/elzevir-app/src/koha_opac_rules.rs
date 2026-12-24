// SPDX-License-Identifier: GPL-3.0-or-later
//! What Koha hid from the public, read from its preferences as the rules of the OPAC
//! (docs/specs/catalog/opac-visibility.md, items 22 to 25). Pure.
//!
//! Koha: `OpacHiddenItems` as `C4::Context::yaml_preference` reads it and
//! `Koha::Item::hidden_in_opac` applies it, `hidelostitems`,
//! `OpacHiddenItemsHidesRecord` and `OpacHiddenItemsExceptions`.

use std::collections::BTreeSet;

use elzevir_domain::catalog::{BranchId, CollectionId, PolicyId, SublocationId};

use crate::koha_addresses::KohaPlaces;
use crate::koha_switch_report::{PreferenceFate, SwitchStep};
use crate::opac_rules::{ItemRule, MAX_RULES, RuleStatus};

/// What Koha's preferences hid.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaHiding {
    /// `hidelostitems`: every lost Item.
    pub lost: bool,
    /// `OpacHiddenItemsHidesRecord` was off: a record left without copies stays.
    pub keeps_emptied_records: bool,
    /// `OpacHiddenItems`: each column of `items` with the values that hide, in the order
    /// written; `None` when the text is not columns with lists of values.
    pub columns: Option<Vec<(String, Vec<String>)>>,
    /// `OpacHiddenItemsExceptions`: the codes of the patron categories that saw them.
    pub exempt: Vec<String>,
}

/// The rules Koha's preferences become in this library.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HidingRules {
    /// The rules, at most [`MAX_RULES`].
    pub rules: Vec<ItemRule>,
    /// The columns with values that name nothing the switch brought, and how many.
    pub unmatched: Vec<(String, usize)>,
    /// Rules left out for passing [`MAX_RULES`].
    pub over: usize,
}

/// What a column of Koha's `items` is in a rule.
#[derive(Clone, Copy)]
enum Criterion {
    Status(RuleStatus),
    HomeBranch,
    HoldingBranch,
    Location,
    Collection,
    ItemType,
}

impl Criterion {
    fn of(column: &str) -> Option<Self> {
        Some(match column {
            "itemlost" => Self::Status(RuleStatus::Lost),
            "damaged" => Self::Status(RuleStatus::Damaged),
            "withdrawn" => Self::Status(RuleStatus::Withdrawn),
            "notforloan" => Self::Status(RuleStatus::NotForLoan),
            "restricted" => Self::Status(RuleStatus::Restricted),
            "homebranch" => Self::HomeBranch,
            "holdingbranch" => Self::HoldingBranch,
            "location" => Self::Location,
            "ccode" => Self::Collection,
            "itype" => Self::ItemType,
            _ => return None,
        })
    }

    /// Whether a rule can say `value`: any code, and a status number but 0, which means
    /// that nothing is wrong with the Item.
    fn takes(self, value: &str) -> bool {
        match self {
            Self::Status(_) => status_number(value).is_some(),
            _ => !value.is_empty(),
        }
    }

    /// The rules of one value: a place's code names one row for each branch.
    fn rules(self, value: &str, places: &KohaPlaces) -> Vec<ItemRule> {
        let (codes, rule): (_, fn(i64) -> ItemRule) = match self {
            Self::Status(status) => {
                return status_number(value)
                    .map(|number| ItemRule::Status {
                        status,
                        number: Some(number),
                    })
                    .into_iter()
                    .collect();
            }
            Self::HomeBranch => (&places.branches, |id| ItemRule::HomeBranch(BranchId(id))),
            Self::HoldingBranch => (&places.branches, |id| ItemRule::HoldingBranch(BranchId(id))),
            Self::Location => (&places.locations, |id| {
                ItemRule::Sublocation(SublocationId(id))
            }),
            Self::Collection => (&places.collections, |id| {
                ItemRule::Collection(CollectionId(id))
            }),
            Self::ItemType => (&places.item_types, |id| ItemRule::Policy(PolicyId(id))),
        };
        codes
            .get(value)
            .into_iter()
            .flatten()
            .map(|id| rule(*id))
            .collect()
    }
}

/// The number a status value matches. Koha compares texts, so `01` matches no Item.
fn status_number(value: &str) -> Option<i64> {
    value
        .parse()
        .ok()
        .filter(|number: &i64| *number != 0 && number.to_string() == value)
}

impl KohaHiding {
    /// Reads the four preferences; `hides_record` is `None` when the dump lacks it.
    ///
    /// Koha: `Koha::Patron::Category::override_hidden_items` compares a category's code
    /// with the text between two commas, spaces included.
    #[must_use]
    pub fn read(
        hidden_items: &str,
        hide_lost: bool,
        hides_record: Option<bool>,
        exceptions: &str,
    ) -> Self {
        Self {
            lost: hide_lost,
            keeps_emptied_records: hides_record == Some(false),
            columns: lists(hidden_items),
            exempt: exceptions
                .split(',')
                .filter(|code| !code.is_empty())
                .map(str::to_owned)
                .collect(),
        }
    }

    /// Whether there is anything to save.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.lost
            && !self.keeps_emptied_records
            && self.exempt.is_empty()
            && self
                .columns
                .as_ref()
                .is_none_or(|columns| columns.iter().all(|(_, values)| values.is_empty()))
    }

    /// The columns of `OpacHiddenItems` that no rule can say whole.
    #[must_use]
    pub fn columns_left(&self) -> Vec<String> {
        self.columns
            .iter()
            .flatten()
            .filter(|(column, values)| {
                Criterion::of(column).map_or(!values.is_empty(), |criterion| {
                    values.iter().any(|value| !criterion.takes(value))
                })
            })
            .map(|(column, _)| column.clone())
            .collect()
    }

    /// What became of `OpacHiddenItems` in the switch.
    #[must_use]
    pub fn fate(&self) -> PreferenceFate {
        if self.columns.is_none() {
            return PreferenceFate::Unreadable;
        }
        let left = self.columns_left();
        if left.is_empty() {
            PreferenceFate::Step(SwitchStep::PublicVisibility)
        } else {
            PreferenceFate::ColumnsLeft(left)
        }
    }

    /// The rules, with Koha's codes as what the switch made of them in `places`.
    #[must_use]
    pub fn rules(&self, places: &KohaPlaces) -> HidingRules {
        let mut rules = BTreeSet::new();
        if self.lost {
            rules.insert(ItemRule::Status {
                status: RuleStatus::Lost,
                number: None,
            });
        }
        let mut unmatched = Vec::new();
        for (column, values) in self.columns.iter().flatten() {
            let Some(criterion) = Criterion::of(column) else {
                continue;
            };
            let mut without = 0;
            for value in values.iter().filter(|value| criterion.takes(value)) {
                let found = criterion.rules(value, places);
                without += usize::from(found.is_empty());
                rules.extend(found);
            }
            if without > 0 {
                unmatched.push((column.clone(), without));
            }
        }
        let over = rules.len().saturating_sub(MAX_RULES);
        HidingRules {
            rules: rules.into_iter().take(MAX_RULES).collect(),
            unmatched,
            over,
        }
    }
}

/// A YAML mapping of names to lists, written `[a, b]` or one `- a` a line, which is all
/// `OpacHiddenItems` can use: in Koha any other value stops the page. `None` for anything
/// else. A name written twice keeps its last list, as in Koha's reader.
fn lists(text: &str) -> Option<Vec<(String, Vec<String>)>> {
    let mut found: Vec<(String, Vec<String>)> = Vec::new();
    let mut lines = text
        .lines()
        .map(without_comment)
        .filter(|line| !line.trim().is_empty() && line.trim_end() != "---")
        .peekable();
    // The whole text may be set in by the same spaces.
    let margin: String = lines
        .peek()
        .map(|line| line.chars().take_while(|letter| *letter == ' ').collect())
        .unwrap_or_default();
    let mut lines = lines.map(|line| {
        line.strip_prefix(margin.as_str())
            .map_or_else(|| line.clone(), str::to_owned)
    });
    // Whether the last name waits for its list one value a line.
    let mut waits = false;
    while let Some(line) = lines.next() {
        if let Some(value) = line.trim_start().strip_prefix("- ") {
            found.last_mut().filter(|_| waits)?.1.push(scalar(value)?);
            continue;
        }
        if line.starts_with([' ', '\t']) {
            return None;
        }
        let (name, rest) = line.split_once(':')?;
        let name = scalar(name).filter(|name| !name.is_empty())?;
        found.retain(|(known, _)| *known != name);
        let mut rest = rest.trim().to_owned();
        waits = rest.is_empty();
        if waits {
            found.push((name, Vec::new()));
            continue;
        }
        while !rest.ends_with(']') {
            rest.push(' ');
            rest.push_str(lines.next()?.trim());
        }
        found.push((name, flow(&rest)?));
    }
    Some(found)
}

/// The line without the comment a `#` starts, at the beginning or after a space.
fn without_comment(line: &str) -> String {
    let mut kept = String::new();
    let mut quote = None;
    for letter in line.chars() {
        match quote {
            Some(open) => {
                if letter == open {
                    quote = None;
                }
            }
            None if letter == '#' && !kept.ends_with(|c: char| !c.is_whitespace()) => break,
            None if matches!(letter, '"' | '\'') && opens(&kept) => quote = Some(letter),
            None => {}
        }
        kept.push(letter);
    }
    kept
}

/// Whether a quote after `before` starts a quoted text, and not inside a plain one, such
/// as the apostrophe of a name.
fn opens(before: &str) -> bool {
    before
        .trim_end()
        .chars()
        .next_back()
        .is_none_or(|last| matches!(last, ':' | ',' | '[' | '-'))
}

/// The values of `[a, "b"]`.
fn flow(text: &str) -> Option<Vec<String>> {
    let inside = text.strip_prefix('[')?.strip_suffix(']')?;
    let mut values = Vec::new();
    let mut value = String::new();
    let mut quote = None;
    for letter in inside.chars() {
        match quote {
            Some(open) => {
                if letter == open {
                    quote = None;
                }
            }
            None if letter == ',' => {
                values.push(scalar(&value)?);
                value.clear();
                continue;
            }
            None if matches!(letter, '[' | ']' | '{' | '}') => return None,
            None if matches!(letter, '"' | '\'') && value.trim().is_empty() => {
                quote = Some(letter);
            }
            None => {}
        }
        value.push(letter);
    }
    if !value.trim().is_empty() {
        values.push(scalar(&value)?);
    }
    quote.is_none().then_some(values)
}

/// One value, its quotes taken off; YAML's nothing is the empty text, which matches no
/// column with a value. `None` for what is not a plain or simply quoted text.
fn scalar(text: &str) -> Option<String> {
    let text = text.trim();
    for quote in ['"', '\''] {
        if let Some(rest) = text.strip_prefix(quote) {
            let inside = rest.strip_suffix(quote)?;
            return (!inside.contains([quote, '\\'])).then(|| inside.to_owned());
        }
    }
    if text.starts_with(['&', '*', '!', '|', '>', '%', '@', '`', '[', '{', '?']) {
        return None;
    }
    let nothing = matches!(text, "~" | "null" | "Null" | "NULL");
    Some(if nothing {
        String::new()
    } else {
        text.to_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn columns(text: &str) -> Option<Vec<(String, Vec<String>)>> {
        KohaHiding::read(text, false, None, "").columns
    }

    fn column(name: &str, values: &[&str]) -> (String, Vec<String>) {
        (
            name.to_owned(),
            values.iter().map(|value| (*value).to_owned()).collect(),
        )
    }

    #[test]
    fn both_ways_of_writing_a_list_are_read() {
        let text = "---\n# staff only\nitype: [07, \"10\" , 'A, B']  # types\nlocation:\n  \
                    - STAFF # the office\n  - D'ARC\nwithdrawn: [1,\n   2]\ndamaged: []\nccode: [X]\nccode: [Y]\n";
        assert_eq!(
            columns(text),
            Some(vec![
                column("itype", &["07", "10", "A, B"]),
                column("location", &["STAFF", "D'ARC"]),
                column("withdrawn", &["1", "2"]),
                column("damaged", &[]),
                column("ccode", &["Y"]),
            ])
        );
        assert_eq!(columns(" \n"), Some(Vec::new()));
        assert_eq!(
            columns("  itype: [A]\n  ccode:\n    - B"),
            Some(vec![column("itype", &["A"]), column("ccode", &["B"])])
        );
        assert_eq!(
            columns("itype:\n- A\n- ~"),
            Some(vec![column("itype", &["A", ""])])
        );
    }

    #[test]
    fn what_koha_could_not_use_is_not_guessed() {
        for text in [
            "withdrawn: 1",
            "just words",
            "itype: [A",
            "itype: [A, [B]]",
            "itype: {A: 1}",
            "itype: &x [A]",
            "- A",
            "itype: [A]\n- B",
            "itype: [A]\n  ccode: [B]",
            "itype: ['A]",
            "itype: [\"A\\n\"]",
        ] {
            assert_eq!(columns(text), None, "{text}");
            let read = KohaHiding::read(text, false, None, "");
            assert_eq!(read.fate(), PreferenceFate::Unreadable, "{text}");
            assert!(read.is_empty(), "{text}");
        }
    }

    fn places() -> KohaPlaces {
        let row = |code: &str, ids: &[i64]| (code.to_owned(), ids.to_vec());
        KohaPlaces {
            branches: [row("CTR", &[1])].into(),
            locations: [row("STAFF", &[7, 9])].into(),
            collections: [row("REF", &[3])].into(),
            item_types: [row("DVD", &[5])].into(),
        }
    }

    #[test]
    fn each_column_becomes_rules_over_what_the_switch_brought() {
        let text = "itemlost: [2]\ndamaged: [1]\nwithdrawn: [1]\nnotforloan: [-1]\nrestricted: [1]\n\
                    homebranch: [CTR]\nholdingbranch: [CTR]\nlocation: [STAFF, GONE]\n\
                    ccode: [REF]\nitype: [DVD, ZZZ, ZZY]";
        let read = KohaHiding::read(text, true, Some(true), "");
        assert_eq!(
            read.fate(),
            PreferenceFate::Step(SwitchStep::PublicVisibility)
        );
        assert!(!read.keeps_emptied_records);
        let status = |status, number| ItemRule::Status { status, number };
        assert_eq!(
            read.rules(&places()),
            HidingRules {
                rules: vec![
                    status(RuleStatus::Lost, None),
                    status(RuleStatus::Lost, Some(2)),
                    status(RuleStatus::Damaged, Some(1)),
                    status(RuleStatus::Withdrawn, Some(1)),
                    status(RuleStatus::NotForLoan, Some(-1)),
                    status(RuleStatus::Restricted, Some(1)),
                    ItemRule::HomeBranch(BranchId(1)),
                    ItemRule::HoldingBranch(BranchId(1)),
                    ItemRule::Sublocation(SublocationId(7)),
                    ItemRule::Sublocation(SublocationId(9)),
                    ItemRule::Collection(CollectionId(3)),
                    ItemRule::Policy(PolicyId(5)),
                ],
                unmatched: vec![("location".to_owned(), 1), ("itype".to_owned(), 2)],
                over: 0,
            }
        );
    }

    #[test]
    fn what_no_rule_says_is_named_and_the_rest_comes() {
        let text =
            "barcode: [B1]\nnotforloan: [0, 1]\nitype: [DVD, '']\nuri: []\nwithdrawn: [01, 1]";
        let read = KohaHiding::read(text, false, Some(false), "");
        assert_eq!(
            read.fate(),
            PreferenceFate::ColumnsLeft(
                ["barcode", "notforloan", "itype", "withdrawn"]
                    .map(str::to_owned)
                    .to_vec()
            )
        );
        assert_eq!(read.rules(&places()).rules.len(), 3);
        assert!(read.keeps_emptied_records);
    }

    #[test]
    fn no_more_rules_come_than_the_library_keeps() {
        let mut places = places();
        places
            .collections
            .insert("BIG".to_owned(), (10..10 + 600).collect());
        let read = KohaHiding::read("ccode: [BIG]", true, None, "").rules(&places);
        assert_eq!((read.rules.len(), read.over), (MAX_RULES, 101));
    }
}
