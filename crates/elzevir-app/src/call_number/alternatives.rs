// SPDX-License-Identifier: GPL-3.0-or-later
//! Ways to tell apart a call number another book already has (call-number.md, section 23).
//! Each one is a suggestion with its reason; a person chooses, and may keep the shared one.

use super::{Adjustment, Issue, Mark, NewRecord, Prepared, Profile, ShelfKind, ShelfMatch, Tables};

/// The digits that may extend an author number, in the order they are tried. 0 and 1 are
/// left out, as the course texts ask, because they leave no room before them; 5 comes first
/// because it leaves room on both sides.
const DIGITS: [char; 8] = ['5', '3', '7', '2', '4', '6', '8', '9'];

/// What an alternative changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// The whole number of the table, which the profile abbreviates.
    WholeNumber,
    /// One more digit in the author number.
    ExtraDigit,
    /// More letters of the title.
    LongerMark,
    /// The year of publication.
    Year,
}

/// A call number that could replace the shared one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alternative {
    /// What it changes.
    pub way: Way,
    /// The whole call number.
    pub number: String,
}

/// What the preview of the shared number was made from.
#[derive(Clone, Copy, Debug)]
pub struct Request<'a> {
    /// The record.
    pub record: &'a NewRecord,
    /// The view of the author tables.
    pub tables: &'a Tables,
    /// The classification chosen when there are several.
    pub choice: &'a str,
    /// The choices made for this preview only.
    pub adjustment: &'a Adjustment,
    /// Copy, inventory number and volume of the row.
    pub row: [&'a str; 3],
}

impl Request<'_> {
    fn compose(&self, base: &Prepared<'_>) -> Result<String, Issue> {
        let [copy, inventory, volume] = self.row;
        base.compose(copy, inventory, volume)
    }
}

impl Profile {
    /// Call numbers that could tell this book from the ones that share its number, best
    /// first, several for each way. The closest relation decides: another edition of the
    /// Work takes the year, another Work of the same author takes more letters of the
    /// title, and another author takes the number first and then the title.
    ///
    /// # Errors
    /// As [`Self::resolved`].
    pub fn alternatives(
        &self,
        request: &Request<'_>,
        closest: ShelfKind,
    ) -> Result<Vec<Alternative>, Issue> {
        let prepare = |adjustment: &Adjustment| {
            self.resolved(request.record, request.tables, request.choice, adjustment)
        };
        let base = prepare(request.adjustment)?;
        let shared = request.compose(&base)?;
        let mut found: Vec<Alternative> = Vec::new();
        let mut add = |way, base: &Prepared<'_>| {
            if let Ok(number) = request.compose(base)
                && number != shared
                && found.iter().all(|other| other.number != number)
            {
                found.push(Alternative { way, number });
            }
        };
        match closest {
            ShelfKind::Instance => {
                let mut dated = base;
                if dated.show_year() {
                    add(Way::Year, &dated);
                }
            }
            ShelfKind::Agent => self.longer_marks(request, &prepare, &mut add),
            ShelfKind::Work => {
                if !base.shown.is_empty() {
                    let mut wider = prepare(request.adjustment)?;
                    let mut show = |way, number: &str| {
                        wider.notation = base.notation.replacen(&base.shown, number, 1);
                        add(way, &wider);
                    };
                    if base.shown != base.printed {
                        show(Way::WholeNumber, &base.printed);
                    }
                    for digit in DIGITS {
                        show(Way::ExtraDigit, &format!("{}{digit}", base.printed));
                    }
                }
                self.longer_marks(request, &prepare, &mut add);
            }
        }
        Ok(found)
    }

    fn longer_marks<'a>(
        &self,
        request: &Request<'_>,
        prepare: &dyn Fn(&Adjustment) -> Result<Prepared<'a>, Issue>,
        add: &mut dyn FnMut(Way, &Prepared<'_>),
    ) {
        let longer: &[Mark] = match request.adjustment.mark.unwrap_or(self.mark) {
            Mark::None => &[Mark::One, Mark::Two, Mark::Three],
            Mark::One => &[Mark::Two, Mark::Three],
            Mark::Two => &[Mark::Three],
            Mark::Three => &[],
        };
        for mark in longer {
            let adjustment = Adjustment {
                mark: Some(*mark),
                ..request.adjustment.clone()
            };
            // A title without letters gives no mark: that way is not offered.
            if let Ok(base) = prepare(&adjustment) {
                add(Way::LongerMark, &base);
            }
        }
    }
}

