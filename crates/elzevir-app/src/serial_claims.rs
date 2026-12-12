// SPDX-License-Identifier: GPL-3.0-or-later
//! Claiming late and missing issues from the vendor (docs/specs/serials/late-issues.md,
//! items 10 to 21): which vendors and issues can be claimed, who the claim goes to, and
//! what the writer records once the e-mail went.

use elzevir_domain::notice_text::{NoticeText, fill};
use elzevir_domain::serial::receiving::is_claimable;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::notices::MailNowError;
use crate::serial_issues::{Issue, IssueId, IssueRefusal, IssuesError, LateNumbering};
use crate::serials::PatternId;
use crate::subscriptions::{SubscriptionId, SubscriptionLanguage};
use crate::vendors::{StoredVendor, VendorId};

/// The most issues one claim names (item 16).
pub const MAX_CLAIMED: usize = 1_000;

/// A vendor with issues to claim, as the claims page offers it (item 11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimVendor {
    /// The vendor.
    pub vendor: VendorId,
    /// Its name.
    pub name: String,
    /// How many of its issues can be claimed today.
    pub issues: usize,
}

/// One issue the claims page lists (item 17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimLine {
    /// The issue as stored.
    pub issue: Issue,
    /// Its subscription.
    pub subscription: SubscriptionId,
    /// The subscription's numbering pattern, to read a number staff did not type.
    pub pattern: PatternId,
    /// The subscription's language, for the same.
    pub language: Option<SubscriptionLanguage>,
    /// The subscription's first issue date, which numbers an issue with neither a
    /// published nor a planned date (receiving.md, item 16).
    pub first_issue: Date,
    /// The title of the subscription's Instance.
    pub title: String,
    /// Its ISSNs, as written.
    pub issns: Vec<String>,
    /// The name of the subscription's library.
    pub branch: String,
    /// How many times the issue was claimed (Koha: `claims_count`).
    pub claims: u32,
    /// The day of its last claim (Koha: `claimdate`).
    pub claimed_on: Option<Date>,
}

/// Why a claim cannot be prepared or recorded (items 12 and 16).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum ClaimRefusal {
    /// No such vendor.
    #[error("no such vendor")]
    UnknownVendor,
    /// The vendor has no contact that receives serial claims (Koha: `no_email`).
    #[error("the vendor has no contact for serial claims")]
    NoClaimsContact,
    /// The issue belongs to a subscription of another vendor, or of none.
    #[error("the issue is not the vendor's")]
    OtherVendor(IssueId),
    /// The issue cannot be claimed today (item 10).
    #[error("the issue cannot be claimed")]
    NotClaimable(IssueId),
    /// More than [`MAX_CLAIMED`] issues.
    #[error("too many issues in one claim")]
    TooMany,
}

impl ClaimRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::UnknownVendor => "claim-error-unknown-vendor",
            Self::NoClaimsContact => "claim-error-no-contact",
            Self::OtherVendor(_) => "claim-error-other-vendor",
            Self::NotClaimable(_) => "claim-error-not-claimable",
            Self::TooMany => "claim-error-too-many",
        }
    }
}

/// Who a claim goes to (item 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipient {
    /// The contact's name; empty when it has none.
    pub name: String,
    /// The contact's address.
    pub email: String,
}

/// A claim ready to send: the vendor, its recipients and the issues, in the order the
/// page listed them (items 12 and 16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedClaim {
    /// The vendor.
    pub vendor: VendorId,
    /// The vendor's name.
    pub vendor_name: String,
    /// The contact the e-mail goes to.
    pub to: Recipient,
    /// The other contacts that receive claims, in copy.
    pub copies: Vec<Recipient>,
    /// The issues claimed.
    pub lines: Vec<ClaimLine>,
}

