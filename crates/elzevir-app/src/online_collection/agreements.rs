// SPDX-License-Identifier: GPL-3.0-or-later
//! The agreements about electronic resources
//! (docs/specs/acquisitions/electronic-resources.md, section 3).

use std::collections::HashSet;

use elzevir_domain::acquisitions::agreement::{
    AgreementState, PeriodDays, PeriodRefusal, RenewalIntent, check_periods,
};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::{
    BadText, MAX_ADDRESS_CHARS, MAX_NAME_CHARS, MAX_NOTE_CHARS, MAX_TEXT_CHARS, TextField,
    is_address, text,
};
use crate::authority_duplicates::folded;
use crate::staff::StaffId;
use crate::vendors::{ContractId, VendorId};

/// Most characters of the reason an agreement was closed.
pub const MAX_REASON_CHARS: usize = 200;
/// Most texts of terms of an agreement.
pub const MAX_TERMS: usize = 20;
/// Most people of an agreement.
pub const MAX_PEOPLE: usize = 20;
/// Most agreements an agreement names as related.
pub const MAX_RELATED: usize = 20;
/// Most people at once that a text of terms may allow.
pub const MAX_AT_ONCE: u32 = 1_000_000;

/// An agreement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AgreementId(pub i64);

/// Makes an enum whose values have a stored name.
macro_rules! named {
    ($(#[$meta:meta])* $name:ident { $($(#[$one:meta])* $variant:ident = $stored:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $($(#[$one])* $variant),+
        }

        impl $name {
            /// Every one, in the order the page offers them.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// The name it is stored and sent by.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $stored),+
                }
            }

            /// The one called `name`.
            #[must_use]
            pub fn named(name: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|one| one.name() == name)
            }
        }
    };
}
pub(super) use named;

named! {
    /// Whom a text of terms was agreed with (item 9).
    ///
    /// Koha: `erm_licenses.type`, from `ERM_LICENSE_TYPE`.
    TermsKind {
        /// The library alone.
        #[default]
        Local = "local",
        /// A consortium.
        Consortium = "consortium",
        /// The whole country.
        National = "national",
        /// An alliance.
        Alliance = "alliance",
    }
}

named! {
    /// What a text of terms is to the agreement (item 9).
    ///
    /// Koha: `erm_agreement_licenses.status`, from `ERM_AGREEMENT_LICENSE_STATUS`.
    TermsRole {
        /// The one that counts.
        #[default]
        Controlling = "controlling",
        /// One that will count.
        Future = "future",
        /// One that counted.
        Past = "past",
    }
}

named! {
    /// Whether the terms allow something.
    Allowed {
        /// The library did not say.
        #[default]
        Unsaid = "unsaid",
        /// They do.
        Yes = "yes",
        /// They do not.
        No = "no",
    }
}

named! {
    /// What somebody of the staff is to an agreement (item 10).
    ///
    /// Koha: `erm_user_roles.role`, from `ERM_USER_ROLES`.
    PersonRole {
        /// Answers for it.
        #[default]
        Responsible = "responsible",
        /// Takes part.
        TakesPart = "takes_part",
    }
}

named! {
    /// What an agreement is to another (item 11), said from its side.
    ///
    /// Koha: `erm_agreement_relationships.relationship`, one direction of each pair.
    RelationKind {
        /// It is related to the other.
        #[default]
        Related = "related",
        /// It took the place of the other.
        Replaces = "replaces",
        /// It gives access after the cancellation of the other.
        AccessAfter = "access_after",
        /// It follows the purchases on demand of the other.
        OnDemandOf = "on_demand_of",
        /// It has the backfiles of the other.
        BackfilesOf = "backfiles_of",
    }
}

/// A period of an agreement (items 7 and 8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Period {
    /// Its days.
    pub days: PeriodDays,
    /// The contract of the vendor that pays for it.
    pub contract: Option<ContractId>,
    /// A note.
    pub note: String,
}

