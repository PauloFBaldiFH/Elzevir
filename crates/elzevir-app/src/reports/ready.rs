// SPDX-License-Identifier: GPL-3.0-or-later
//! Reports the product brings written (docs/specs/operations/reports.md,
//! "Ready reports").

use serde_json::Value;

use elzevir_data::module::Module;

use crate::staff::Permission;

/// A report an operator of the Studio can take a copy of.
#[derive(Debug, PartialEq, Eq)]
pub struct Ready {
    /// Its name in an address and a form.
    pub name: &'static str,
    /// The key of its title.
    pub title: &'static str,
    /// What it is about.
    pub group: Group,
    /// What an account needs to run it, beyond the Studio.
    pub needs: &'static [Permission],
    /// Its definition, of version 2. Each title in it is the key of an interface text, for
    /// [`Self::written`] to replace.
    pub definition: &'static str,
}

/// What a ready report is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// Works, Instances, and Agents.
    Catalog,
    /// Items on the shelf or away from it.
    Items,
    /// Loans, with nobody's name.
    Loans,
    /// Loans and who made them.
    LoansWithPatron,
    /// Patrons, their holds, and what they owe.
    Patrons,
    /// Courses, the Items aside for them, and what they ask to read.
    Courses,
    /// Requests to and from other libraries.
    InterlibraryLoan,
    /// The part of the library in the Brazilian census of higher education.
    HigherEducationCensus,
}

impl Group {
    /// Every one, in the order of the page.
    pub const ALL: [Self; 8] = [
        Self::Catalog,
        Self::Items,
        Self::Loans,
        Self::LoansWithPatron,
        Self::Patrons,
        Self::Courses,
        Self::InterlibraryLoan,
        Self::HigherEducationCensus,
    ];

    /// The key of its name.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Catalog => "studio-ready-group-catalog",
            Self::Items => "studio-ready-group-items",
            Self::Loans => "studio-ready-group-loans",
            Self::LoansWithPatron => "studio-ready-group-loans-patrons",
            Self::Patrons => "studio-ready-group-patrons",
            Self::Courses => "courses-title",
            Self::InterlibraryLoan => "module-interlibrary-loan",
            Self::HigherEducationCensus => "studio-ready-group-census",
        }
    }

    /// The key of what an operator has to know before using its reports, when there is
    /// something to know.
    #[must_use]
    pub const fn note(self) -> Option<&'static str> {
        match self {
            Self::HigherEducationCensus => Some("studio-ready-group-census-note"),
            _ => None,
        }
    }

    /// The module its reports belong to, which are not offered while it is off.
    #[must_use]
    pub const fn module(self) -> Option<Module> {
        match self {
            Self::Courses => Some(Module::CourseReserves),
            Self::InterlibraryLoan => Some(Module::InterlibraryLoan),
            _ => None,
        }
    }
}

