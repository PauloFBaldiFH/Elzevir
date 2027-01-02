// SPDX-License-Identifier: GPL-3.0-or-later
//! Which modules this server has on (docs/specs/operations/modules.md, items 7 and 8), and
//! how the library switches them (items 21 to 28).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use elzevir_data::module::MODULES;
pub use elzevir_data::module::Module;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::staff::StaffId;

/// The switches of one server, in memory. Every copy reads the same ones, so a change
/// applies everywhere from the next question.
#[derive(Debug, Clone)]
pub struct ModuleSwitches(Arc<[(Module, AtomicBool)]>);

impl Default for ModuleSwitches {
    /// What a library that never chose has.
    fn default() -> Self {
        Self(
            MODULES
                .iter()
                .map(|info| (info.module, AtomicBool::new(info.starts_on)))
                .collect(),
        )
    }
}

impl ModuleSwitches {
    /// Whether `module` is on.
    #[must_use]
    pub fn is_on(&self, module: Module) -> bool {
        self.0
            .iter()
            .any(|(each, on)| *each == module && on.load(Ordering::Acquire))
    }

    /// Switches `module` on or off, from the next question on.
    pub fn set(&self, module: Module, on: bool) {
        for (each, switch) in self.0.iter() {
            if *each == module {
                switch.store(on, Ordering::Release);
            }
        }
    }
}

/// A module in the audit log: its stable key.
mod key {
    use elzevir_data::module::Module;
    use serde::de::Error;
    use serde::{Deserialize as _, Deserializer, Serializer};

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde passes the field by reference"
    )]
    pub(super) fn serialize<S: Serializer>(module: &Module, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(module.info().key)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Module, D::Error> {
        let key = String::deserialize(from)?;
        Module::from_key(&key).ok_or_else(|| D::Error::custom(format!("no module {key:?}")))
    }
}

/// A change of a module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModuleCommand {
    /// Switches it on or off.
    Switch {
        /// The module.
        #[serde(with = "key")]
        module: Module,
        /// Whether it is left on.
        on: bool,
        /// The version the person read; 0 while the library never chose.
        row_version: i64,
    },
}

impl ModuleCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Switch { .. } => "modules.switch",
        }
    }
}

/// Why a module was not switched. Nothing was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ModuleRefusal {
    /// Someone switched it since it was read.
    #[error("the module was switched meanwhile")]
    Stale,
    /// It is already so.
    #[error("the module is already {}", if *on { "on" } else { "off" })]
    Already {
        /// Whether it is on.
        on: bool,
    },
    /// Lines of the offline desks have no end yet, and only the module gives them one
    /// (docs/specs/circulation/offline.md, item 27).
    #[error("{waiting} offline lines wait for a person and {received} were not looked at")]
    OfflineLines {
        /// Those that wait for a person.
        waiting: u64,
        /// Those that nobody looked at yet.
        received: u64,
    },
    /// Cash sessions take money, or wait for the reason of a difference, and only the module
    /// closes them (docs/specs/circulation/cash-register.md, item 31).
    #[error("{open} cash sessions take money and {waiting} wait for a reason")]
    CashSessions {
        /// Those that take money.
        open: u64,
        /// Those that wait for a reason.
        waiting: u64,
    },
    /// Items follow the rule of a course today, and they would all change rule at once
    /// (docs/specs/circulation/course-reserves.md, item 10).
    #[error("{0} Items follow the rule of a course today")]
    CourseRules(u64),
    /// Requests between libraries wait for somebody, and nobody would see them
    /// (docs/specs/circulation/interlibrary-loan.md, item 30).
    #[error("{0} requests between libraries are open")]
    OpenRequests(u64),
    /// Loans were asked to be returned sooner, and nobody would see the requests
    /// (docs/specs/circulation/recall.md, item 1).
    #[error("{0} loans were asked to be returned sooner")]
    OpenRecalls(u64),
    /// Items are kept for patrons, and nobody would see the bookings
    /// (docs/specs/circulation/bookings.md, item 1).
    #[error("{0} bookings are open")]
    OpenBookings(u64),
    /// What is sold goes to a cash register, and the library has none switched on
    /// (docs/specs/circulation/sales.md, item 1).
    #[error("the sales need the cash register")]
    SalesNeedCash,
    /// The library sells, and what is sold goes to a cash register.
    #[error("the sales are on and need the cash register")]
    CashHoldsSales,
    /// Messages of vendors wait for somebody (docs/specs/acquisitions/edifact.md, item 23).
    #[error("{0} messages of vendors wait")]
    WaitingMessages(u64),
    /// Patrons are in the service of books at home
    /// (docs/specs/circulation/home-delivery.md, item 1).
    #[error("{0} patrons get books at home")]
    PatronsAtHome(u64),
    /// Copies of articles are open.
    #[error("{0} copies of articles are open")]
    OpenCopies(u64),
}