/// One text of the terms of an agreement (item 9).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terms {
    /// Its name.
    pub name: String,
    /// Whom it was agreed with.
    pub kind: TermsKind,
    /// What it is to the agreement.
    pub role: TermsRole,
    /// The first day.
    pub start: Option<Date>,
    /// The last day.
    pub end: Option<Date>,
    /// Whether a copy may go to another library.
    pub interlibrary_loan: Allowed,
    /// Whether it may be read from outside the library.
    pub remote_access: Allowed,
    /// Whether it may be printed and saved.
    pub printing: Allowed,
    /// Whether a visitor may use it.
    pub visitors: Allowed,
    /// How many people may use it at once.
    pub at_once: Option<u32>,
    /// The address of the text; empty when none.
    pub address: String,
    /// Where the paper is.
    pub paper_at: String,
    /// A note.
    pub note: String,
}

/// What the library says of an agreement (items 4 to 11).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgreementDetails {
    /// Its name.
    pub name: String,
    /// The vendor.
    pub vendor: Option<VendorId>,
    /// What it is about.
    pub description: String,
    /// Where it stands.
    pub state: AgreementState,
    /// Why it was closed; empty in any other state.
    pub closed_because: String,
    /// What the library means to do when it ends.
    pub intent: RenewalIntent,
    /// Whether the access is for ever.
    pub is_perpetual: bool,
    /// A note.
    pub note: String,
    /// Its periods.
    pub periods: Vec<Period>,
    /// Its terms.
    pub terms: Vec<Terms>,
    /// The staff who look after it.
    pub people: Vec<(StaffId, PersonRole)>,
    /// The agreements it is related to.
    pub related: Vec<(AgreementId, RelationKind)>,
}

impl AgreementDetails {
    /// The details as stored: the texts trimmed, the periods in the order of their days.
    ///
    /// # Errors
    /// The first [`AgreementRefusal`] found, in the order of the form.
    pub fn checked(&self, own: Option<AgreementId>) -> Result<Self, AgreementRefusal> {
        let name = text(TextField::Name, MAX_NAME_CHARS, &self.name)?;
        if name.is_empty() {
            return Err(AgreementRefusal::NoName);
        }
        let closed_because = text(
            TextField::ClosedBecause,
            MAX_REASON_CHARS,
            &self.closed_because,
        )?;
        if !closed_because.is_empty() && self.state != AgreementState::Closed {
            return Err(AgreementRefusal::ReasonNotClosed);
        }
        let people: HashSet<StaffId> = self.people.iter().map(|(person, _)| *person).collect();
        if people.len() != self.people.len() {
            return Err(AgreementRefusal::PersonTwice);
        }
        let related: HashSet<AgreementId> = self.related.iter().map(|(other, _)| *other).collect();
        if related.len() != self.related.len() {
            return Err(AgreementRefusal::RelatedTwice);
        }
        if own.is_some_and(|own| related.contains(&own)) {
            return Err(AgreementRefusal::RelatedToItself);
        }
        for (count, most, kind) in [
            (self.terms.len(), MAX_TERMS, ListKind::Terms),
            (self.people.len(), MAX_PEOPLE, ListKind::People),
            (self.related.len(), MAX_RELATED, ListKind::Related),
        ] {
            if count > most {
                return Err(AgreementRefusal::TooMany(kind, most));
            }
        }
        Ok(Self {
            name,
            description: text(TextField::Description, MAX_TEXT_CHARS, &self.description)?,
            closed_because,
            note: text(TextField::Note, MAX_TEXT_CHARS, &self.note)?,
            periods: checked_periods(&self.periods)?,
            terms: checked_terms(&self.terms)?,
            ..self.clone()
        })
    }
}

fn checked_periods(periods: &[Period]) -> Result<Vec<Period>, AgreementRefusal> {
    let days: Vec<PeriodDays> = periods.iter().map(|period| period.days).collect();
    check_periods(&days)?;
    let mut checked = periods
        .iter()
        .map(|period| {
            Ok(Period {
                note: text(TextField::Note, MAX_NOTE_CHARS, &period.note)?,
                ..period.clone()
            })
        })
        .collect::<Result<Vec<_>, BadText>>()?;
    checked.sort_by_key(|period| period.days.start);
    Ok(checked)
}

