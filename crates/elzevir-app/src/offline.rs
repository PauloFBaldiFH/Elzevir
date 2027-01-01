// SPDX-License-Identifier: GPL-3.0-or-later
//! Receiving what an offline desk did, applying it line by line, and what waits for a person
//! (docs/specs/circulation/offline.md, items 17 to 26).

use std::fmt::Write as _;

use elzevir_domain::catalog::{BranchId, ItemId, Money};
use elzevir_domain::offline::{LineIdentity, OfflineAct};
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use jiff::civil::DateTime;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::accounts::AccountLineId;
use crate::holds::HoldId;
use crate::loans::LoanId;
use crate::staff::StaffId;

/// Days after which an applied line forgets its identity. However old the library lets a line
/// be, one of that age waits for a person (item 36).
pub const IDENTITY_DAYS: u32 = 365;
/// Most characters of the reason to discard a line.
pub const MAX_DISCARD_CHARS: usize = 500;

/// A file as it was received.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct OfflineFileId(pub i64);

/// A line as it was received.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct OfflineLineId(pub i64);

/// Names stored in the database, which never change once released.
macro_rules! stored {
    ($(#[$of:meta])* $name:ident { $($(#[$doc:meta])* $variant:ident = $text:literal,)+ }) => {
        $(#[$of])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub enum $name { $($(#[$doc])* $variant,)+ }

        impl $name {
            /// Every one, in order.
            pub const ALL: &[Self] = &[$(Self::$variant,)+];

            /// The name stored.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $text,)+ }
            }

            /// The one with this stored name.
            #[must_use]
            pub fn parse(text: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|each| each.as_str() == text)
            }
        }
    };
}

stored! {
    /// What a line says was done.
    ActKind {
        /// A checkout.
        Checkout = "checkout",
        /// A return.
        Return = "return",
        /// A payment.
        Payment = "payment",
    }
}

stored! {
    /// Where a line is.
    LineState {
        /// Received, and not looked at yet.
        Received = "received",
        /// Waiting for a person.
        Waiting = "waiting",
        /// Applied.
        Applied = "applied",
        /// It changed nothing, because the library already had what it says.
        Known = "known",
        /// A person discarded it.
        Discarded = "discarded",
    }
}

stored! {
    /// Why a line waits for a person (item 21).
    WaitReason {
        /// No patron has the card.
        UnknownCard = "unknown_card",
        /// No Item has the barcode.
        UnknownBarcode = "unknown_barcode",
        /// The Item was lent, or its loan renewed, after the line's moment.
        LentSince = "lent_since",
        /// The Item passed a desk or an inventory after the line's moment.
        SeenSince = "seen_since",
        /// The patron already had the Item.
        SamePatron = "same_patron",
        /// The Item is set aside, or on its way, for somebody else.
        SetAside = "set_aside",
        /// The payment is of more than is owed.
        OverDebt = "over_debt",
        /// The payment is equal to another of the same file.
        Repeat = "repeat",
        /// The line's moment is still to come.
        Future = "future",
        /// The line is older than the library takes without a person.
        TooOld = "too_old",
        /// The library takes no payment from a file.
        PaymentsOff = "payments_off",
        /// The desk's command refused it for another reason, such as no due date.
        Refused = "refused",
    }
}

impl WaitReason {
    /// Whether a person may say "apply it all the same". The others need a correction, or
    /// have nothing left to apply.
    #[must_use]
    pub const fn can_be_accepted(self) -> bool {
        match self {
            Self::SeenSince | Self::SetAside | Self::OverDebt | Self::Repeat | Self::TooOld => true,
            Self::UnknownCard
            | Self::UnknownBarcode
            | Self::LentSince
            | Self::SamePatron
            | Self::Future
            | Self::PaymentsOff
            | Self::Refused => false,
        }
    }
}

