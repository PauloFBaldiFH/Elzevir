// SPDX-License-Identifier: GPL-3.0-or-later
//! The cash registers of the desks, and each use of one, from the money put in at the start
//! to the count at the end (docs/specs/circulation/cash-register.md, items 1 to 30).

use elzevir_domain::account::DebitType;
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::policy::{MoneyLimit, Source};
use serde::{Deserialize, Serialize};

use crate::accounts::SendId;
use crate::reports::Period;
use crate::staff::{Permission, StaffId};

/// Most characters of a register's name.
pub const MAX_NAME_CHARS: usize = 100;
/// Most characters of a register's description, and of a reason.
pub const MAX_TEXT_CHARS: usize = 500;
/// Uses of a register on one page of its list.
pub const USES_PAGE_SIZE: usize = 50;

/// A cash register.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CashRegisterId(pub i64);

/// One use of a register.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CashSessionId(pub i64);

/// What the library says of a register (item 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisterDetails {
    /// Its name, one in its branch.
    pub name: String,
    /// What it is, when the name is not enough.
    pub description: String,
    /// The change it usually starts with.
    pub float: Money,
}

impl RegisterDetails {
    /// The details as stored: the texts trimmed.
    ///
    /// # Errors
    ///
    /// Why they are not taken.
    pub fn checked(&self) -> Result<Self, CashRefusal> {
        let (name, description) = (self.name.trim(), self.description.trim());
        if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
            return Err(CashRefusal::BadName);
        }
        if description.chars().count() > MAX_TEXT_CHARS {
            return Err(CashRefusal::LongDescription);
        }
        Ok(Self {
            name: name.to_owned(),
            description: description.to_owned(),
            float: not_negative(self.float)?,
        })
    }
}

/// An amount that says how much there is, which is never below zero.
const fn not_negative(amount: Money) -> Result<Money, CashRefusal> {
    if amount.0 < 0 {
        Err(CashRefusal::BelowZero)
    } else {
        Ok(amount)
    }
}

/// A reason as stored: trimmed.
fn reason(text: &str) -> Result<String, CashRefusal> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > MAX_TEXT_CHARS {
        Err(CashRefusal::Reason)
    } else {
        Ok(text.to_owned())
    }
}

/// Which way the money of a movement goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MovementWay {
    /// Into the drawer.
    In,
    /// Out of it.
    Out,
}

/// A change of a register.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RegisterChange {
    /// Its name, description, and float.
    Details(RegisterDetails),
    /// Whether it is the default of its branch.
    Default(bool),
    /// Whether it is archived.
    Archived(bool),
}

/// A change of the registers or of their sessions. Each names the branch of the desk, which
/// the account's reach must cover and which must be the register's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CashCommand {
    /// A new register.
    AddRegister {
        /// Its branch.
        desk: BranchId,
        /// What the library says of it.
        register: RegisterDetails,
    },
    /// A change of a register.
    ChangeRegister {
        /// Its branch.
        desk: BranchId,
        /// Which one.
        register: CashRegisterId,
        /// The version the person read.
        row_version: i64,
        /// What changes.
        change: RegisterChange,
    },
    /// Opens a session (item 6).
    Open {
        /// The branch of the register.
        desk: BranchId,
        /// The register.
        register: CashRegisterId,
        /// How much is in the drawer.
        float: Money,
    },
    /// Money put in or taken out with no patron (item 22).
    Move {
        /// The branch of the register.
        desk: BranchId,
        /// The session, still taking money.
        session: CashSessionId,
        /// In or out.
        way: MovementWay,
        /// How much, above zero.
        amount: Money,
        /// Why.
        reason: String,
        /// The form this came from.
        send: SendId,
    },
    /// Ends the taking of money, or counts again (items 8 to 11).
    Count {
        /// The branch of the register.
        desk: BranchId,
        /// The session.
        session: CashSessionId,
        /// How much is in the drawer.
        counted: Money,
        /// How many counts the person had read.
        after: u32,
    },
    /// Gives the reason of a difference, which closes the session (item 10).
    Explain {
        /// The branch of the register.
        desk: BranchId,
        /// The session.
        session: CashSessionId,
        /// Why the count and the expected amount do not agree.
        reason: String,
        /// How many counts the person had read.
        after: u32,
    },
}