fn checked_terms(all: &[Terms]) -> Result<Vec<Terms>, AgreementRefusal> {
    let mut checked = Vec::with_capacity(all.len());
    for (number, terms) in (1..).zip(all) {
        let name = text(TextField::Name, MAX_NAME_CHARS, &terms.name)?;
        if name.is_empty() {
            return Err(AgreementRefusal::TermsNoName(number));
        }
        if let (Some(start), Some(end)) = (terms.start, terms.end)
            && end < start
        {
            return Err(AgreementRefusal::TermsDays(number));
        }
        if terms.at_once.is_some_and(|n| n == 0 || n > MAX_AT_ONCE) {
            return Err(AgreementRefusal::TermsAtOnce(number));
        }
        let address = text(TextField::Address, MAX_ADDRESS_CHARS, &terms.address)?;
        if !address.is_empty() && !is_address(&address) {
            return Err(AgreementRefusal::TermsAddress(number));
        }
        checked.push(Terms {
            name,
            address,
            paper_at: text(TextField::PaperAt, MAX_NAME_CHARS, &terms.paper_at)?,
            note: text(TextField::Note, MAX_NOTE_CHARS, &terms.note)?,
            ..terms.clone()
        });
    }
    let controlling: Vec<&Terms> = checked
        .iter()
        .filter(|terms| terms.role == TermsRole::Controlling)
        .collect();
    let share_a_day = |one: &Terms, other: &Terms| {
        one.start
            .is_none_or(|start| other.end.is_none_or(|end| start <= end))
            && other
                .start
                .is_none_or(|start| one.end.is_none_or(|end| start <= end))
    };
    let mut rest = controlling.as_slice();
    while let Some((one, others)) = rest.split_first() {
        if let Some(other) = others.iter().find(|other| share_a_day(one, other)) {
            return Err(AgreementRefusal::TwoControlling(
                one.name.clone(),
                other.name.clone(),
            ));
        }
        rest = others;
    }
    Ok(checked)
}

/// A list inside an agreement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ListKind {
    /// The texts of terms.
    Terms,
    /// The people.
    People,
    /// The related agreements.
    Related,
}

/// A change of the agreements (item 14).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgreementCommand {
    /// A new one.
    Add(Box<AgreementDetails>),
    /// Everything about one, again.
    Change {
        /// Which.
        id: AgreementId,
        /// The version the person read.
        row_version: i64,
        /// What it says from now on.
        details: Box<AgreementDetails>,
    },
    /// Deletes one.
    Delete {
        /// Which.
        id: AgreementId,
        /// The version the person read.
        row_version: i64,
    },
}

impl AgreementCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add(_) => "online.add_agreement",
            Self::Change { .. } => "online.change_agreement",
            Self::Delete { .. } => "online.delete_agreement",
        }
    }
}

