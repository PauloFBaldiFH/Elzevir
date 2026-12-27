// SPDX-License-Identifier: GPL-3.0-or-later
//! The desk exception: the permission to go past a rule that the block matrix sends to an
//! exception, and the library's register of reasons for one
//! (docs/specs/circulation/desk-exceptions.md).

use elzevir_domain::withdrawal::WithdrawalBlock;
use serde::{Deserialize, Serialize};

use crate::staff::StaffId;

/// Most characters of a reason's name.
pub const MAX_REASON_CHARS: usize = 100;

/// Most characters of what the desk writes about an exception.
pub const MAX_NOTE_CHARS: usize = 500;

/// A desk exception: the staff account with the permission goes past what the block matrix
/// sends to an exception, with a reason (docs/specs/circulation/desk-exceptions.md,
/// items 11 to 14). The audit entry of the operation keeps it, with the account and the
/// time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskException {
    /// The reason from the register, with its name as the desk showed it: required while
    /// the register offers any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<GivenReason>,
    /// What the desk wrote: required while the register offers no reason, else optional.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// The account that authorized this one operation at the desk of another, with its own
    /// password (item 39); nobody when the account that operates holds the permission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorized_by: Option<Authorizer>,
}

/// The staff account that authorized an exception on the spot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Authorizer {
    /// Which account.
    pub id: StaffId,
    /// Its login, as the History says it.
    pub login: String,
}

/// A reason of the register, as the exception gave it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GivenReason {
    /// Which reason.
    pub id: ExceptionReasonId,
    /// Its name when the exception was opened.
    pub name: String,
}

/// Why an exception's reason was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DeskExceptionRefusal {
    /// The register offers reasons, and the exception chose none.
    #[error("the exception needs one of the library's reasons")]
    ReasonRequired,
    /// The reason is not one the register offers, or not by that name.
    #[error("the reason is not offered")]
    UnknownReason,
    /// The register offers no reason, and the exception wrote none.
    #[error("the exception needs a written reason")]
    NoteRequired,
    /// The note is longer than [`MAX_NOTE_CHARS`].
    #[error("the note is longer than {MAX_NOTE_CHARS} characters")]
    NoteTooLong,
}

impl DeskExceptionRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::ReasonRequired => "desk-exception-error-reason",
            Self::UnknownReason => "desk-exception-error-unknown",
            Self::NoteRequired => "desk-exception-error-note",
            Self::NoteTooLong => "desk-exception-error-note-long",
        }
    }
}

impl DeskException {
    /// Checks the exception against the reasons the register `offered` (items 12 and 13).
    ///
    /// # Errors
    /// [`DeskExceptionRefusal`] for a missing, unknown or too long reason.
    pub fn check(&self, offered: &[ExceptionReason]) -> Result<(), DeskExceptionRefusal> {
        if self.note.chars().count() > MAX_NOTE_CHARS {
            return Err(DeskExceptionRefusal::NoteTooLong);
        }
        let offers = offered.iter().any(|reason| !reason.retired);
        match &self.reason {
            Some(given) => offered
                .iter()
                .any(|reason| !reason.retired && reason.id == given.id && reason.name == given.name)
                .then_some(())
                .ok_or(DeskExceptionRefusal::UnknownReason),
            None if offers => Err(DeskExceptionRefusal::ReasonRequired),
            None if self.note.trim().is_empty() => Err(DeskExceptionRefusal::NoteRequired),
            None => Ok(()),
        }
    }
}

/// An exception reason of the library's register.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ExceptionReasonId(pub i64);

/// A reason as the library named it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExceptionReason {
    /// Which reason.
    pub id: ExceptionReasonId,
    /// Its name, as the desk and the History show it.
    pub name: String,
    /// Whether the desk no longer offers it (item 5).
    pub retired: bool,
}

/// A change to the register of exception reasons (desk-exceptions.md, item 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExceptionReasonChange {
    /// A new reason.
    Add {
        /// Its name.
        name: String,
    },
    /// Another name for a reason; the exceptions that gave it show the new name.
    Rename {
        /// The reason.
        id: ExceptionReasonId,
        /// Its new name.
        name: String,
    },
    /// The desk no longer offers the reason. It stays in the register, so that the
    /// exceptions that gave it keep its name (item 5).
    Retire {
        /// The reason.
        id: ExceptionReasonId,
        /// Its name, as the page showed it: the History names what was retired, and a
        /// reason renamed since the page was read is not retired by mistake.
        name: String,
    },
}