impl CashCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::AddRegister { .. } => "cash.add_register",
            Self::ChangeRegister { .. } => "cash.change_register",
            Self::Open { .. } => "cash.open",
            Self::Move { .. } => "cash.move",
            Self::Count { .. } => "cash.count",
            Self::Explain { .. } => "cash.explain",
        }
    }

    /// The branch of the desk.
    #[must_use]
    pub const fn branch(&self) -> BranchId {
        match self {
            Self::AddRegister { desk, .. }
            | Self::ChangeRegister { desk, .. }
            | Self::Open { desk, .. }
            | Self::Move { desk, .. }
            | Self::Count { desk, .. }
            | Self::Explain { desk, .. } => *desk,
        }
    }

    /// The permission it needs (docs/specs/circulation/cash-register.md, item 32). The writer
    /// asks for one more to close what somebody else opened.
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self {
            Self::AddRegister { .. } | Self::ChangeRegister { .. } => Permission::CashRegisters,
            _ => Permission::CashSessions,
        }
    }

    /// The command as stored: its texts trimmed and its amounts checked.
    ///
    /// # Errors
    ///
    /// Why it is not taken.
    pub fn checked(&self) -> Result<Self, CashRefusal> {
        let mut checked = self.clone();
        match &mut checked {
            Self::AddRegister { register, .. }
            | Self::ChangeRegister {
                change: RegisterChange::Details(register),
                ..
            } => *register = register.checked()?,
            Self::ChangeRegister { .. } => {}
            Self::Open { float: amount, .. }
            | Self::Count {
                counted: amount, ..
            } => {
                not_negative(*amount)?;
            }
            Self::Move {
                amount,
                reason: text,
                ..
            } => {
                if amount.0 <= 0 {
                    return Err(CashRefusal::NotPositive);
                }
                *text = reason(text)?;
            }
            Self::Explain { reason: text, .. } => *text = reason(text)?,
        }
        Ok(checked)
    }
}

/// What a command did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CashOutput {
    /// A register was added or changed.
    Register(CashRegisterId),
    /// A session was opened.
    Opened(CashSessionId),
    /// Money was put in or taken out.
    Moved(CashSessionId),
    /// The money was counted.
    Counted {
        /// The session.
        session: CashSessionId,
        /// What was counted less what was expected; zero when it closed the session.
        difference: Money,
    },
    /// The difference was explained, and the session is closed.
    Closed(CashSessionId),
}

impl CashOutput {
    /// The session it is about.
    #[must_use]
    pub const fn session(self) -> Option<CashSessionId> {
        match self {
            Self::Register(_) => None,
            Self::Opened(session)
            | Self::Moved(session)
            | Self::Counted { session, .. }
            | Self::Closed(session) => Some(session),
        }
    }
}

/// Who did something, and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ByAt {
    /// The login; `None` when it was no staff account.
    pub by: Option<String>,
    /// When, as an RFC 9557 timestamp of the library's time zone.
    pub at: String,
}