/// A module could not be read or switched.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ModuleError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] ModuleRefusal),
    /// The account may not switch modules.
    #[error("not permitted")]
    Denied,
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("modules unavailable: {0}")]
    Unavailable(String),
}

/// A module as the library left it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModuleState {
    /// The module.
    pub module: Module,
    /// Whether it is on.
    pub on: bool,
    /// The version, for a change; 0 while the library never chose.
    pub row_version: i64,
}

/// What the library keeps in a module, which the page says before it is switched (item 23).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleUse {
    /// The digital repository.
    Repository(RepositoryUse),
    /// The offline desks.
    Offline(OfflineUse),
    /// The cash register.
    Cash(CashUse),
    /// The course reserves.
    Courses(CourseUse),
    /// The interlibrary loans.
    Interlibrary(InterlibraryUse),
    /// The recalls that are open.
    Recalls(u64),
    /// The bookings that are open.
    Bookings(u64),
    /// The stations where patrons serve themselves, on and with a browser authorized.
    SelfService(u64),
    /// The messages of vendors that wait.
    Edi(u64),
    /// The patrons who get books at home.
    HomeDelivery(u64),
    /// The Items on the rotations that are on.
    Rotation(u64),
    /// The articles in use of the point of sale.
    Sales(u64),
    /// The open copies of articles.
    ArticleCopies(u64),
    /// The electronic resources.
    ElectronicResources(ElectronicResourcesUse),
    /// The staff API.
    StaffApi(StaffApiUse),
    /// The works authors send to the repository.
    AcademicDeposits(AcademicDepositsUse),
}

/// What the library keeps of the works authors send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AcademicDepositsUse {
    /// Works sent, which nobody sees while the module is off.
    pub waiting: u64,
    /// Works still being written.
    pub drafts: u64,
    /// Whether the repository they go to is on.
    pub repository: bool,
}

/// What the library keeps of its staff API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StaffApiUse {
    /// The enabled accounts of other systems.
    pub accounts: u64,
    /// Their keys in force.
    pub keys: u64,
}

/// What the library keeps of its electronic resources.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ElectronicResourcesUse {
    /// Agreements.
    pub agreements: u64,
    /// Packages.
    pub packages: u64,
}

/// What the library keeps of its interlibrary loans.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InterlibraryUse {
    /// Partner libraries.
    pub partners: u64,
    /// Requests that did not end.
    pub open: u64,
}

/// What the library keeps of its courses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CourseUse {
    /// Courses.
    pub courses: u64,
    /// Items that follow the rule of a course today.
    pub in_force: u64,
}

/// What the library keeps of its cash registers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CashUse {
    /// Registers, but for the archived ones.
    pub registers: u64,
    /// Sessions that take money.
    pub open: u64,
    /// Sessions that wait for the reason of a difference.
    pub waiting: u64,
}

/// What the library keeps of its offline desks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OfflineUse {
    /// Files received.
    pub files: u64,
    /// Lines that wait for a person.
    pub waiting: u64,
    /// Lines received and not looked at yet.
    pub received: u64,
}

/// What the library keeps in its digital repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RepositoryUse {
    /// Published deposits.
    pub published: u64,
    /// Deposits not published yet.
    pub drafts: u64,
    /// Files of every deposit.
    pub files: u64,
    /// Records that the portal shows only because of their deposit (item 27).
    pub only_for_deposit: u64,
}

/// Port: the modules, as the library left them. The store implements it.
pub trait ModuleSettings: Send + Sync {
    /// Every module, in the order of the registry.
    ///
    /// # Errors
    ///
    /// [`ModuleError::Unavailable`] when storage fails.
    fn modules(&self) -> Result<Vec<ModuleState>, ModuleError>;

    /// What the library keeps in `module`, on or off, on `today`.
    ///
    /// # Errors
    ///
    /// [`ModuleError::Unavailable`] when storage fails.
    fn use_of(&self, module: Module, today: Date) -> Result<ModuleUse, ModuleError>;

    /// Applies `command` for the staff account `actor`. When it returns, the
    /// [`ModuleSwitches`] of the server already say the same. Blocking.
    ///
    /// # Errors
    ///
    /// Why it was refused, or that it could not be written.
    fn change_module(&self, actor: StaffId, command: ModuleCommand) -> Result<(), ModuleError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_copy_reads_the_same_switch() {
        let switches = ModuleSwitches::default();
        let copy = switches.clone();
        assert!(copy.is_on(Module::Repository));
        switches.set(Module::Repository, false);
        assert!(!copy.is_on(Module::Repository));
        assert!(ModuleSwitches::default().is_on(Module::Repository));
    }

    #[test]
    fn a_change_is_logged_by_the_stable_key() {
        let command = ModuleCommand::Switch {
            module: Module::Repository,
            on: false,
            row_version: 3,
        };
        let logged = serde_json::to_value(command).unwrap();
        assert_eq!(logged["Switch"]["module"], "repository");
        assert_eq!(
            serde_json::from_value::<ModuleCommand>(logged).unwrap(),
            command
        );
    }
}