/// Checks a claim of `issues` from `vendor` before the e-mail goes: the vendor exists and
/// has a claims contact, the list names one to [`MAX_CLAIMED`] issues, each once, each
/// of the vendor's claimable lines `today` (items 10, 12 and 16).
///
/// Koha: `serials/claims.pl`, `C4::Letters::SendAlerts` (`claimissues`)
///
/// # Errors
/// [`IssuesError::Refused`] with the first problem found.
pub fn prepare_claim(
    vendor: Option<&StoredVendor>,
    claimable: &[ClaimLine],
    issues: &[IssueId],
    today: Date,
) -> Result<PreparedClaim, IssuesError> {
    let vendor = vendor.ok_or(IssueRefusal::Claim(ClaimRefusal::UnknownVendor))?;
    if issues.is_empty() {
        return Err(IssueRefusal::Empty.into());
    }
    if issues.len() > MAX_CLAIMED {
        return Err(IssueRefusal::Claim(ClaimRefusal::TooMany).into());
    }
    let (to, copies) = vendor
        .vendor
        .claim_recipients()
        .ok_or(IssueRefusal::Claim(ClaimRefusal::NoClaimsContact))?;
    let mut lines = Vec::with_capacity(issues.len());
    let mut seen = std::collections::BTreeSet::new();
    for issue in issues {
        if !seen.insert(*issue) {
            return Err(IssueRefusal::Repeated(*issue).into());
        }
        let line = claimable
            .iter()
            .find(|line| line.issue.id == *issue)
            .ok_or(IssueRefusal::Claim(ClaimRefusal::NotClaimable(*issue)))?;
        if !is_claimable(line.issue.state, line.issue.planned, today) {
            return Err(IssueRefusal::Claim(ClaimRefusal::NotClaimable(*issue)).into());
        }
        lines.push(line.clone());
    }
    let recipient = |contact: &elzevir_domain::acquisitions::vendor::Contact| Recipient {
        name: contact.name.clone(),
        email: contact.email.clone(),
    };
    Ok(PreparedClaim {
        vendor: vendor.id,
        vendor_name: vendor.vendor.name.clone(),
        to: recipient(to),
        copies: copies.into_iter().map(recipient).collect(),
        lines,
    })
}

/// What the writer records once a claim's e-mail went (items 13 and 14).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimRecord {
    /// The vendor claimed from.
    pub vendor: VendorId,
    /// The issues the e-mail named.
    pub issues: Vec<IssueId>,
    /// Today in the library's time zone: the claim date.
    pub today: Date,
    /// Whether a new expected issue takes the note of the claimed one (receiving.md,
    /// item 20).
    pub carry_notes: bool,
    /// How numbers staff did not type read, for the missing list and the next issue.
    pub numbering: LateNumbering,
}

/// What recording a claim did (item 14).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClaimRecorded {
    /// The issues counted and made claimed.
    pub claimed: Vec<IssueId>,
    /// The issues no longer claimable when recorded, left as they were.
    pub kept: Vec<IssueId>,
}

/// The claims page's reads (items 11 and 17).
pub trait SerialClaims: Send + Sync {
    /// The vendors with issues to claim `today`, by name, each with how many.
    ///
    /// # Errors
    /// [`IssuesError::Unavailable`] when storage fails.
    fn claim_vendors(&self, today: Date) -> Result<Vec<ClaimVendor>, IssuesError>;

    /// The issues of `vendor` that can be claimed `today`, by title and planned date.
    ///
    /// # Errors
    /// [`IssuesError::Unavailable`] when storage fails.
    fn claimable(&self, vendor: VendorId, today: Date) -> Result<Vec<ClaimLine>, IssuesError>;

    /// The library's text of the claim, if it wrote one (item 19).
    ///
    /// # Errors
    /// [`IssuesError::Unavailable`] when storage fails.
    fn claim_text(&self) -> Result<Option<NoticeText>, IssuesError>;
}

/// A claim's e-mail as the page wrote it (items 12, 18 and 19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimMessage {
    /// The contact it goes to.
    pub to: Recipient,
    /// The other claims contacts, in copy.
    pub copies: Vec<Recipient>,
    /// The subject, one line.
    pub subject: String,
    /// The plain text.
    pub body: String,
}

impl PreparedClaim {
    /// The claim's e-mail: `text` with the vendor's name, the recipient's name and
    /// `issues`, one line per issue as the page wrote them (item 19). Names and lines are
    /// put in as they are, so a brace in them is not read as a placeholder.
    #[must_use]
    pub fn message(&self, text: &NoticeText, issues: &[String]) -> ClaimMessage {
        let issues = issues.join("\n");
        let values = [
            ("vendor", self.vendor_name.as_str()),
            ("contact", self.to.name.as_str()),
            ("issues", issues.as_str()),
        ];
        ClaimMessage {
            to: self.to.clone(),
            copies: self.copies.clone(),
            subject: fill(&text.subject, &values),
            body: fill(&text.body, &values),
        }
    }
}

/// The library's mail server for claims, which go at once and not through the notice
/// queue (item 18).
pub trait ClaimMail: Send + Sync {
    /// Sends `message` from the claims sender, with the claims reply address.
    ///
    /// Koha: `C4::Letters::SendAlerts` (`claimissues`)
    ///
    /// # Errors
    ///
    /// When an address does not read, or the server refuses or cannot be reached.
    fn send_claim(&self, message: &ClaimMessage) -> Result<(), MailNowError>;
}

#[cfg(test)]
#[path = "serial_claims_tests.rs"]
mod tests;