/// Why a command did not happen. Nothing was written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CashRefusal {
    /// No branch has this number.
    #[error("no such branch")]
    UnknownBranch,
    /// No register of the branch has this number.
    #[error("the branch has no such register")]
    UnknownRegister,
    /// No session of the branch has this number.
    #[error("the branch has no such session")]
    UnknownSession,
    /// The name is missing or too long.
    #[error("a register needs a name of 1 to {MAX_NAME_CHARS} characters")]
    BadName,
    /// Another register of the branch has the name.
    #[error("another register of the branch has this name")]
    NameTaken,
    /// The description is too long.
    #[error("the description has more than {MAX_TEXT_CHARS} characters")]
    LongDescription,
    /// Somebody changed the register since it was read.
    #[error("the register was changed meanwhile")]
    Stale,
    /// The register is archived.
    #[error("the register is archived")]
    Archived,
    /// The register is taking money: opened by whom, and when.
    #[error("the register is open since {}", .0.at)]
    AlreadyOpen(Box<ByAt>),
    /// The session takes no more money.
    #[error("the session takes no more money")]
    NotOpen,
    /// The session is closed.
    #[error("the session is closed")]
    Closed,
    /// The money was not counted yet, so there is nothing to explain.
    #[error("the money was not counted yet")]
    NotCounted,
    /// Somebody counted since the page was read.
    #[error("somebody counted meanwhile")]
    CountedMeanwhile,
    /// How much there is cannot be below zero.
    #[error("the amount cannot be below zero")]
    BelowZero,
    /// Nothing, or less than nothing.
    #[error("the amount must be more than zero")]
    NotPositive,
    /// Somebody else opened the session, and the account does not close others' (item 32).
    #[error("somebody else opened the session")]
    OpenedByOther(Box<ByAt>),
    /// The difference is larger than one person closes alone, so somebody else who closes
    /// others' sessions gives the reason (item 33).
    #[error("a difference of {} needs a second person", difference.0)]
    SecondPerson {
        /// The last count less what was expected.
        difference: Money,
        /// The largest that who counted closes alone.
        limit: Money,
        /// Where the limit comes from.
        origin: Source,
    },
    /// The reason is missing or too long.
    #[error("the reason needs 1 to {MAX_TEXT_CHARS} characters")]
    Reason,
}

/// Why an account line that moves money found no session (items 24 and 25).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NoCashSession {
    /// The register is of another branch, is archived, or does not exist.
    #[error("the desk has no such register")]
    UnknownRegister,
    /// Money in cash needs an open session, and the register has none.
    #[error("the register is not open")]
    NotOpen,
    /// Money in cash needs an open session, and no register was chosen.
    #[error("money in cash needs a register")]
    NoRegister,
    /// The library requires an open session for every payment, from where that was decided
    /// (item 34).
    #[error("every payment needs an open session")]
    Required(Source),
}

impl NoCashSession {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::UnknownRegister => "cash-error-unknown-register",
            Self::NotOpen => "cash-error-not-open",
            Self::NoRegister => "cash-error-no-register",
            Self::Required(_) => "cash-error-required",
        }
    }
}

/// A register as the staff see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashRegister {
    /// Which register.
    pub id: CashRegisterId,
    /// Its branch.
    pub branch: BranchId,
    /// What the library says of it.
    pub details: RegisterDetails,
    /// Whether it is the default of its branch.
    pub is_default: bool,
    /// Whether it is archived.
    pub archived: bool,
    /// The version, for a change.
    pub row_version: i64,
    /// The session that takes money now.
    pub open: Option<CashSessionId>,
    /// The sessions counted that wait for the reason of a difference, the first one first.
    pub waiting: Vec<CashSessionId>,
}

/// Where a session is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionState {
    /// It takes money.
    Open,
    /// It was counted, and waits for the reason of the difference.
    Counted,
    /// It is closed, and does not change.
    Closed,
}

impl SessionState {
    /// The name stored.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Counted => "counted",
            Self::Closed => "closed",
        }
    }

    /// The one with this stored name.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Open, Self::Counted, Self::Closed]
            .into_iter()
            .find(|each| each.as_str() == text)
    }
}

/// One count of the drawer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashCount {
    /// How much there was.
    pub counted: Money,
    /// Who counted, and when.
    pub done: ByAt,
}

/// Money put in or taken out with no patron.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashMovement {
    /// How much: above zero when it was put in, below when it was taken out.
    pub amount: Money,
    /// Why.
    pub reason: String,
    /// Who, and when.
    pub done: ByAt,
}

/// What came in and went out by one method.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MethodTakings {
    /// The method, as it was named then; `None` when the lines state none.
    pub method: Option<String>,
    /// Whether the money went through the drawer.
    pub in_drawer: bool,
    /// What was received.
    pub received: Money,
    /// What was handed back, as payouts and voids.
    pub given_back: Money,
}

/// What came in and went out for one kind of charge (item 40).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindTakings {
    /// What was charged; `None` for money that paid no charge when it was received.
    pub kind: Option<DebitType>,
    /// What was received.
    pub received: Money,
    /// What was handed back, as payouts and voids.
    pub given_back: Money,
}