impl ExceptionReasonChange {
    /// The kind recorded in `audit_log`, under the circulation choices.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add { .. } => "circulation_settings.add_exception_reason",
            Self::Rename { .. } => "circulation_settings.rename_exception_reason",
            Self::Retire { .. } => "circulation_settings.retire_exception_reason",
        }
    }

    /// The name the change gives or retires.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Add { name } | Self::Rename { name, .. } | Self::Retire { name, .. } => name,
        }
    }

    /// The change as stored: the name trimmed.
    ///
    /// # Errors
    ///
    /// [`ExceptionReasonRefusal::BadName`] for an empty name or one longer than
    /// [`MAX_REASON_CHARS`].
    pub fn checked(self) -> Result<Self, ExceptionReasonRefusal> {
        let named = |name: &str| {
            let name = name.trim();
            if name.is_empty() || name.chars().count() > MAX_REASON_CHARS {
                Err(ExceptionReasonRefusal::BadName)
            } else {
                Ok(name.to_owned())
            }
        };
        Ok(match self {
            Self::Add { name } => Self::Add {
                name: named(&name)?,
            },
            Self::Rename { id, name } => Self::Rename {
                id,
                name: named(&name)?,
            },
            Self::Retire { id, name } => Self::Retire {
                id,
                name: named(&name)?,
            },
        })
    }
}

/// Why a change to the register was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ExceptionReasonRefusal {
    /// The name is empty or longer than [`MAX_REASON_CHARS`].
    #[error("a reason needs a name of 1 to {MAX_REASON_CHARS} characters")]
    BadName,
    /// Another reason the desk offers has this name, ignoring case.
    #[error("another reason has this name")]
    Taken,
    /// No reason the desk offers has this id.
    #[error("no such reason")]
    Unknown,
}

impl ExceptionReasonRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::BadName => "exception-reasons-error-name",
            Self::Taken => "exception-reasons-error-taken",
            Self::Unknown => "exception-reasons-error-unknown",
        }
    }
}

/// What the desk does in a situation of the block matrix
/// (docs/specs/circulation/desk-exceptions.md, item 19).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatrixAnswer {
    /// Refused, with no way past it at the desk.
    Blocks,
    /// Only an account with the desk exception permission goes past it, with a reason.
    NeedsException,
    /// Anyone at the desk goes past it with one more gesture.
    AsksToConfirm,
    /// The operation goes on and the screen shows the alert.
    OnlyWarns,
    /// The situation does not stop the operation.
    Allows,
}

/// A situation of the block matrix this wave covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatrixSituation {
    /// A debt over the checkout limit (Koha: `AllowFineOverride`).
    DebtOverLimit,
    /// A debt at or under the checkout limit (Koha: `AllFinesNeedOverride`).
    DebtUnderLimit,
    /// The patron has as many loans as the rules allow (Koha: `AllowTooManyOverride`).
    LoanLimit,
    /// The Item is not for loan (Koha: `AllowNotForLoanOverride`).
    NotForLoan,
    /// The Item is marked lost (Koha: `IssueLostItem`).
    LostItem,
    /// An overdue loan at renewal (Koha: `OverduesBlockRenewing`).
    OverdueAtRenewal,
    /// The Item is on loan to another patron (Koha: `AutoReturnCheckedOutItems`).
    OnLoanToAnother,
    /// The patron has another copy of the title (Koha: `AllowMultipleIssuesOnABiblio`).
    TitleOnLoan,
    /// The Item is held for another patron (Koha: `AllowHoldCheckoutOverride`).
    HeldForAnother,
    /// A patron with overdue loans at checkout (Koha: `OverduesBlockCirc`).
    OverdueAtCheckout,
    /// A title the patron had before (Koha: `CheckPrevCheckout`).
    HadBefore,
    /// A patron younger than the audience of the Work (Koha: `AgeRestrictionMarker` and
    /// `AgeRestrictionOverride`).
    TooYoung,
    /// A suspended or restricted patron at renewal (Koha: `RestrictionBlockRenewing`).
    RestrictedAtRenewal,
    /// A withdrawn Item at check-in (Koha: `BlockReturnOfWithdrawnItems`).
    WithdrawnAtCheckin,
    /// A lost Item at check-in (Koha: `BlockReturnOfLostItems`).
    LostAtCheckin,
    /// Withdrawing an Item on loan (Koha: `PreventWithdrawingItemsStatus`, `checkedout`).
    WithdrawnOnLoan,
    /// Withdrawing an Item in transit (Koha: `PreventWithdrawingItemsStatus`, `intransit`).
    WithdrawnInTransit,
    /// The rules refuse a hold the staff place (Koha: `AllowHoldPolicyOverride`).
    HoldRefused,
    /// A loan renewed as often as the rules allow, or asked to renew before its earliest date
    /// (Koha: `AllowRenewalLimitOverride`).
    RenewalLimit,
    /// A renewal for a patron who owes more than the renewal limit (Koha:
    /// `AllowFineOverrideRenewing`).
    DebtAtRenewal,
    /// A renewal of an Item a hold waits for (Koha: `AllowRenewalOnHoldOverride`).
    HeldAtRenewal,
}