/// The first alternative of each way that no other book has. `taken` holds the check of
/// each alternative, in the same order.
#[must_use]
pub fn first_free(found: Vec<Alternative>, taken: &[Vec<ShelfMatch>]) -> Vec<Alternative> {
    let mut free: Vec<Alternative> = Vec::new();
    for (alternative, matches) in found.into_iter().zip(taken) {
        if matches.is_empty() && free.iter().all(|other| other.way != alternative.way) {
            free.push(alternative);
        }
    }
    free
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use elzevir_domain::call_number::AuthorTable;

    use super::super::tests::{agent, record};
    use super::super::{AgentKind, Method, TableDigits};
    use super::*;

    fn numbers(profile: &Profile, closest: ShelfKind, adjustment: &Adjustment) -> Vec<String> {
        let (table, _) = AuthorTable::parse("Assi 848\nDo 72\n").unwrap();
        let mut book = record(vec![agent(AgentKind::Person, "Assis, Ana", true)], None);
        book.instance.date = Some("1999".to_owned());
        let request = Request {
            record: &book,
            tables: &Tables::file(Some(Arc::new(table))),
            choice: "",
            adjustment,
            row: ["2", "", "3"],
        };
        let found = profile.alternatives(&request, closest).unwrap();
        found
            .into_iter()
            .map(|other| format!("{:?} {}", other.way, other.number))
            .collect()
    }

    fn profile() -> Profile {
        Profile {
            layout: "{class};{notation};v. {volume};ex. {copy}".into(),
            ..Profile::default()
        }
    }

    #[test]
    fn another_author_takes_one_more_digit_before_more_of_the_title() {
        let found = numbers(&profile(), ShelfKind::Work, &Adjustment::default());
        assert_eq!(found[0], "ExtraDigit 869.3 A8485d v. 3 ex. 2");
        assert_eq!(found[1], "ExtraDigit 869.3 A8483d v. 3 ex. 2");
        assert_eq!(found.len(), DIGITS.len() + 2);
        assert_eq!(
            found[DIGITS.len()..],
            [
                "LongerMark 869.3 A848do v. 3 ex. 2",
                "LongerMark 869.3 A848dom v. 3 ex. 2"
            ]
        );
    }

    #[test]
    fn an_abbreviated_number_is_written_whole_before_it_grows() {
        let two = Profile {
            digits: TableDigits::PhaTwo,
            ..profile()
        };
        let found = numbers(&two, ShelfKind::Work, &Adjustment::default());
        assert_eq!(found[0], "WholeNumber 869.3 A848d v. 3 ex. 2");
        assert_eq!(found[1], "ExtraDigit 869.3 A8485d v. 3 ex. 2");
    }

    #[test]
    fn the_same_author_keeps_the_number_and_the_same_work_takes_the_year() {
        let none = Adjustment::default();
        assert_eq!(
            numbers(&profile(), ShelfKind::Agent, &none),
            [
                "LongerMark 869.3 A848do v. 3 ex. 2",
                "LongerMark 869.3 A848dom v. 3 ex. 2"
            ]
        );
        assert_eq!(
            numbers(&profile(), ShelfKind::Instance, &none),
            ["Year 869.3 A848d 1999 v. 3 ex. 2"]
        );
        let dated = Profile {
            layout: "{class};{notation};{year}".into(),
            ..profile()
        };
        assert!(numbers(&dated, ShelfKind::Instance, &none).is_empty());
    }

    #[test]
    fn what_the_preview_chose_is_kept_and_what_does_not_change_is_left_out() {
        let title = Adjustment {
            source: "title".into(),
            ..Adjustment::default()
        };
        // A title entry has no title mark to extend.
        let found = numbers(&profile(), ShelfKind::Work, &title);
        assert_eq!(found[0], "ExtraDigit 869.3 D725 v. 3 ex. 2");
        assert_eq!(found.len(), DIGITS.len());
        let letters = Profile {
            method: Method::Letters,
            ..profile()
        };
        let whole = Adjustment {
            mark: Some(Mark::Three),
            ..Adjustment::default()
        };
        assert!(numbers(&letters, ShelfKind::Work, &whole).is_empty());
    }

    #[test]
    fn only_the_first_free_one_of_each_way_is_offered() {
        let other = |way, number: &str| Alternative {
            way,
            number: number.to_owned(),
        };
        let found = vec![
            other(Way::ExtraDigit, "A5"),
            other(Way::ExtraDigit, "A3"),
            other(Way::ExtraDigit, "A7"),
            other(Way::LongerMark, "Ado"),
        ];
        let taken = vec![ShelfMatch {
            kind: ShelfKind::Work,
            count: 1,
            instance: 1,
            title: "Other".into(),
            edition: None,
        }];
        let free = first_free(
            found.clone(),
            &[taken.clone(), vec![], vec![], taken.clone()],
        );
        assert_eq!(free, [other(Way::ExtraDigit, "A3")]);
        // Without the check of an alternative, it is not offered.
        assert!(first_free(found, &[]).is_empty());
    }
}