/// Why an agreement was not changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AgreementRefusal {
    /// There is no such agreement.
    #[error("no such agreement")]
    Unknown,
    /// Somebody changed it since it was read.
    #[error("it was changed meanwhile")]
    Stale,
    /// It has no name.
    #[error("an agreement needs a name")]
    NoName,
    /// A text is not taken.
    #[error(transparent)]
    Text(#[from] BadText),
    /// A reason to close, on one that is not closed.
    #[error("only a closed agreement has a reason to be closed")]
    ReasonNotClosed,
    /// Its periods are not taken.
    #[error(transparent)]
    Periods(#[from] PeriodRefusal),
    /// The text of terms of this number has no name.
    #[error("the terms {0} need a name")]
    TermsNoName(usize),
    /// Those of this number end before they start.
    #[error("the terms {0} end before they start")]
    TermsDays(usize),
    /// Those of this number allow no one, or too many.
    #[error("the terms {0} take 1 to {MAX_AT_ONCE} people at once")]
    TermsAtOnce(usize),
    /// The address of those of this number is not one of the web.
    #[error("the address of the terms {0} is not one of the web")]
    TermsAddress(usize),
    /// Two texts are controlling on the same day.
    #[error("the terms {0:?} and {1:?} are controlling at the same time")]
    TwoControlling(String, String),
    /// A list is too long.
    #[error("an agreement takes at most {1} of {0:?}")]
    TooMany(ListKind, usize),
    /// Somebody is named twice.
    #[error("somebody is named twice")]
    PersonTwice,
    /// Somebody named is not of the staff.
    #[error("somebody named has no account")]
    UnknownPerson,
    /// The vendor is not there.
    #[error("no such vendor")]
    UnknownVendor,
    /// A period names a contract that is not of the vendor.
    #[error("a period names a contract that is not of the vendor")]
    ContractOfAnother,
    /// An agreement is named twice.
    #[error("an agreement is named twice")]
    RelatedTwice,
    /// It is related to itself.
    #[error("an agreement is not related to itself")]
    RelatedToItself,
    /// A related agreement is not there.
    #[error("a related agreement is not there")]
    UnknownRelated,
    /// Packages are under it.
    #[error("{0} packages are under it")]
    HasPackages(u64),
    /// It has this many documents, which are deleted first (item 12).
    #[error("the agreement has {0} documents")]
    HasDocuments(u64),
}

/// An agreement as the pages show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agreement {
    /// Which.
    pub id: AgreementId,
    /// What the library says of it.
    pub details: AgreementDetails,
    /// The name of its vendor.
    pub vendor_name: Option<String>,
    /// The version, for a change.
    pub row_version: i64,
}

/// An agreement that names another, with what it says of it (item 11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelatedAgreement {
    /// The one that says it.
    pub id: AgreementId,
    /// Its name.
    pub name: String,
    /// What it is to the other.
    pub kind: RelationKind,
}

/// What a person asks of the list of agreements (item 15).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgreementQuery {
    /// Words of the name, of the vendor, or of the description.
    pub words: String,
    /// Only those that stand here.
    pub state: Option<AgreementState>,
    /// Where the page starts.
    pub offset: usize,
}

/// An agreement in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgreementLine {
    /// Which.
    pub id: AgreementId,
    /// Its name.
    pub name: String,
    /// The name of its vendor.
    pub vendor: Option<String>,
    /// What it is about; searched, and not shown in the list.
    pub description: String,
    /// Where it stands.
    pub state: AgreementState,
    /// The last day of its last period; `None` when it has none or never ends.
    pub ends_on: Option<Date>,
}

/// A page of the list of agreements.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgreementPage {
    /// How many there are in all.
    pub total: usize,
    /// Those of the page.
    pub lines: Vec<AgreementLine>,
}

/// The page that `query` asks for of `lines`, by name.
#[must_use]
pub fn page_of(mut lines: Vec<AgreementLine>, query: &AgreementQuery) -> AgreementPage {
    lines.retain(|line| {
        query.state.is_none_or(|state| state == line.state)
            && has_words(
                &query.words,
                &[
                    &line.name,
                    line.vendor.as_deref().unwrap_or_default(),
                    &line.description,
                ],
            )
    });
    lines.sort_by_cached_key(|line| (folded(&line.name), line.id));
    AgreementPage {
        total: lines.len(),
        lines: lines
            .into_iter()
            .skip(query.offset)
            .take(super::PAGE_SIZE)
            .collect(),
    }
}