/// One row of the block matrix: the situation, the desk's answer in force, the answers the
/// library may choose from, and the choice that holds it, with where its value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatrixRow {
    /// The situation.
    pub situation: MatrixSituation,
    /// The answer in force.
    pub answer: MatrixAnswer,
    /// The answers the row may take, the first being Koha's.
    pub offered: &'static [MatrixAnswer],
    /// The choice that holds the answer.
    pub choice: crate::circulation_settings::ChoiceKey,
    /// Where the value in force comes from.
    pub source: elzevir_domain::policy::Source,
    /// For the overdue row, which loans it stops: every loan of the patron or the overdue
    /// one; `None` for the other rows.
    pub reach: Option<elzevir_domain::renewal::OverduesBlockRenewing>,
}

/// The answer of a row Koha lets through or not: through an exception, or not at all.
const fn exception_or_block(allowed: bool) -> MatrixAnswer {
    if allowed {
        MatrixAnswer::NeedsException
    } else {
        MatrixAnswer::Blocks
    }
}

/// A row whose answer holds for every loan the situation finds.
const fn row(
    situation: MatrixSituation,
    answer: MatrixAnswer,
    offered: &'static [MatrixAnswer],
    choice: crate::circulation_settings::ChoiceKey,
    source: elzevir_domain::policy::Source,
) -> MatrixRow {
    MatrixRow {
        situation,
        answer,
        offered,
        choice,
        source,
        reach: None,
    }
}

/// The answer of a check-in row: it refuses the return, or takes it and says so.
const fn block_or_warning(blocks: bool) -> MatrixAnswer {
    if blocks {
        MatrixAnswer::Blocks
    } else {
        MatrixAnswer::OnlyWarns
    }
}

/// The row of a lost Item at checkout.
const fn lost_item_row(policy: &elzevir_domain::policy::CirculationPolicy) -> MatrixRow {
    use crate::circulation_settings::ChoiceKey;
    use elzevir_domain::checkout::LostItemCheckout;
    let lost = policy.lost_item_checkout();
    row(
        MatrixSituation::LostItem,
        match lost.value {
            LostItemCheckout::Confirm => MatrixAnswer::AsksToConfirm,
            LostItemCheckout::Alert => MatrixAnswer::OnlyWarns,
            LostItemCheckout::Nothing => MatrixAnswer::Allows,
        },
        &[
            MatrixAnswer::OnlyWarns,
            MatrixAnswer::AsksToConfirm,
            MatrixAnswer::Allows,
        ],
        ChoiceKey::LostItemCheckout,
        lost.source,
    )
}

/// The row of an overdue loan at renewal, with how far the choice reaches.
const fn overdue_renewal_row(policy: &elzevir_domain::policy::CirculationPolicy) -> MatrixRow {
    use crate::circulation_settings::ChoiceKey;
    use elzevir_domain::renewal::OverduesBlockRenewing;
    let overdue = policy.overdues_block_renewing();
    MatrixRow {
        situation: MatrixSituation::OverdueAtRenewal,
        answer: match overdue.value {
            OverduesBlockRenewing::Allow => MatrixAnswer::Allows,
            OverduesBlockRenewing::Block | OverduesBlockRenewing::BlockItem => {
                MatrixAnswer::NeedsException
            }
        },
        offered: &[MatrixAnswer::Allows, MatrixAnswer::NeedsException],
        choice: ChoiceKey::OverduesBlockRenewing,
        source: overdue.source,
        reach: Some(overdue.value),
    }
}

