// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron renewing their own enrolment from their account
//! (docs/specs/circulation/self-renewal.md).

use elzevir_domain::catalog::Money;
use elzevir_domain::patron::{EnrolmentRenewalBase, PatronId};
use elzevir_domain::self_renewal::{SelfRenewal, SelfRenewalBlock};
use jiff::Zoned;
use jiff::civil::Date;

use crate::patron_account::PatronAccountError;
use crate::patrons::PatronRefusal;

/// What the patron reads before renewing (item 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnRenewal {
    /// The last day of the enrolment now.
    pub expires: Date,
    /// The last day once renewed today; none when the category's period gives no day.
    pub renewed: Option<Date>,
    /// The first and the last day the patron may renew.
    pub window: (Date, Date),
    /// The rule of the patron's category.
    pub rule: SelfRenewal,
    /// Why the patron cannot renew now, if they cannot.
    pub block: Option<SelfRenewalBlock>,
    /// What renewing costs, when it does (enrolment-fee.md, item 12).
    pub fee: Option<Money>,
    /// The e-mail address the library has.
    pub email: Option<String>,
    /// The phone.
    pub phone: Option<String>,
    /// The address.
    pub address: Option<String>,
}

/// The patron's own enrolment, as the OPAC reads and renews it.
pub trait OwnEnrolments: Send + Sync {
    /// What `patron` may do on `today`; `None` for a patron who is gone or anonymized.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn own_renewal(
        &self,
        patron: PatronId,
        today: Date,
        base: EnrolmentRenewalBase,
    ) -> Result<Option<OwnRenewal>, PatronAccountError>;

    /// Renews the enrolment through `patrons.renew_own_enrolment`, with no staff actor, and
    /// queues the message that confirms it, to the patron's phone too when the library has a
    /// channel to it (the second of `now`); the new last day.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails; the inner [`PatronRefusal`] when the
    /// patron cannot renew now, or is gone.
    fn renew_own(
        &self,
        patron: PatronId,
        now: (&Zoned, bool),
        base: EnrolmentRenewalBase,
    ) -> Result<Result<Date, PatronRefusal>, PatronAccountError>;
}

/// Fluent key of what the patron reads: the fact, and that the library can help.
#[must_use]
pub const fn message_key(block: SelfRenewalBlock) -> &'static str {
    match block {
        SelfRenewalBlock::NotOffered => "opac-self-renewal-not-offered",
        SelfRenewalBlock::Restricted => "opac-self-renewal-restricted",
        SelfRenewalBlock::TooEarly(_) => "opac-self-renewal-early",
        SelfRenewalBlock::TooLate(_) => "opac-self-renewal-late",
        SelfRenewalBlock::Debt { .. } => "opac-self-renewal-debt",
        SelfRenewalBlock::NoLaterDay => "opac-self-renewal-no-later-day",
    }
}