/// A use of a register in the list of its uses (item 41).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashUse {
    /// Which session.
    pub id: CashSessionId,
    /// Where it is.
    pub state: SessionState,
    /// Who opened it, and when.
    pub opened: ByAt,
    /// Who closed it, and when.
    pub closed: Option<ByAt>,
    /// The last count.
    pub counted: Option<Money>,
    /// What should be in the drawer; `None` before the first count.
    pub expected: Option<Money>,
}

/// A page of the uses of a register, the latest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CashUses {
    /// Those of the page.
    pub uses: Vec<CashUse>,
    /// How many the register has.
    pub total: usize,
}

/// A use of a register that takes no more money, in the report of what was received (item
/// 43).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndedUse {
    /// Which session.
    pub id: CashSessionId,
    /// The register's branch.
    pub branch: BranchId,
    /// The register's name.
    pub register: String,
    /// When it stopped taking money: its first count, or the cash-up of Koha.
    pub ended_at: String,
    /// What was received into the drawer.
    pub in_drawer: Money,
    /// What was received by the methods that are not cash.
    pub other: Money,
    /// What was handed back, as payouts and voids.
    pub given_back: Money,
    /// What should be in the drawer and what the last count found; `None` when nobody
    /// counted, as in Koha.
    pub counted: Option<(Money, Money)>,
}

/// A session as the staff see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashSession {
    /// Which session.
    pub id: CashSessionId,
    /// Its register.
    pub register: CashRegisterId,
    /// The register's branch.
    pub branch: BranchId,
    /// Where it is.
    pub state: SessionState,
    /// How much was in the drawer at the start.
    pub float: Money,
    /// Who opened it, and when.
    pub opened: ByAt,
    /// What came in and went out by each method.
    pub takings: Vec<MethodTakings>,
    /// What came in and went out for each kind of charge; empty while the session takes
    /// money.
    pub kinds: Vec<KindTakings>,
    /// The money put in and taken out, in order.
    pub movements: Vec<CashMovement>,
    /// The counts, in order.
    pub counts: Vec<CashCount>,
    /// What should be in the drawer; `None` while the session takes money, so that nobody
    /// copies it into the count (item 9).
    pub expected: Option<Money>,
    /// Who closed it, and when.
    pub closed: Option<ByAt>,
    /// Why the last count and the expected amount do not agree; empty when they do.
    pub reason: String,
}

impl CashUse {
    /// Whether it is a cash-up of Koha, which nobody counted (item 44).
    #[must_use]
    pub fn never_counted(&self) -> bool {
        self.state == SessionState::Closed && self.counted.is_none()
    }
}

impl CashSession {
    /// Whether it is a cash-up of Koha, which nobody counted (item 44). What is expected is
    /// then the amount Koha wrote, of every method.
    #[must_use]
    pub fn never_counted(&self) -> bool {
        self.state == SessionState::Closed && self.counts.is_empty()
    }

    /// The last count less what was expected; `None` before the first count.
    #[must_use]
    pub fn difference(&self) -> Option<Money> {
        let counted = self.counts.last()?.counted;
        self.expected
            .map(|expected| Money(counted.0.saturating_sub(expected.0)))
    }
}

/// The registers or their sessions could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CashError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] CashRefusal),
    /// The account may not do it.
    #[error("not permitted")]
    Denied,
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("cash registers unavailable: {0}")]
    Unavailable(String),
}

/// Whether who counted a session closes it alone with this `difference` (item 33).
#[must_use]
pub const fn closes_alone(difference: Money, limit: MoneyLimit) -> bool {
    match limit {
        MoneyLimit::NoLimit => true,
        MoneyLimit::Above(limit) => difference.0.unsigned_abs() <= limit.0.unsigned_abs(),
    }
}

/// Port: the cash registers. The store implements it.
pub trait CashDesk: Send + Sync {
    /// The registers of `branch`, or of every branch, by branch and name; the archived ones
    /// too.
    ///
    /// # Errors
    ///
    /// [`CashError::Unavailable`] when storage fails.
    fn registers(&self, branch: Option<BranchId>) -> Result<Vec<CashRegister>, CashError>;

