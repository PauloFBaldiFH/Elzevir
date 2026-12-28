// SPDX-License-Identifier: GPL-3.0-or-later
//! The systems of the partner libraries as the running program uses them
//! (docs/specs/circulation/interlibrary-loan.md, sections 15 and 17): what the library said of them
//! is in the database, each security code in a private file of the data folder (item 115),
//! and the messages are those of ISO 18626.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use elzevir_app::interlibrary::partner_system::{
    CodeState, PartnerSystem, PartnerSystems, SecurityCode, SystemAnswer, SystemAsk, SystemField,
    SystemProblem, SystemRefusal,
};
use elzevir_app::interlibrary::partner_told::ToTell;
use elzevir_app::interlibrary::partners::{
    Partner, PartnerCommand, PartnerError, PartnerId, PartnerPage, Partners,
};
use elzevir_app::interlibrary::requests::RequestId;
use elzevir_app::staff::StaffId;
use elzevir_sources::iso18626::{Confirmation, action, confirmation, request};
use jiff::Timestamp;

use crate::ai_key::{KeyFile, Secrets, StagedKey};

/// What became of a message sent to an address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Posted {
    /// The other side answered.
    Answered {
        /// The status of HTTP.
        status: u16,
        /// What it said, up to [`elzevir_sources::iso18626::MAX_ANSWER_BYTES`].
        body: Vec<u8>,
    },
    /// Nothing went: the address was not found, not reached, or not allowed.
    NotSent,
    /// It went, or may have, and no whole answer came.
    Unanswered,
}

/// The network, by which a message goes to a partner's system.
pub trait Line: Send + Sync {
    /// Sends `message`, following no address to another place. Only `own_network` reaches an
    /// address that is not public (item 114).
    fn post(&self, address: &str, own_network: bool, message: &str) -> Posted;
}

/// The registry of partners with their systems, over the store that keeps it. Every change of
/// the running program goes through here, so no code outlives the system it is of.
pub struct PartnerDirectory {
    store: Arc<dyn Partners>,
    /// The data folder, where the codes are.
    folder: PathBuf,
    line: Box<dyn Line>,
    /// Held while a file has no row that names it yet, so that no other change erases it.
    turn: Mutex<()>,
}

impl PartnerDirectory {
    /// The partners of `store`, with the codes of the data folder `folder`.
    #[must_use]
    pub fn open(store: Arc<dyn Partners>, folder: PathBuf, line: Box<dyn Line>) -> Self {
        let directory = Self {
            store,
            folder,
            line,
            turn: Mutex::new(()),
        };
        directory.tidy();
        directory
    }

    /// Erases the codes no system has any more. One that cannot be erased now goes at the next
    /// change or start.
    fn tidy(&self) {
        // When they cannot be read, which are of no system is not known.
        let Ok(systems) = self.store.systems() else {
            return;
        };
        let files: Vec<&str> = systems
            .iter()
            .filter_map(|(_, system)| code_file(system))
            .collect();
        KeyFile::keep_only(&self.folder, Secrets::PartnerCodes, &files).unwrap_or_default();
    }

    /// The code kept for `system`, only while it has the address it was typed for.
    fn code(&self, system: &PartnerSystem) -> Option<SecurityCode> {
        // A file that cannot be read is a code to type again.
        let kept = KeyFile::own(&self.folder, Secrets::PartnerCodes, code_file(system)?)
            .read()
            .ok()??;
        SecurityCode::new(kept.for_address(&system.address)?).ok()
    }

    /// The system the library described for `partner`, as the store has it.
    fn system(&self, partner: PartnerId) -> Result<Option<PartnerSystem>, PartnerError> {
        let systems = self.store.systems()?;
        Ok(systems
            .into_iter()
            .find(|(id, _)| *id == partner)
            .map(|(_, system)| system))
    }

    /// Sends `message`, about the request that goes by `number`, and says what came of it
    /// (item 119).
    fn answer(&self, system: &PartnerSystem, message: &str, number: String) -> SystemAnswer {
        match self.line.post(&system.address, system.own_network, message) {
            Posted::NotSent => SystemAnswer::NotReached,
            Posted::Unanswered => SystemAnswer::Unconfirmed,
            Posted::Answered { status, body } => match confirmation(&body) {
                Some(Confirmation::Taken) => SystemAnswer::Confirmed { number },
                Some(Confirmation::Refused { why, said }) => SystemAnswer::Refused { why, said },
                None if (300..500).contains(&status) => SystemAnswer::Refused {
                    why: SystemRefusal::Status(status),
                    said: String::new(),
                },
                None => SystemAnswer::Unconfirmed,
            },
        }
    }