/// The row of a patron who already has another copy of the title.
const fn several_copies_row(policy: &elzevir_domain::policy::CirculationPolicy) -> MatrixRow {
    use crate::circulation_settings::ChoiceKey;
    let several = policy.allow_several_copies();
    row(
        MatrixSituation::TitleOnLoan,
        if several.value {
            MatrixAnswer::Allows
        } else {
            MatrixAnswer::AsksToConfirm
        },
        &[MatrixAnswer::Allows, MatrixAnswer::AsksToConfirm],
        ChoiceKey::AllowSeveralCopies,
        several.source,
    )
}

/// The row of an Item held for another patron.
const fn held_item_row(policy: &elzevir_domain::policy::CirculationPolicy) -> MatrixRow {
    let held = policy.allow_held_item_checkout();
    row(
        MatrixSituation::HeldForAnother,
        if held.value {
            MatrixAnswer::AsksToConfirm
        } else {
            MatrixAnswer::Blocks
        },
        &[MatrixAnswer::AsksToConfirm, MatrixAnswer::Blocks],
        crate::circulation_settings::ChoiceKey::AllowHeldItemCheckout,
        held.source,
    )
}

/// The row of withdrawing an Item in a `status` the library may keep from it.
const fn withdrawal_row(
    policy: &elzevir_domain::policy::CirculationPolicy,
    situation: MatrixSituation,
    status: WithdrawalBlock,
) -> MatrixRow {
    let blocks = policy.block_withdrawing_when();
    row(
        situation,
        if blocks.value.contains(status) {
            MatrixAnswer::Blocks
        } else {
            MatrixAnswer::Allows
        },
        &[MatrixAnswer::Allows, MatrixAnswer::Blocks],
        crate::circulation_settings::ChoiceKey::BlockWithdrawingWhen,
        blocks.source,
    )
}

/// The row of a patron with overdue loans at checkout.
const fn overdue_checkout_row(policy: &elzevir_domain::policy::CirculationPolicy) -> MatrixRow {
    use crate::circulation_settings::ChoiceKey;
    use elzevir_domain::checkout::OverduesBlockCheckout;
    let late = policy.overdues_block_checkout();
    row(
        MatrixSituation::OverdueAtCheckout,
        match late.value {
            OverduesBlockCheckout::Allow => MatrixAnswer::Allows,
            OverduesBlockCheckout::Confirm => MatrixAnswer::AsksToConfirm,
            OverduesBlockCheckout::Block => MatrixAnswer::Blocks,
        },
        &[
            MatrixAnswer::Allows,
            MatrixAnswer::AsksToConfirm,
            MatrixAnswer::Blocks,
        ],
        ChoiceKey::OverduesBlockCheckout,
        late.source,
    )
}

/// The row of a patron younger than the audience of the Work.
const fn too_young_row(policy: &elzevir_domain::policy::CirculationPolicy) -> MatrixRow {
    use elzevir_domain::audience::YoungerThanAudience;
    let young = policy.younger_than_audience();
    row(
        MatrixSituation::TooYoung,
        match young.value {
            YoungerThanAudience::Allow => MatrixAnswer::Allows,
            YoungerThanAudience::Confirm => MatrixAnswer::AsksToConfirm,
            YoungerThanAudience::Block => MatrixAnswer::Blocks,
        },
        &[
            MatrixAnswer::Allows,
            MatrixAnswer::AsksToConfirm,
            MatrixAnswer::Blocks,
        ],
        crate::circulation_settings::ChoiceKey::YoungerThanAudience,
        young.source,
    )
}

/// The row of a title the patron had before.
const fn had_before_row(policy: &elzevir_domain::policy::CirculationPolicy) -> MatrixRow {
    use elzevir_domain::previous_loan::AskPreviousLoan;
    let asks = policy.ask_previous_loan();
    row(
        MatrixSituation::HadBefore,
        match asks.value {
            AskPreviousLoan::Never => MatrixAnswer::Allows,
            AskPreviousLoan::Always => MatrixAnswer::AsksToConfirm,
        },
        &[MatrixAnswer::Allows, MatrixAnswer::AsksToConfirm],
        crate::circulation_settings::ChoiceKey::AskPreviousLoan,
        asks.source,
    )
}