/// Whether every word of `asked` is in one of `texts`, whatever the case and the accents.
pub(super) fn has_words(asked: &str, texts: &[&str]) -> bool {
    let said = texts
        .iter()
        .map(|text| folded(text))
        .collect::<Vec<_>>()
        .join(" ");
    folded(asked)
        .split_whitespace()
        .all(|word| said.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn named(name: &str) -> AgreementDetails {
        AgreementDetails {
            name: name.to_owned(),
            ..AgreementDetails::default()
        }
    }

    fn terms(name: &str, start: Option<Date>, end: Option<Date>) -> Terms {
        Terms {
            name: name.to_owned(),
            start,
            end,
            ..Terms::default()
        }
    }

    fn refused(details: &AgreementDetails) -> AgreementRefusal {
        details.checked(Some(AgreementId(1))).unwrap_err()
    }

    #[test]
    fn an_agreement_is_trimmed_and_needs_a_name() {
        let kept = named("  Base fictícia ").checked(None).unwrap();
        assert_eq!(kept.name, "Base fictícia");
        assert_eq!(refused(&named(" ")), AgreementRefusal::NoName);
        assert_eq!(
            refused(&named(&"x".repeat(MAX_NAME_CHARS + 1))),
            AgreementRefusal::Text(BadText {
                field: TextField::Name,
                most: MAX_NAME_CHARS
            })
        );
        let open = AgreementDetails {
            closed_because: "venceu".to_owned(),
            ..named("A")
        };
        assert_eq!(refused(&open), AgreementRefusal::ReasonNotClosed);
        let closed = AgreementDetails {
            state: AgreementState::Closed,
            ..open
        };
        assert!(closed.checked(None).is_ok());
    }

    #[test]
    fn only_one_text_is_controlling_on_a_day() {
        let with = |terms| AgreementDetails {
            terms,
            ..named("A")
        };
        let first = terms("2026", None, Some(date(2026, 12, 31)));
        let second = terms("2027", Some(date(2027, 1, 1)), None);
        assert!(
            with(vec![first.clone(), second.clone()])
                .checked(None)
                .is_ok()
        );
        let clash = terms("outro", Some(date(2027, 6, 1)), Some(date(2027, 6, 1)));
        assert_eq!(
            refused(&with(vec![first, second, clash.clone()])),
            AgreementRefusal::TwoControlling("2027".to_owned(), "outro".to_owned())
        );
        let past = Terms {
            role: TermsRole::Past,
            ..clash.clone()
        };
        assert!(with(vec![clash.clone(), past]).checked(None).is_ok());
        let odd = Terms {
            address: "ftp://exemplo".to_owned(),
            ..clash.clone()
        };
        assert_eq!(refused(&with(vec![odd])), AgreementRefusal::TermsAddress(1));
        let nobody = Terms {
            at_once: Some(0),
            ..clash
        };
        assert_eq!(
            refused(&with(vec![nobody])),
            AgreementRefusal::TermsAtOnce(1)
        );
    }

    #[test]
    fn people_and_agreements_are_named_once_and_never_itself() {
        let twice = AgreementDetails {
            people: vec![
                (StaffId(1), PersonRole::Responsible),
                (StaffId(1), PersonRole::TakesPart),
            ],
            ..named("A")
        };
        assert_eq!(refused(&twice), AgreementRefusal::PersonTwice);
        let own = AgreementDetails {
            related: vec![(AgreementId(1), RelationKind::Replaces)],
            ..named("A")
        };
        assert_eq!(refused(&own), AgreementRefusal::RelatedToItself);
        assert!(own.checked(Some(AgreementId(2))).is_ok());
    }

    #[test]
    fn the_list_is_found_by_words_whatever_the_accents() {
        let line = |id, name: &str, state| AgreementLine {
            id: AgreementId(id),
            name: name.to_owned(),
            vendor: Some("Editora Fictícia".to_owned()),
            description: String::new(),
            state,
            ends_on: None,
        };
        let lines = vec![
            line(1, "Periódicos", AgreementState::Active),
            line(2, "Ébooks", AgreementState::Closed),
        ];
        let ask = |words: &str, state| {
            let query = AgreementQuery {
                words: words.to_owned(),
                state,
                offset: 0,
            };
            let page = page_of(lines.clone(), &query);
            page.lines.iter().map(|line| line.id.0).collect::<Vec<_>>()
        };
        assert_eq!(ask("", None), [2, 1]);
        assert_eq!(ask("ficticia PERIODICOS", None), [1]);
        assert_eq!(ask("editora", Some(AgreementState::Closed)), [2]);
    }
}