stored! {
    /// A rule of the desk that the fact went past (item 20).
    PassedRule {
        /// The patron was suspended.
        Suspended = "suspended",
        /// The patron had overdue loans.
        Overdue = "overdue",
        /// The patron's enrolment had ended.
        Expired = "expired",
        /// The patron owed.
        Debt = "debt",
        /// The patron's guarantees owed.
        GuaranteesDebt = "guarantees_debt",
        /// The patron's family owed.
        FamilyDebt = "family_debt",
        /// The patron was at a loan limit.
        TooMany = "too_many",
        /// The patron may borrow nothing.
        CannotBorrow = "cannot_borrow",
        /// The Item was not for loan.
        NotForLoan = "not_for_loan",
        /// The Item was withdrawn.
        Withdrawn = "withdrawn",
        /// The Item was restricted.
        Restricted = "restricted",
        /// The network takes the Item back only at other branches.
        ReturnElsewhere = "return_elsewhere",
        /// The Item was of another branch, and the network keeps its branches apart.
        OtherBranchItem = "other_branch_item",
        /// The patron was of another branch, and the network keeps its branches apart.
        OtherBranchPatron = "other_branch_patron",
        /// The Item was lost.
        Lost = "lost",
        /// Somebody was in the queue for the Item.
        Queue = "queue",
        /// The patron had another copy of the title.
        TitleOnLoan = "title_on_loan",
        /// The patron was younger than the audience of the title.
        TooYoung = "too_young",
        /// The book is of a partner library and came for another patron.
        CameForAnother = "came_for_another",
        /// The library requires the method of a payment, which no file states.
        PaymentMethod = "payment_method",
        /// Somebody had booked the Item for these days.
        Booked = "booked",
    }
}

/// A set of these names, as the database keeps it: separated by commas.
#[must_use]
pub fn joined<T: Copy>(all: &[T], name: fn(T) -> &'static str) -> String {
    all.iter()
        .map(|each| name(*each))
        .collect::<Vec<_>>()
        .join(",")
}

/// Reads what [`joined`] wrote; a name this program does not know is left out.
#[must_use]
pub fn split<T>(text: &str, parse: fn(&str) -> Option<T>) -> Vec<T> {
    text.split(',').filter_map(parse).collect()
}

/// The kind of an act.
#[must_use]
pub const fn act_kind(act: &OfflineAct) -> ActKind {
    match act {
        OfflineAct::Checkout { .. } => ActKind::Checkout,
        OfflineAct::Return { .. } => ActKind::Return,
        OfflineAct::Payment { .. } => ActKind::Payment,
    }
}

/// The identity of a line as one text, which holds even after the line forgets the card.
#[must_use]
pub fn fingerprint(identity: &LineIdentity) -> String {
    let mut hash = Sha256::new();
    let mut part = |text: &str| {
        // Each part with its length, so that no two lines write the same.
        hash.update((text.len() as u64).to_be_bytes());
        hash.update(text);
    };
    part(&identity.branch.0.to_string());
    part(&identity.line.at.to_string());
    part(act_kind(&identity.line.act).as_str());
    match &identity.line.act {
        OfflineAct::Checkout { card, barcode } => {
            part(card);
            part(barcode);
        }
        OfflineAct::Return { barcode } => part(barcode),
        OfflineAct::Payment { card, amount } => {
            part(card);
            part(&amount.0.to_string());
        }
    }
    part(&identity.occurrence.to_string());
    digest_text(&hash.finalize())
}

/// The digest of a whole file, which only serves to say that it was already sent.
#[must_use]
pub fn file_digest(input: &[u8]) -> String {
    digest_text(&Sha256::digest(input))
}

fn digest_text(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        // Writing to a `String` never fails.
        write!(text, "{byte:02x}").unwrap_or_default();
        text
    })
}

/// A file to receive. The audit log keeps its counts and never its lines, which name patrons.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentFile {
    /// Where the desk was.
    pub branch: BranchId,
    /// The digest of its bytes ([`file_digest`]).
    pub digest: String,
    /// Its lines, each with its identity.
    #[serde(skip)]
    pub lines: Vec<LineIdentity>,
    /// How many lines were read.
    pub read: usize,
    /// How many could not be.
    pub unread: usize,
    /// When it was sent.
    pub at: Zoned,
}

/// A line to apply. What it says is repeated here for the log, without the card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyLine {
    /// Which line.
    pub line: OfflineLineId,
    /// What it says was done.
    pub act: ActKind,
    /// Where.
    pub desk: BranchId,
    /// When it was done, in the library's time zone.
    pub moment: Zoned,
    /// The Item's barcode, empty for a payment.
    pub barcode: String,
    /// How much was paid, for a payment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount: Option<Money>,
    /// The card a person gave in the place of the one in the file.
    #[serde(skip)]
    pub card: Option<String>,
    /// What a person read and accepted; empty when the line applies by itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accepted: Vec<WaitReason>,
    /// Now.
    pub at: Zoned,
}