/// The rows of the block matrix, read from the policy in force (item 19). The answers are
/// those the desk gives: the server applies the same choices at the desk, and the OPAC and
/// SIP2 never open an exception (item 3).
#[must_use]
pub const fn block_matrix(policy: &elzevir_domain::policy::CirculationPolicy) -> [MatrixRow; 21] {
    use crate::circulation_settings::ChoiceKey;
    let over = policy.allow_fine_override();
    let under = policy.all_fines_need_override();
    let limit = policy.allow_too_many_override();
    let not_for_loan = policy.allow_not_for_loan_override();
    let auto_return = policy.auto_return_checked_out();
    let withdrawn = policy.block_withdrawn_returns();
    let lost_back = policy.block_lost_returns();
    [
        row(
            MatrixSituation::DebtOverLimit,
            exception_or_block(over.value),
            &[MatrixAnswer::Blocks, MatrixAnswer::NeedsException],
            ChoiceKey::AllowFineOverride,
            over.source,
        ),
        row(
            MatrixSituation::DebtUnderLimit,
            if under.value {
                MatrixAnswer::AsksToConfirm
            } else {
                MatrixAnswer::OnlyWarns
            },
            &[MatrixAnswer::AsksToConfirm, MatrixAnswer::OnlyWarns],
            ChoiceKey::AllFinesNeedOverride,
            under.source,
        ),
        row(
            MatrixSituation::LoanLimit,
            exception_or_block(limit.value),
            &[MatrixAnswer::NeedsException, MatrixAnswer::Blocks],
            ChoiceKey::AllowTooManyOverride,
            limit.source,
        ),
        row(
            MatrixSituation::NotForLoan,
            exception_or_block(not_for_loan.value),
            &[MatrixAnswer::Blocks, MatrixAnswer::NeedsException],
            ChoiceKey::AllowNotForLoanOverride,
            not_for_loan.source,
        ),
        lost_item_row(policy),
        overdue_renewal_row(policy),
        row(
            MatrixSituation::OnLoanToAnother,
            if auto_return.value {
                MatrixAnswer::OnlyWarns
            } else {
                MatrixAnswer::AsksToConfirm
            },
            &[MatrixAnswer::AsksToConfirm, MatrixAnswer::OnlyWarns],
            ChoiceKey::AutoReturnCheckedOut,
            auto_return.source,
        ),
        several_copies_row(policy),
        held_item_row(policy),
        overdue_checkout_row(policy),
        too_young_row(policy),
        had_before_row(policy),
        restricted_renewal_row(policy),
        row(
            MatrixSituation::WithdrawnAtCheckin,
            block_or_warning(withdrawn.value),
            &[MatrixAnswer::Blocks, MatrixAnswer::OnlyWarns],
            ChoiceKey::BlockWithdrawnReturns,
            withdrawn.source,
        ),
        row(
            MatrixSituation::LostAtCheckin,
            block_or_warning(lost_back.value),
            &[MatrixAnswer::OnlyWarns, MatrixAnswer::Blocks],
            ChoiceKey::BlockLostReturns,
            lost_back.source,
        ),
        withdrawal_row(
            policy,
            MatrixSituation::WithdrawnOnLoan,
            WithdrawalBlock::OnLoan,
        ),
        withdrawal_row(
            policy,
            MatrixSituation::WithdrawnInTransit,
            WithdrawalBlock::InTransit,
        ),
        refused_hold_row(policy),
        renewal_row(policy, MatrixSituation::RenewalLimit),
        renewal_row(policy, MatrixSituation::DebtAtRenewal),
        renewal_row(policy, MatrixSituation::HeldAtRenewal),
    ]
}

/// A reason against a renewal that the library may let an exception pass (items 44 and 45).
const fn renewal_row(
    policy: &elzevir_domain::policy::CirculationPolicy,
    situation: MatrixSituation,
) -> MatrixRow {
    use crate::circulation_settings::ChoiceKey;
    let (choice, opened) = match situation {
        MatrixSituation::DebtAtRenewal => (
            ChoiceKey::AllowRenewalDebtOverride,
            policy.allow_renewal_debt_override(),
        ),
        MatrixSituation::HeldAtRenewal => (
            ChoiceKey::AllowRenewalOnHoldOverride,
            policy.allow_renewal_on_hold_override(),
        ),
        _ => (
            ChoiceKey::AllowRenewalLimitOverride,
            policy.allow_renewal_limit_override(),
        ),
    };
    row(
        situation,
        exception_or_block(opened.value),
        &[MatrixAnswer::Blocks, MatrixAnswer::NeedsException],
        choice,
        opened.source,
    )
}