    /// Writes `code` in a file of its own, for `address`.
    fn written(
        &self,
        address: &str,
        code: &SecurityCode,
    ) -> Result<(String, KeyFile), PartnerError> {
        let fails = |_| PartnerError::Unavailable("the code could not be written".to_owned());
        let name = KeyFile::draw(&self.folder, Secrets::PartnerCodes).map_err(fails)?;
        let file = KeyFile::own(&self.folder, Secrets::PartnerCodes, &name);
        file.stage(address, code.expose(), Timestamp::now())
            .and_then(StagedKey::publish)
            .map_err(fails)?;
        Ok((name, file))
    }
}

/// The name of the file with the code of `system`.
fn code_file(system: &PartnerSystem) -> Option<&str> {
    match &system.code {
        CodeState::Kept(name) => Some(name),
        CodeState::Needed => None,
    }
}

impl Partners for PartnerDirectory {
    fn partners(&self, asked: &str, offset: usize) -> Result<PartnerPage, PartnerError> {
        self.store.partners(asked, offset)
    }

    fn partner(&self, partner: PartnerId) -> Result<Option<Partner>, PartnerError> {
        self.store.partner(partner)
    }

    /// One whose code is not in the folder any more, as after a backup is restored, needs it
    /// again (item 115).
    fn systems(&self) -> Result<Vec<(PartnerId, PartnerSystem)>, PartnerError> {
        let mut systems = self.store.systems()?;
        for (_, system) in &mut systems {
            if self.code(system).is_none() {
                system.code = CodeState::Needed;
            }
        }
        Ok(systems)
    }

    fn change_partner(
        &self,
        actor: StaffId,
        command: PartnerCommand,
    ) -> Result<PartnerId, PartnerError> {
        let ends = matches!(
            command,
            PartnerCommand::Delete { .. } | PartnerCommand::RemoveSystem { .. }
        );
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        let partner = self.store.change_partner(actor, command)?;
        if ends {
            self.tidy();
        }
        Ok(partner)
    }
}

impl PartnerSystems for PartnerDirectory {
    fn save_system(
        &self,
        actor: StaffId,
        (partner, row_version): (PartnerId, i64),
        system: PartnerSystem,
        code: Option<&SecurityCode>,
    ) -> Result<(), PartnerError> {
        let refused = |problem: SystemProblem| PartnerError::Refused(problem.into());
        let mut system = system.checked().map_err(refused)?;
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        let mut new_file = None;
        if let Some(code) = code {
            let (name, file) = self.written(&system.address, code)?;
            system.code = CodeState::Kept(name);
            new_file = Some(file);
        } else {
            system.code = self
                .system(partner)?
                .map_or(CodeState::Needed, |kept| kept.code);
            // It goes only to the address it was typed for.
            if self.code(&system).is_none() {
                return Err(refused(SystemProblem::Missing(SystemField::Code)));
            }
        }
        let saved = self.store.change_partner(
            actor,
            PartnerCommand::SetSystem {
                partner,
                row_version,
                system: Box::new(system),
                new_code: new_file.is_some(),
            },
        );
        if saved.is_ok() {
            self.tidy();
        } else if let Some(file) = new_file {
            // Were it to stay, the next change or start erases it.
            file.remove().unwrap_or_default();
        }
        saved.map(drop)
    }

    fn remove_system(
        &self,
        actor: StaffId,
        (partner, row_version): (PartnerId, i64),
    ) -> Result<(), PartnerError> {
        self.change_partner(
            actor,
            PartnerCommand::RemoveSystem {
                partner,
                row_version,
            },
        )
        .map(drop)
    }

    fn ask_system(&self, partner: PartnerId, asked: RequestId, ask: &SystemAsk) -> SystemAnswer {
        // The page showed it a moment ago: taken off or unreadable since then, nothing goes.
        let Ok(Some(system)) = self.system(partner) else {
            return SystemAnswer::NotReached;
        };
        let (Some(code), Some(number)) = (self.code(&system), number(asked)) else {
            return SystemAnswer::NotReached;
        };
        let message = request((&system, &code), (&number, Timestamp::now()), ask);
        self.answer(&system, &message, number)
    }

    fn tell_system(&self, told: &ToTell) -> SystemAnswer {
        // As above: what the page showed may have been taken off since then.
        let Ok(Some(system)) = self.system(told.partner) else {
            return SystemAnswer::NotReached;
        };
        let Some(code) = self.code(&system) else {
            return SystemAnswer::NotReached;
        };
        let message = action((&system, &code), told, Timestamp::now());
        self.answer(&system, &message, told.number.clone())
    }
}

/// The number a request goes by: its own, and twelve characters drawn at random, which
/// nobody else can guess (item 118).
fn number(asked: RequestId) -> Option<String> {
    let mut drawn = [0; 8];
    getrandom::fill(&mut drawn).ok()?;
    // The last 48 bits are twelve digits.
    Some(format!(
        "{}-{:012x}",
        asked.0,
        u64::from_be_bytes(drawn) >> 16
    ))
}