/// Every one, in the order they are offered. `C-` is the entry of the acceptance corpus it
/// answers (docs/specs/operations/report-acceptance-corpus.md).
pub const READY: [Ready; 45] = [
    // Items by main class and kind of content, as the fixed report of the collection.
    Ready {
        name: "collection",
        title: "reports-collection",
        group: Group::Catalog,
        needs: &[],
        definition: include_str!("ready/collection.json"),
    },
    // How many Works name each Agent (corpus C-16).
    Ready {
        name: "authors",
        title: "studio-ready-authors",
        group: Group::Catalog,
        needs: &[],
        definition: include_str!("ready/authors.json"),
    },
    // The publishers with the most Instances (C-24).
    Ready {
        name: "publishers",
        title: "studio-ready-publishers",
        group: Group::Catalog,
        needs: &[],
        definition: include_str!("ready/publishers.json"),
    },
    // C-02.
    Ready {
        name: "works-by-number",
        title: "studio-ready-works-by-number",
        group: Group::Catalog,
        needs: &[],
        definition: include_str!("ready/works-by-number.json"),
    },
    // C-23.
    Ready {
        name: "publication-years",
        title: "studio-ready-publication-years",
        group: Group::Catalog,
        needs: &[],
        definition: include_str!("ready/publication-years.json"),
    },
    // C-01.
    Ready {
        name: "items",
        title: "studio-ready-items",
        group: Group::Items,
        needs: &[],
        definition: include_str!("ready/items.json"),
    },
    // C-17, with the staff note, which only catalogers read.
    Ready {
        name: "items-in-full",
        title: "studio-ready-items-in-full",
        group: Group::Items,
        needs: &[Permission::Cataloguing, Permission::OperateDesk],
        definition: include_str!("ready/items-in-full.json"),
    },
    // C-21.
    Ready {
        name: "items-on-the-shelf",
        title: "studio-ready-items-on-the-shelf",
        group: Group::Items,
        needs: &[],
        definition: include_str!("ready/items-on-the-shelf.json"),
    },
    // C-13.
    Ready {
        name: "items-without-barcode",
        title: "studio-ready-items-without-barcode",
        group: Group::Items,
        needs: &[],
        definition: include_str!("ready/items-without-barcode.json"),
    },
    // C-14.
    Ready {
        name: "items-not-seen",
        title: "studio-ready-items-not-seen",
        group: Group::Items,
        needs: &[],
        definition: include_str!("ready/items-not-seen.json"),
    },
    // C-07.
    Ready {
        name: "withdrawn-items",
        title: "studio-ready-withdrawn-items",
        group: Group::Items,
        needs: &[Permission::Cataloguing],
        definition: include_str!("ready/withdrawn-items.json"),
    },
    // The lost Items, by branch and by when they were lost, with what replacing them costs.
    Ready {
        name: "lost",
        title: "studio-ready-lost",
        group: Group::Items,
        needs: &[],
        definition: include_str!("ready/lost.json"),
    },
    // What the desk did in a period by branch and patron category, as the fixed report of
    // circulation.
    Ready {
        name: "circulation",
        title: "studio-ready-circulation",
        group: Group::Loans,
        needs: &[Permission::OperateDesk],
        definition: include_str!("ready/circulation.json"),
    },
    // C-19.
    Ready {
        name: "checkouts-by-day",
        title: "studio-ready-checkouts-by-day",
        group: Group::Loans,
        needs: &[Permission::OperateDesk],
        definition: include_str!("ready/checkouts-by-day.json"),
    },
    // C-08.
    Ready {
        name: "titles-by-loans",
        title: "studio-ready-titles-by-loans",
        group: Group::Loans,
        needs: &[Permission::OperateDesk],
        definition: include_str!("ready/titles-by-loans.json"),
    },
    // C-20.
    Ready {
        name: "titles-on-loan",
        title: "studio-ready-titles-on-loan",
        group: Group::Loans,
        needs: &[Permission::OperateDesk],
        definition: include_str!("ready/titles-on-loan.json"),
    },
    // C-26.
    Ready {
        name: "titles-on-loan-with-author",
        title: "studio-ready-titles-on-loan-with-author",
        group: Group::Loans,
        needs: &[Permission::OperateDesk],
        definition: include_str!("ready/titles-on-loan-with-author.json"),
    },
    // The desk exceptions of a period, by branch, reason, and operation.
    Ready {
        name: "exceptions",
        title: "studio-ready-exceptions",
        group: Group::Loans,
        needs: &[Permission::OperateDesk],
        definition: include_str!("ready/exceptions.json"),
    },
    // C-03 for a library with no additional field.
    Ready {
        name: "open-loans",
        title: "studio-ready-open-loans",
        group: Group::LoansWithPatron,
        needs: &[Permission::OperateDesk, Permission::SeePatrons],
        definition: include_str!("ready/open-loans.json"),
    },
    // C-03.
    Ready {
        name: "open-loans-with-field",
        title: "studio-ready-open-loans-with-field",
        group: Group::LoansWithPatron,
        needs: &[Permission::OperateDesk, Permission::SeePatrons],
        definition: include_str!("ready/open-loans-with-field.json"),
    },
    // C-05.
    Ready {
        name: "overdue-loans",
        title: "studio-ready-overdue-loans",
        group: Group::LoansWithPatron,
        needs: &[Permission::OperateDesk, Permission::SeePatrons],
        definition: include_str!("ready/overdue-loans.json"),
    },
    // C-25.
    Ready {
        name: "due-today",
        title: "studio-ready-due-today",
        group: Group::LoansWithPatron,
        needs: &[Permission::OperateDesk, Permission::SeePatrons],
        definition: include_str!("ready/due-today.json"),
    },
    // C-27.
    Ready {
        name: "lent-today",
        title: "studio-ready-lent-today",
        group: Group::LoansWithPatron,
        needs: &[Permission::OperateDesk, Permission::SeePatrons],
        definition: include_str!("ready/lent-today.json"),
    },
    // C-28.
    Ready {
        name: "lent-today-by-material",
        title: "studio-ready-lent-today-by-material",
        group: Group::LoansWithPatron,
        needs: &[Permission::OperateDesk, Permission::SeePatrons],
        definition: include_str!("ready/lent-today-by-material.json"),
    },
    // C-09.
    Ready {
        name: "returned-loans",
        title: "studio-ready-returned-loans",
        group: Group::LoansWithPatron,
        needs: &[Permission::OperateDesk, Permission::SeePatrons],
        definition: include_str!("ready/returned-loans.json"),
    },
    // C-11.
    Ready {
        name: "loan-history",
        title: "studio-ready-loan-history",
        group: Group::LoansWithPatron,
        needs: &[Permission::OperateDesk, Permission::SeePatrons],
        definition: include_str!("ready/loan-history.json"),
    },
    // C-10.
    Ready {
        name: "latest-renewals",
        title: "studio-ready-latest-renewals",
        group: Group::LoansWithPatron,
        needs: &[Permission::OperateDesk, Permission::SeePatrons],
        definition: include_str!("ready/latest-renewals.json"),
    },
    // Registered and active patrons by category, as the fixed report of patrons.
    Ready {
        name: "patrons",
        title: "studio-ready-patrons",
        group: Group::Patrons,
        needs: &[Permission::SeePatrons],
        definition: include_str!("ready/patrons.json"),
    },
    // C-04.
    Ready {
        name: "patrons-by-enrolment",
        title: "studio-ready-patrons-by-enrolment",
        group: Group::Patrons,
        needs: &[Permission::SeePatrons],
        definition: include_str!("ready/patrons-by-enrolment.json"),
    },
    // C-12.
    Ready {
        name: "patrons-by-loans",
        title: "studio-ready-patrons-by-loans",
        group: Group::Patrons,
        needs: &[Permission::OperateDesk, Permission::SeePatrons],
        definition: include_str!("ready/patrons-by-loans.json"),
    },
    // C-22.
    Ready {
        name: "patrons-who-owe",
        title: "studio-ready-patrons-who-owe",
        group: Group::Patrons,
        needs: &[Permission::OperateDesk, Permission::SeePatrons],
        definition: include_str!("ready/patrons-who-owe.json"),
    },
    // C-06.
    Ready {
        name: "holds-from-patrons",
        title: "studio-ready-holds-from-patrons",
        group: Group::Patrons,
        needs: &[Permission::Holds, Permission::SeePatrons],
        definition: include_str!("ready/holds-from-patrons.json"),
    },
    // How many times patrons signed in to the OPAC in a period, by branch and category (C-15).
    Ready {
        name: "sign-ins",
        title: "studio-ready-sign-ins",
        group: Group::Patrons,
        needs: &[Permission::OperateDesk],
        definition: include_str!("ready/sign-ins.json"),
    },
    // `Número de títulos do acervo de livros impressos` (docs/specs/operations/official-reports.md).
    Ready {
        name: "census-printed-books",
        title: "studio-ready-census-printed-books",
        group: Group::HigherEducationCensus,
        needs: &[],
        definition: include_str!("ready/census-printed-books.json"),
    },
    // `Número de títulos do acervo de periódicos impressos` (docs/specs/operations/official-reports.md).
    Ready {
        name: "census-printed-serials",
        title: "studio-ready-census-printed-serials",
        group: Group::HigherEducationCensus,
        needs: &[],
        definition: include_str!("ready/census-printed-serials.json"),
    },
    // `Número de títulos de outros materiais` (docs/specs/operations/official-reports.md).
    Ready {
        name: "census-other-titles",
        title: "studio-ready-census-other-titles",
        group: Group::HigherEducationCensus,
        needs: &[],
        definition: include_str!("ready/census-other-titles.json"),
    },
    // The electronic titles, of the whole institution (docs/specs/operations/official-reports.md).
    Ready {
        name: "census-online-titles",
        title: "studio-ready-census-online-titles",
        group: Group::HigherEducationCensus,
        needs: &[],
        definition: include_str!("ready/census-online-titles.json"),
    },
    // `Número de empréstimos domiciliares` (docs/specs/operations/official-reports.md).
    Ready {
        name: "census-home-loans",
        title: "studio-ready-census-home-loans",
        group: Group::HigherEducationCensus,
        needs: &[Permission::OperateDesk],
        definition: include_str!("ready/census-home-loans.json"),
    },
    // What the first three cannot place (docs/specs/operations/official-reports.md).
    Ready {
        name: "census-titles-to-check",
        title: "studio-ready-census-titles-to-check",
        group: Group::HigherEducationCensus,
        needs: &[],
        definition: include_str!("ready/census-titles-to-check.json"),
    },
    // What each course has aside on a day, under which rule, and how much it was lent.
    Ready {
        name: "course-items",
        title: "studio-ready-course-items",
        group: Group::Courses,
        needs: &[Permission::CourseReserves],
        definition: include_str!("ready/course-items.json"),
    },
    // The loans made in the periods, by course.
    Ready {
        name: "course-loans",
        title: "studio-ready-course-loans",
        group: Group::Courses,
        needs: &[Permission::CourseReserves],
        definition: include_str!("ready/course-loans.json"),
    },
    // The titles of the reading lists with their copies.
    Ready {
        name: "course-titles",
        title: "studio-ready-course-titles",
        group: Group::Courses,
        needs: &[Permission::CourseReserves],
        definition: include_str!("ready/course-titles.json"),
    },
    // Every request made between two days, with where it is.
    Ready {
        name: "interlibrary-requests",
        title: "studio-ready-ill-requests",
        group: Group::InterlibraryLoan,
        needs: &[Permission::InterlibraryView],
        definition: include_str!("ready/interlibrary-requests.json"),
    },
    // How many there were, how they ended, how long they took and what they cost.
    Ready {
        name: "interlibrary-totals",
        title: "studio-ready-ill-totals",
        group: Group::InterlibraryLoan,
        needs: &[Permission::InterlibraryView],
        definition: include_str!("ready/interlibrary-totals.json"),
    },
    // What each partner answered, and how long it took.
    Ready {
        name: "interlibrary-partners",
        title: "studio-ready-ill-partners",
        group: Group::InterlibraryLoan,
        needs: &[Permission::InterlibraryView],
        definition: include_str!("ready/interlibrary-partners.json"),
    },
];