/// The row of a suspended or restricted patron at a renewal: where the restriction stops it,
/// the exception that passes the limits passes it too (item 44).
const fn restricted_renewal_row(policy: &elzevir_domain::policy::CirculationPolicy) -> MatrixRow {
    let restricted = policy.restriction_blocks_renewing();
    row(
        MatrixSituation::RestrictedAtRenewal,
        if restricted.value {
            exception_or_block(policy.allow_renewal_limit_override().value)
        } else {
            MatrixAnswer::Allows
        },
        &[
            MatrixAnswer::Allows,
            MatrixAnswer::Blocks,
            MatrixAnswer::NeedsException,
        ],
        crate::circulation_settings::ChoiceKey::RestrictionBlocksRenewing,
        restricted.source,
    )
}

/// A hold the rules refuse (item 37).
const fn refused_hold_row(policy: &elzevir_domain::policy::CirculationPolicy) -> MatrixRow {
    let holds = policy.allow_hold_policy_override();
    row(
        MatrixSituation::HoldRefused,
        exception_or_block(holds.value),
        &[MatrixAnswer::Blocks, MatrixAnswer::NeedsException],
        crate::circulation_settings::ChoiceKey::AllowHoldPolicyOverride,
        holds.source,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Koha's defaults block a debt over the limit, ask to confirm one under it, lend past
    /// the loan limit through an exception, block what is not for loan, warn about what is
    /// lost and renew what is overdue; the library's values move each row to its other answer.
    #[test]
    fn the_matrix_reads_each_row_from_its_choice() {
        use elzevir_domain::checkout::LostItemCheckout;
        use elzevir_domain::policy::{CirculationFile, CirculationPolicy, CirculationRow, Source};
        use elzevir_domain::renewal::OverduesBlockRenewing;
        use elzevir_domain::withdrawal::WithdrawalBlocks;
        let answers = |policy: &CirculationPolicy| block_matrix(policy).map(|row| row.answer);
        assert_eq!(
            answers(&CirculationPolicy::koha_defaults()),
            [
                MatrixAnswer::Blocks,
                MatrixAnswer::AsksToConfirm,
                MatrixAnswer::NeedsException,
                MatrixAnswer::Blocks,
                MatrixAnswer::OnlyWarns,
                MatrixAnswer::Allows,
                MatrixAnswer::AsksToConfirm,
                MatrixAnswer::Allows,
                MatrixAnswer::AsksToConfirm,
                MatrixAnswer::Allows,
                MatrixAnswer::Allows,
                MatrixAnswer::Allows,
                MatrixAnswer::Allows,
                MatrixAnswer::Blocks,
                MatrixAnswer::OnlyWarns,
                MatrixAnswer::Allows,
                MatrixAnswer::Allows,
                MatrixAnswer::Blocks,
                MatrixAnswer::Blocks,
                MatrixAnswer::Blocks,
                MatrixAnswer::Blocks
            ]
        );
        let row = CirculationRow {
            allow_fine_override: Some(true),
            all_fines_need_override: Some(false),
            allow_too_many_override: Some(false),
            allow_not_for_loan_override: Some(true),
            allow_hold_policy_override: Some(true),
            allow_renewal_limit_override: Some(true),
            allow_renewal_debt_override: Some(true),
            allow_renewal_on_hold_override: Some(true),
            lost_item_checkout: Some(LostItemCheckout::Confirm),
            overdues_block_checkout: Some(elzevir_domain::checkout::OverduesBlockCheckout::Block),
            restriction_blocks_renewing: Some(true),
            auto_return_checked_out: Some(true),
            allow_several_copies: Some(false),
            allow_held_item_checkout: Some(false),
            block_withdrawn_returns: Some(false),
            block_lost_returns: Some(true),
            block_withdrawing_when: Some(WithdrawalBlocks::NONE.with(WithdrawalBlock::InTransit)),
            overdues_block_renewing: Some(OverduesBlockRenewing::BlockItem),
            younger_than_audience: Some(elzevir_domain::audience::YoungerThanAudience::Block),
            ask_previous_loan: Some(elzevir_domain::previous_loan::AskPreviousLoan::Always),
            row_version: 4,
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        assert_eq!(
            answers(&policy),
            [
                MatrixAnswer::NeedsException,
                MatrixAnswer::OnlyWarns,
                MatrixAnswer::Blocks,
                MatrixAnswer::NeedsException,
                MatrixAnswer::AsksToConfirm,
                MatrixAnswer::NeedsException,
                MatrixAnswer::OnlyWarns,
                MatrixAnswer::AsksToConfirm,
                MatrixAnswer::Blocks,
                MatrixAnswer::Blocks,
                MatrixAnswer::Blocks,
                MatrixAnswer::AsksToConfirm,
                MatrixAnswer::NeedsException,
                MatrixAnswer::OnlyWarns,
                MatrixAnswer::Blocks,
                MatrixAnswer::Allows,
                MatrixAnswer::Blocks,
                MatrixAnswer::NeedsException,
                MatrixAnswer::NeedsException,
                MatrixAnswer::NeedsException,
                MatrixAnswer::NeedsException
            ]
        );
        for row in block_matrix(&policy) {
            assert_eq!(row.source, Source::Institution { row_version: 4 });
            assert!(row.offered.contains(&row.answer));
        }
        assert_eq!(
            block_matrix(&policy)[5].reach,
            Some(OverduesBlockRenewing::BlockItem)
        );
    }

    #[test]
    fn an_exception_gives_a_reason_of_the_register_or_writes_one() {
        let reason = |id, name: &str, retired| ExceptionReason {
            id: ExceptionReasonId(id),
            name: name.to_owned(),
            retired,
        };
        let given = |id, name: &str| GivenReason {
            id: ExceptionReasonId(id),
            name: name.to_owned(),
        };
        let exception = |reason: Option<GivenReason>, note: &str| DeskException {
            reason,
            note: note.to_owned(),
            authorized_by: None,
        };
        let offered = [reason(1, "Old", true), reason(2, "Course reading", false)];
        assert_eq!(
            exception(None, "a note").check(&offered),
            Err(DeskExceptionRefusal::ReasonRequired)
        );
        assert_eq!(
            exception(Some(given(2, "Course reading")), "").check(&offered),
            Ok(())
        );
        // A retired reason, or one renamed since the page was read, is not offered.
        for stale in [given(1, "Old"), given(2, "Course")] {
            assert_eq!(
                exception(Some(stale), "").check(&offered),
                Err(DeskExceptionRefusal::UnknownReason)
            );
        }
        // With nothing offered, the desk writes the reason.
        let retired = [reason(1, "Old", true)];
        assert_eq!(
            exception(None, "  ").check(&retired),
            Err(DeskExceptionRefusal::NoteRequired)
        );
        assert_eq!(exception(None, "Course reading").check(&[]), Ok(()));
        assert_eq!(
            exception(None, &"x".repeat(MAX_NOTE_CHARS + 1)).check(&[]),
            Err(DeskExceptionRefusal::NoteTooLong)
        );
    }

    #[test]
    fn names_are_trimmed_and_bounded() {
        let add = |name: &str| {
            ExceptionReasonChange::Add {
                name: name.to_owned(),
            }
            .checked()
        };
        assert_eq!(
            add("  Course reading "),
            Ok(ExceptionReasonChange::Add {
                name: "Course reading".to_owned()
            })
        );
        assert_eq!(add(" \t "), Err(ExceptionReasonRefusal::BadName));
        assert!(add(&"x".repeat(MAX_REASON_CHARS)).is_ok());
        assert_eq!(
            add(&"é".repeat(MAX_REASON_CHARS + 1)),
            Err(ExceptionReasonRefusal::BadName)
        );
        let rename = ExceptionReasonChange::Rename {
            id: ExceptionReasonId(2),
            name: String::new(),
        };
        assert_eq!(rename.checked(), Err(ExceptionReasonRefusal::BadName));
        let retire = |name: &str| ExceptionReasonChange::Retire {
            id: ExceptionReasonId(3),
            name: name.to_owned(),
        };
        assert_eq!(retire(" Old ").checked(), Ok(retire("Old")));
    }

    #[test]
    fn a_change_is_logged_by_its_variant() {
        let change = ExceptionReasonChange::Retire {
            id: ExceptionReasonId(4),
            name: "Old".to_owned(),
        };
        let json = serde_json::to_string(&change).unwrap();
        assert_eq!(json, r#"{"Retire":{"id":4,"name":"Old"}}"#);
        assert_eq!(
            change.kind(),
            "circulation_settings.retire_exception_reason"
        );
        assert_eq!(
            serde_json::from_str::<ExceptionReasonChange>(&json).unwrap(),
            change
        );
    }
}