    /// A session; `None` when there is none with this number.
    ///
    /// # Errors
    ///
    /// [`CashError::Unavailable`] when storage fails.
    fn session(&self, session: CashSessionId) -> Result<Option<CashSession>, CashError>;

    /// The uses of `register`, the latest first, from the one at `offset`, at most
    /// [`USES_PAGE_SIZE`].
    ///
    /// # Errors
    ///
    /// [`CashError::Unavailable`] when storage fails.
    fn uses(&self, register: CashRegisterId, offset: usize) -> Result<CashUses, CashError>;

    /// The uses that stopped taking money in `period`, by branch, register, and time (item
    /// 43).
    ///
    /// # Errors
    ///
    /// [`CashError::Unavailable`] when storage fails.
    fn ended(&self, period: Period) -> Result<Vec<EndedUse>, CashError>;

    /// Applies `command` for the staff account `actor`. Blocking.
    ///
    /// # Errors
    ///
    /// Why it was refused, or that it could not be written.
    fn change_cash(&self, actor: StaffId, command: CashCommand) -> Result<CashOutput, CashError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn details(name: &str) -> RegisterDetails {
        RegisterDetails {
            name: name.to_owned(),
            description: String::new(),
            float: Money(0),
        }
    }

    #[test]
    fn a_register_has_a_name_and_a_float_that_is_not_below_zero() {
        assert_eq!(details("  Desk ").checked(), Ok(details("Desk")));
        assert_eq!(details(&"é".repeat(100)).checked().unwrap().name.len(), 200);
        for wrong in ["", "  ", &"é".repeat(101)] {
            assert_eq!(details(wrong).checked(), Err(CashRefusal::BadName));
        }
        let owing = RegisterDetails {
            float: Money(-1),
            ..details("Desk")
        };
        assert_eq!(owing.checked(), Err(CashRefusal::BelowZero));
        let long = RegisterDetails {
            description: "x".repeat(501),
            ..details("Desk")
        };
        assert_eq!(long.checked(), Err(CashRefusal::LongDescription));
    }

    #[test]
    fn who_keeps_the_registers_and_who_uses_them() {
        use std::collections::BTreeSet;

        use crate::commands::WriteCommand;

        let add = WriteCommand::Cash(CashCommand::AddRegister {
            desk: BranchId(7),
            register: details("Desk"),
        });
        let open = WriteCommand::Cash(CashCommand::Open {
            desk: BranchId(7),
            register: CashRegisterId(1),
            float: Money(0),
        });
        for (command, needed) in [
            (&add, Permission::CashRegisters),
            (&open, Permission::CashSessions),
        ] {
            assert_eq!(command.branch(), Some(BranchId(7)));
            for permission in Permission::ALL {
                let granted = BTreeSet::from([Permission::StaffInterface, permission]);
                assert_eq!(command.allowed(&granted), permission == needed);
            }
        }
    }

    #[test]
    fn a_large_difference_either_way_needs_a_second_person() {
        let limit = MoneyLimit::Above(Money(500));
        for (difference, alone) in [(500, true), (-500, true), (501, false), (-501, false)] {
            assert_eq!(closes_alone(Money(difference), limit), alone);
            assert!(closes_alone(Money(difference), MoneyLimit::NoLimit));
        }
        assert!(!closes_alone(Money(1), MoneyLimit::Above(Money(0))));
    }

    #[test]
    fn a_movement_says_how_much_and_why() {
        let command = |amount, reason: &str| CashCommand::Move {
            desk: BranchId(1),
            session: CashSessionId(1),
            way: MovementWay::Out,
            amount: Money(amount),
            reason: reason.to_owned(),
            send: SendId::parse(&"a".repeat(64)).unwrap(),
        };
        assert_eq!(command(1, " bank ").checked(), Ok(command(1, "bank")));
        assert_eq!(command(0, "bank").checked(), Err(CashRefusal::NotPositive));
        assert_eq!(command(1, " ").checked(), Err(CashRefusal::Reason));
        assert_eq!(
            command(1, &"x".repeat(501)).checked(),
            Err(CashRefusal::Reason)
        );
    }
}