impl Ready {
    /// The one with this name.
    #[must_use]
    pub fn by_name(name: &str) -> Option<&'static Self> {
        READY.iter().find(|ready| ready.name == name)
    }

    /// Its definition with its titles in the words of an operator.
    ///
    /// # Errors
    /// Returns an error if the definition is not JSON, which a test makes sure of.
    pub fn written(&self, word: impl Fn(&str) -> String) -> serde_json::Result<String> {
        written(self.definition, word)
    }
}

/// A definition with each title, the key of an interface text, replaced by its words.
///
/// # Errors
/// Returns an error if the definition is not JSON.
pub(super) fn written(
    definition: &str,
    word: impl Fn(&str) -> String,
) -> serde_json::Result<String> {
    fn titled(part: &mut Value, word: &impl Fn(&str) -> String) {
        match part {
            Value::Object(parts) => {
                for (name, part) in parts {
                    match part {
                        Value::String(key) if name == "title" => *key = word(key),
                        part => titled(part, word),
                    }
                }
            }
            Value::Array(parts) => parts.iter_mut().for_each(|part| titled(part, word)),
            _ => {}
        }
    }
    let mut definition = serde_json::from_str(definition)?;
    titled(&mut definition, &word);
    serde_json::to_string(&definition)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::reports::compiler::{Access, CompileError, Filled, Given, compile};
    use crate::reports::definition::{Answer, open};

    #[test]
    fn each_is_a_report_found_by_its_name() {
        for ready in &READY {
            assert!(open(ready.definition).is_ok(), "{}", ready.name);
            let written = ready.written(|key| format!("<{key}>")).unwrap();
            assert_eq!(
                written.matches("\"title\":\"<").count(),
                written.matches("title\":").count()
            );
            assert!(open(&written).is_ok());
            assert_eq!(Ready::by_name(ready.name), Some(ready));
        }
        assert_eq!(Ready::by_name("other"), None);
        for group in Group::ALL {
            assert!(READY.iter().any(|ready| ready.group == group));
        }
    }

    #[test]
    fn each_says_the_permissions_it_needs_and_no_other() {
        for ready in &READY {
            let report = open(ready.definition).unwrap();
            let answers: Vec<_> = (report.questions())
                .map(|(_, asked)| {
                    vec![match asked.answer {
                        Answer::Text => Given::Text("a".into()),
                        Answer::Number => Given::Number(1),
                        Answer::Day => Given::Day(jiff::civil::date(2026, 1, 1)),
                        Answer::Amount => Given::Amount(elzevir_domain::catalog::Money(1)),
                    }]
                })
                .collect();
            let runs = |permissions: BTreeSet<Permission>| {
                let filled = Filled {
                    report: &report,
                    answers: &answers,
                    today: jiff::civil::date(2026, 1, 1),
                    funds: elzevir_domain::acquisitions::totals::FundValues::default(),
                };
                let access = Access {
                    branches: &[],
                    permissions: &permissions,
                    funds: &[],
                };
                compile(filled, access)
            };
            // Each refusal names one permission more, until it runs.
            let mut needs = BTreeSet::new();
            while let Err(refused) = runs(needs.clone()) {
                let (CompileError::Closed { permission, .. }
                | CompileError::Forbidden { permission, .. }) = refused
                else {
                    panic!("{}: {refused}", ready.name);
                };
                assert!(needs.insert(permission), "{}: {refused}", ready.name);
            }
            let said: BTreeSet<_> = ready.needs.iter().copied().collect();
            assert_eq!(said, needs, "{}", ready.name);
        }
    }
}