/// A change of the lines of an offline desk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OfflineCommand {
    /// Keeps the lines of a file that the library does not have yet.
    Receive(Box<SentFile>),
    /// Applies one line, or says why it waits.
    Apply(Box<ApplyLine>),
    /// Ends a line that waits, without applying it.
    Discard {
        /// Which line.
        line: OfflineLineId,
        /// Where it was done.
        desk: BranchId,
        /// Why.
        reason: String,
        /// When.
        at: Zoned,
    },
}

impl OfflineCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Receive(_) => "offline.receive",
            Self::Apply(_) => "offline.apply",
            Self::Discard { .. } => "offline.discard",
        }
    }

    /// The branch of the desk, which the account's reach must cover (item 28).
    #[must_use]
    pub const fn branch(&self) -> BranchId {
        match self {
            Self::Receive(file) => file.branch,
            Self::Apply(line) => line.desk,
            Self::Discard { desk, .. } => *desk,
        }
    }
}

/// What a command did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OfflineOutput {
    /// A file was received.
    Received(ReceivedFile),
    /// A line was looked at.
    Line(LineResult),
    /// A line was discarded.
    Discarded,
}

/// What receiving a file did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceivedFile {
    /// Its number.
    pub file: OfflineFileId,
    /// The lines the library did not have.
    pub new: usize,
    /// The lines it already had.
    pub known: usize,
    /// When the very same file was last sent before, if ever.
    pub sent_before: Option<String>,
}

/// What became of a line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineResult {
    /// Where it is now; `None` when it was already settled, and nothing changed.
    pub state: Option<LineState>,
    /// Why it waits.
    pub waits: Vec<WaitReason>,
    /// The rules it went past.
    pub passed: Vec<PassedRule>,
    /// The patron who borrowed, returned, or paid.
    pub patron: Option<PatronId>,
    /// The Item.
    pub item: Option<ItemId>,
    /// The loan it began or ended.
    pub loan: Option<LoanId>,
    /// Who had the Item before, when their loan was ended by this checkout (item 22).
    pub returned_from: Option<PatronId>,
    /// The hold the checkout filled, or the one the returned Item answers.
    pub hold: Option<HoldId>,
    /// The credit of a payment.
    pub credit: Option<AccountLineId>,
}

/// Why a command did not happen. Nothing was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OfflineRefusal {
    /// No branch has this number.
    #[error("no such branch")]
    UnknownBranch,
    /// No line has this number.
    #[error("no such line")]
    UnknownLine,
    /// The line does not wait for a person: another one settled it meanwhile.
    #[error("the line was already settled")]
    Settled,
    /// The reason to discard is missing or too long.
    #[error("a reason of 1 to {MAX_DISCARD_CHARS} characters is needed")]
    Reason,
}

/// A line as the staff see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineLineView {
    /// Which line.
    pub id: OfflineLineId,
    /// The file it first came in.
    pub file: OfflineFileId,
    /// Where it was done.
    pub branch: BranchId,
    /// When, by the clock of the desk.
    pub made_at: DateTime,
    /// What.
    pub act: ActKind,
    /// The card in the file; empty once the line is applied, and for a return.
    pub card: String,
    /// The barcode in the file, or the one a person gave; empty for a payment.
    pub barcode: String,
    /// How much, for a payment.
    pub amount: Option<Money>,
    /// Where the line is.
    pub state: LineState,
    /// Why it waits.
    pub waits: Vec<WaitReason>,
    /// The rules it went past.
    pub passed: Vec<PassedRule>,
    /// The patron, once applied and while the library keeps who it was.
    pub patron: Option<PatronId>,
    /// The Item, once found.
    pub item: Option<ItemId>,
    /// The loan it began or ended.
    pub loan: Option<LoanId>,
    /// Why it was discarded.
    pub reason: String,
    /// Who settled it, by the login; `None` while it waits.
    pub settled_by: Option<String>,
    /// When, as stored.
    pub settled_at: Option<String>,
}

