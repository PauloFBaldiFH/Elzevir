// SPDX-License-Identifier: GPL-3.0-or-later
//! A vendor's contract: its name, description and the days it is in force
//! (docs/specs/acquisitions/vendors.md, items 21 to 23).

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

/// Most characters of a contract's name, as Koha's `aqcontract.contractname`.
pub const MAX_CONTRACT_NAME: usize = 50;

/// Most characters of a contract's description.
pub const MAX_CONTRACT_DESCRIPTION: usize = 2_000;

/// A contract as staff filled it in; [`ContractDraft::checked`] makes it a [`Contract`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractDraft {
    /// Its name.
    pub name: String,
    /// What it covers.
    pub description: String,
    /// The first day in force, if typed.
    pub start: Option<Date>,
    /// The last day in force, if typed.
    pub end: Option<Date>,
}

/// A checked contract (item 21).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contract {
    /// Its name, 1 to 50 characters, trimmed.
    pub name: String,
    /// What it covers, up to 2,000 characters, trimmed.
    pub description: String,
    /// The first day in force.
    pub start: Date,
    /// The last day in force, not before `start`.
    pub end: Date,
}

/// Why a contract was refused (item 21).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum ContractRefusal {
    /// The name is empty once trimmed.
    #[error("the contract needs a name")]
    NameMissing,
    /// The name is longer than 50 characters.
    #[error("the contract's name takes at most 50 characters")]
    NameTooLong,
    /// The description is longer than 2,000 characters.
    #[error("the contract's description takes at most 2,000 characters")]
    DescriptionTooLong,
    /// No start day; Koha's code would take today.
    #[error("the contract needs a start day")]
    StartMissing,
    /// No end day; Koha's code would take today.
    #[error("the contract needs an end day")]
    EndMissing,
    /// The end day is before the start day.
    #[error("the contract ends before it starts")]
    EndBeforeStart,
}

impl ContractRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::NameMissing => "contract-error-name-missing",
            Self::NameTooLong => "contract-error-name-too-long",
            Self::DescriptionTooLong => "contract-error-description-too-long",
            Self::StartMissing => "contract-error-start-missing",
            Self::EndMissing => "contract-error-end-missing",
            Self::EndBeforeStart => "contract-error-end-before-start",
        }
    }
}

impl ContractDraft {
    /// The contract, trimmed and checked (item 21).
    ///
    /// Koha: `admin/aqcontract.pl` (`cud-add_validate`), whose form requires both days and
    /// refuses an end before the start; where its code fills a missing day with today,
    /// this refuses it.
    ///
    /// # Errors
    /// The first [`ContractRefusal`] found, in the form's order.
    pub fn checked(self) -> Result<Contract, ContractRefusal> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(ContractRefusal::NameMissing);
        }
        if name.chars().count() > MAX_CONTRACT_NAME {
            return Err(ContractRefusal::NameTooLong);
        }
        let description = self.description.trim();
        if description.chars().count() > MAX_CONTRACT_DESCRIPTION {
            return Err(ContractRefusal::DescriptionTooLong);
        }
        let start = self.start.ok_or(ContractRefusal::StartMissing)?;
        let end = self.end.ok_or(ContractRefusal::EndMissing)?;
        if end < start {
            return Err(ContractRefusal::EndBeforeStart);
        }
        Ok(Contract {
            name: name.to_owned(),
            description: description.to_owned(),
            start,
            end,
        })
    }
}

impl Contract {
    /// Whether the contract has ended on `today`: it is in force through its end day, in
    /// the library's time zone, which the caller's `today` is in (item 21).
    ///
    /// Koha: `C4::Contract::GetContracts` with `activeonly` keeps `contractenddate >=
    /// CURDATE()`.
    #[must_use]
    pub fn ended(&self, today: Date) -> bool {
        self.end < today
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn draft(name: &str, start: Option<Date>, end: Option<Date>) -> ContractDraft {
        ContractDraft {
            name: name.to_owned(),
            description: String::new(),
            start,
            end,
        }
    }

    #[test]
    fn a_contract_is_trimmed_and_needs_a_name_and_both_days_in_order() {
        let start = Some(date(2027, 1, 1));
        let end = Some(date(2027, 12, 31));
        let contract = ContractDraft {
            description: "  Periódicos 2027 ".to_owned(),
            ..draft("  Anual  ", start, end)
        }
        .checked()
        .unwrap();
        assert_eq!(contract.name, "Anual");
        assert_eq!(contract.description, "Periódicos 2027");
        let refused = |draft: ContractDraft| draft.checked().unwrap_err();
        assert_eq!(
            refused(draft(" ", start, end)),
            ContractRefusal::NameMissing
        );
        assert_eq!(
            refused(draft(&"n".repeat(51), start, end)),
            ContractRefusal::NameTooLong
        );
        assert!(draft(&"ñ".repeat(50), start, end).checked().is_ok());
        assert_eq!(
            refused(draft("A", None, end)),
            ContractRefusal::StartMissing
        );
        assert_eq!(
            refused(draft("A", start, None)),
            ContractRefusal::EndMissing
        );
        assert_eq!(
            refused(draft("A", end, start)),
            ContractRefusal::EndBeforeStart
        );
        assert!(
            draft("A", start, start).checked().is_ok(),
            "one day is enough"
        );
        let long = ContractDraft {
            description: "d".repeat(2_001),
            ..draft("A", start, end)
        };
        assert_eq!(refused(long), ContractRefusal::DescriptionTooLong);
    }

    #[test]
    fn a_contract_is_in_force_through_its_end_day() {
        let contract = draft("A", Some(date(2027, 1, 1)), Some(date(2027, 6, 30)))
            .checked()
            .unwrap();
        assert!(!contract.ended(date(2027, 6, 30)));
        assert!(contract.ended(date(2027, 7, 1)));
        assert!(
            !contract.ended(date(2026, 12, 1)),
            "not started is not ended"
        );
    }
}