/// Which lines to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinesAsked<'a> {
    /// The branch where they were done; `None` for every branch.
    pub branch: Option<BranchId>,
    /// The file that brought them; `None` for every file.
    pub file: Option<OfflineFileId>,
    /// Where they are.
    pub states: &'a [LineState],
    /// How many to skip.
    pub offset: usize,
    /// How many to take at most.
    pub most: usize,
}

/// A file as the staff see it (item 31).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineFileView {
    /// Its number.
    pub id: OfflineFileId,
    /// Where the desk was.
    pub branch: BranchId,
    /// Who sent it, by the login.
    pub sent_by: Option<String>,
    /// When it was sent, as stored.
    pub sent_at: String,
    /// Lines read in it.
    pub read: u64,
    /// Lines the library did not have.
    pub new: u64,
    /// Lines that could not be read.
    pub unread: u64,
    /// How many of its new lines are in each state.
    pub states: Vec<(LineState, u64)>,
}

impl OfflineFileView {
    /// How many of its new lines are in `state`.
    #[must_use]
    pub fn count(&self, state: LineState) -> u64 {
        self.states
            .iter()
            .filter(|(each, _)| *each == state)
            .map(|(_, count)| count)
            .sum()
    }
}

/// A patron, to be named to who sees them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedPatron {
    /// Which patron.
    pub id: PatronId,
    /// "Surname, Name".
    pub name: String,
}

/// What the library knows now about a line that waits (item 32).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineNow {
    /// Whose card it is.
    pub patron: Option<NamedPatron>,
    /// What that patron owes, for a payment.
    pub owed: Option<Money>,
    /// The Item with the barcode, and its title.
    pub item: Option<(ItemId, String)>,
    /// Who has the Item, and since when, as stored.
    pub loan: Option<(NamedPatron, String)>,
    /// For whom the Item is set aside.
    pub aside: Option<NamedPatron>,
}

/// How far the applying went.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AppliedLines {
    /// Lines applied now, or found already applied.
    pub settled: usize,
    /// Lines that now wait for a person.
    pub waiting: usize,
    /// Lines still to look at.
    pub left: usize,
}

/// What a person decides about a line that waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineDecision {
    /// Apply it, with what is corrected and with the reasons read accepted.
    Apply {
        /// The right card, when the one in the file is not.
        card: Option<String>,
        /// The right barcode, when the one in the file is not.
        barcode: Option<String>,
        /// The reasons the person read and goes past.
        accepted: Vec<WaitReason>,
    },
    /// Discard it, saying why.
    Discard {
        /// Why.
        reason: String,
    },
}

/// The lines of the offline desks could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OfflineError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] OfflineRefusal),
    /// The account may not do it.
    #[error("not permitted")]
    Denied,
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("offline operations unavailable: {0}")]
    Unavailable(String),
}

/// Port: the lines of the offline desks. The store implements it.
pub trait OfflineDesk: Send + Sync {
    /// Keeps the lines of `file` that the library does not have.
    ///
    /// # Errors
    /// [`OfflineError`].
    fn receive(&self, actor: StaffId, file: SentFile) -> Result<ReceivedFile, OfflineError>;

    /// Looks at the lines received from the desks of `branch`, oldest moment first, at most
    /// `most` of them, each in its own transaction.
    ///
    /// # Errors
    /// [`OfflineError`]; the lines before the one that failed stay settled.
    fn apply_received(
        &self,
        actor: StaffId,
        branch: BranchId,
        now: &Zoned,
        most: usize,
    ) -> Result<AppliedLines, OfflineError>;

    /// Settles a line that waits as a person decided, or says why it still waits.
    ///
    /// # Errors
    /// [`OfflineError`].
    fn decide(
        &self,
        actor: StaffId,
        line: OfflineLineId,
        decision: LineDecision,
        now: &Zoned,
    ) -> Result<LineResult, OfflineError>;

    /// The lines `asked` for, oldest moment first, with how many there are.
    ///
    /// # Errors
    /// [`OfflineError`].
    fn offline_lines(
        &self,
        asked: LinesAsked<'_>,
    ) -> Result<(Vec<OfflineLineView>, usize), OfflineError>;

    /// A line, with what the library knows now of who and what it names.
    ///
    /// # Errors
    /// [`OfflineError`].
    fn offline_line(
        &self,
        line: OfflineLineId,
        now: &Zoned,
    ) -> Result<Option<(OfflineLineView, LineNow)>, OfflineError>;

    /// The line of the same branch that waits after `line` in the order of time, or else the
    /// first one.
    ///
    /// # Errors
    /// [`OfflineError`].
    fn next_waiting(&self, line: OfflineLineId) -> Result<Option<OfflineLineId>, OfflineError>;

    /// The files of `branch`, or of every one, the last sent first, with how many there are.
    ///
    /// # Errors
    /// [`OfflineError`].
    fn offline_files(
        &self,
        branch: Option<BranchId>,
        offset: usize,
        most: usize,
    ) -> Result<(Vec<OfflineFileView>, usize), OfflineError>;

    /// One file.
    ///
    /// # Errors
    /// [`OfflineError`].
    fn offline_file(&self, file: OfflineFileId) -> Result<Option<OfflineFileView>, OfflineError>;

    /// Whether a file with this digest ([`file_digest`]) was received, so that the desk that
    /// keeps its own copy may erase it (item 57).
    ///
    /// # Errors
    /// [`OfflineError`].
    fn was_received(&self, digest: &str) -> Result<bool, OfflineError>;

    /// The open loans of `patron` that an offline desk made, each with when its file was sent
    /// (item 34).
    ///
    /// # Errors
    /// [`OfflineError`].
    fn made_offline(&self, patron: PatronId) -> Result<Vec<(ItemId, String)>, OfflineError>;
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use elzevir_domain::offline::{OfflineLine, identified};
    use jiff::civil::date;

    use super::*;

    #[test]
    fn stored_names_read_back() {
        let waits = WaitReason::ALL;
        assert_eq!(
            split(&joined(waits, WaitReason::as_str), WaitReason::parse),
            waits
        );
        let passed = PassedRule::ALL;
        assert_eq!(
            split(&joined(passed, PassedRule::as_str), PassedRule::parse),
            passed
        );
        assert_eq!(split("", WaitReason::parse), []);
    }

    #[test]
    fn different_lines_have_different_fingerprints() {
        let checkout = |card: &str, barcode: &str| OfflineAct::Checkout {
            card: card.to_owned(),
            barcode: barcode.to_owned(),
        };
        let payment = |cents| OfflineAct::Payment {
            card: "1".to_owned(),
            amount: Money(cents),
        };
        let acts = [
            checkout("1", "23"),
            checkout("12", "3"),
            OfflineAct::Return {
                barcode: "23".to_owned(),
            },
            payment(23),
            payment(23),
            payment(24),
        ];
        let lines: Vec<_> = acts
            .into_iter()
            .map(|act| OfflineLine {
                at: date(2026, 12, 7).at(10, 0, 0, 0),
                act,
            })
            .collect();
        let marks: HashSet<_> = [BranchId(1), BranchId(2)]
            .into_iter()
            .flat_map(|branch| identified(branch, lines.clone()))
            .map(|line| fingerprint(&line))
            .collect();
        assert_eq!(marks.len(), 12);
    }

    #[test]
    fn the_log_names_no_card() {
        let at = date(2026, 12, 7).at(10, 0, 0, 0);
        let now = at.to_zoned(jiff::tz::TimeZone::UTC).unwrap();
        let file = SentFile {
            branch: BranchId(1),
            digest: file_digest(b"x"),
            lines: identified(
                BranchId(1),
                vec![OfflineLine {
                    at,
                    act: OfflineAct::Payment {
                        card: "SECRET".to_owned(),
                        amount: Money(1),
                    },
                }],
            ),
            read: 1,
            unread: 0,
            at: now.clone(),
        };
        let apply = ApplyLine {
            line: OfflineLineId(1),
            act: ActKind::Payment,
            desk: BranchId(1),
            moment: now.clone(),
            barcode: String::new(),
            amount: Some(Money(1)),
            card: Some("SECRET".to_owned()),
            accepted: vec![WaitReason::Repeat],
            at: now,
        };
        for command in [
            OfflineCommand::Receive(Box::new(file)),
            OfflineCommand::Apply(Box::new(apply)),
        ] {
            let logged = serde_json::to_string(&command).unwrap();
            assert!(!logged.contains("SECRET"), "{logged}");
            // The trail reads the command back.
            serde_json::from_str::<OfflineCommand>(&logged).unwrap();
        }
    }
}
