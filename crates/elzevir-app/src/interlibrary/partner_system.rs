// SPDX-License-Identifier: GPL-3.0-or-later
//! Partner libraries asked through their own system, by the messages of ISO 18626
//! (docs/specs/circulation/interlibrary-loan.md, section 15).
//!
//! What is asked is said here in the words of the library. The words of the standard are in
//! one module of the boundary, `elzevir_sources::iso18626` (ADR 0040, item 8).

use std::fmt;

use elzevir_domain::interlibrary::RequestKind;
use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::partner_mail::{NotMailed, Supplier};
use super::partner_told::ToTell;
use super::partners::{PartnerError, PartnerId};
use super::requests::{
    Act, RequestCommand, RequestError, RequestId, RequestRefusal, Requests, WorkAsked,
};
use crate::staff::StaffId;

/// Most characters of the address of a system.
pub const MAX_SYSTEM_ADDRESS_CHARS: usize = 2_000;
/// Most characters of the symbol of a library.
pub const MAX_SYMBOL_CHARS: usize = 50;
/// Most characters of an account, and of its security code.
pub const MAX_ACCOUNT_CHARS: usize = 80;
/// Most characters of the note to the partner.
pub const MAX_NOTE_CHARS: usize = 1_000;

/// The list a symbol is from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SymbolList {
    /// The international identifiers of libraries (ISO 15511).
    #[default]
    Isil,
    /// The consortia of libraries.
    Icolc,
    /// The symbols of the national union catalog.
    Dnucni,
}

impl SymbolList {
    /// All of them, in the order of the form.
    pub const ALL: [Self; 3] = [Self::Isil, Self::Icolc, Self::Dnucni];

    /// Its name, which is the same in every language, and in the database.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Isil => "ISIL",
            Self::Icolc => "ICOLC",
            Self::Dnucni => "DNUCNI",
        }
    }

    /// The one with this name.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.name() == name)
    }
}

/// How a library is known to other systems.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Symbol {
    /// The list it is from.
    pub list: SymbolList,
    /// The symbol.
    pub value: String,
}

/// Where the security code of a partner's system is (item 115).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodeState {
    /// To be typed: no file has it.
    #[default]
    Needed,
    /// In the file with this name.
    Kept(String),
}

/// The system of a partner, as the library described it (item 114).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartnerSystem {
    /// Where it takes requests.
    pub address: String,
    /// How the partner knows this library.
    pub ours: Symbol,
    /// How the partner is known.
    pub theirs: Symbol,
    /// The account it gave to this library.
    pub account: String,
    /// Whether it is on the library's own network.
    pub own_network: bool,
    /// Where the security code is.
    pub code: CodeState,
}

/// A field of the page of a system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SystemField {
    /// The address.
    Address,
    /// The symbol of this library.
    Ours,
    /// The symbol of the partner.
    Theirs,
    /// The account.
    Account,
    /// The security code.
    Code,
}

impl SystemField {
    /// The most characters it takes.
    #[must_use]
    pub const fn most(self) -> usize {
        match self {
            Self::Address => MAX_SYSTEM_ADDRESS_CHARS,
            Self::Ours | Self::Theirs => MAX_SYMBOL_CHARS,
            Self::Account | Self::Code => MAX_ACCOUNT_CHARS,
        }
    }

    fn checked(self, text: &str) -> Result<String, SystemProblem> {
        let text = text.trim();
        if text.is_empty() {
            Err(SystemProblem::Missing(self))
        } else if text.chars().count() > self.most() || text.chars().any(char::is_control) {
            Err(SystemProblem::BadText(self))
        } else {
            Ok(text.to_owned())
        }
    }
}

/// Why the description of a system is not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum SystemProblem {
    /// A field has nothing.
    #[error("the {0:?} is missing")]
    Missing(SystemField),
    /// A text is too long, or has a character that is not text.
    #[error("the {0:?} is too long or has a control character")]
    BadText(SystemField),
    /// The address is not one of `https`, or has a login in it.
    #[error("the address is not https, or has a login in it")]
    BadAddress,
}

impl PartnerSystem {
    /// The description as stored: the texts trimmed.
    ///
    /// # Errors
    ///
    /// Why it is not taken.
    pub fn checked(&self) -> Result<Self, SystemProblem> {
        let symbol = |field: SystemField, symbol: &Symbol| {
            field.checked(&symbol.value).map(|value| Symbol {
                list: symbol.list,
                value,
            })
        };
        let system = Self {
            address: SystemField::Address.checked(&self.address)?,
            ours: symbol(SystemField::Ours, &self.ours)?,
            theirs: symbol(SystemField::Theirs, &self.theirs)?,
            account: SystemField::Account.checked(&self.account)?,
            own_network: self.own_network,
            code: self.code.clone(),
        };
        if is_secure_address(&system.address) {
            Ok(system)
        } else {
            Err(SystemProblem::BadAddress)
        }
    }
}

/// Whether `address` is of `https`, with a host and no login before it.
fn is_secure_address(address: &str) -> bool {
    let Some(rest) = address.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !host.is_empty()
        && !host.starts_with(':')
        && !host.contains(['@', '\\'])
        && !address.chars().any(char::is_whitespace)
}

/// The security code a partner gave. It shows nowhere, and is erased from memory after use.
pub struct SecurityCode(Zeroizing<String>);

impl SecurityCode {
    /// The code typed.
    ///
    /// # Errors
    ///
    /// Why it cannot be one.
    pub fn new(typed: &str) -> Result<Self, SystemProblem> {
        SystemField::Code
            .checked(typed)
            .map(|code| Self(Zeroizing::new(code)))
    }

    /// The code, for the message and for its file.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecurityCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("security code (redacted)")
    }
}

/// Why a partner with a system has no box (item 117).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotAskedHere {
    /// Its security code has to be typed again.
    NoCode,
    /// It was asked, and has not answered.
    StillWaits,
}

/// A partner in use, with a system, that supplies what is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemSupplier {
    /// Which one.
    pub id: PartnerId,
    /// Its name.
    pub name: String,
    /// Why it cannot be asked now.
    pub not_asked: Option<NotAskedHere>,
}

/// Those of `partners`, the ones that supply what is asked for, that have one of `systems`,
/// by the order they come in.
#[must_use]
pub fn suppliers(
    partners: &[Supplier],
    systems: &[(PartnerId, PartnerSystem)],
) -> Vec<SystemSupplier> {
    partners
        .iter()
        .filter_map(|one| {
            let (_, system) = systems.iter().find(|(id, _)| *id == one.id)?;
            Some(SystemSupplier {
                id: one.id,
                name: one.name.clone(),
                not_asked: if one.not_mailed == Some(NotMailed::StillWaits) {
                    Some(NotAskedHere::StillWaits)
                } else if system.code == CodeState::Needed {
                    Some(NotAskedHere::NoCode)
                } else {
                    None
                },
            })
        })
        .collect()
}

/// Those of `suppliers` that were `chosen`, in the order of the page.
///
/// # Errors
///
/// Why one of them, or none, cannot be asked: then nothing goes to any.
pub fn chosen<'a>(
    suppliers: &'a [SystemSupplier],
    chosen: &[PartnerId],
) -> Result<Vec<&'a SystemSupplier>, RequestRefusal> {
    if chosen.is_empty() {
        return Err(RequestRefusal::NobodyChosen);
    }
    if chosen
        .iter()
        .any(|id| !suppliers.iter().any(|one| one.id == *id))
    {
        return Err(RequestRefusal::UnknownPartner);
    }
    suppliers
        .iter()
        .filter(|one| chosen.contains(&one.id))
        .map(|one| match one.not_asked {
            None => Ok(one),
            Some(NotAskedHere::NoCode) => Err(RequestRefusal::NoPartnerCode(one.name.clone())),
            Some(NotAskedHere::StillWaits) => Err(RequestRefusal::StillWaits(one.name.clone())),
        })
        .collect()
}

/// The note as it goes to the partners.
///
/// # Errors
///
/// When it is too long, or has a character that is not text.
pub fn checked_note(note: &str) -> Result<String, RequestRefusal> {
    let note = note.trim().replace("\r\n", "\n");
    let odd = |c: char| c.is_control() && c != '\n';
    if note.chars().count() > MAX_NOTE_CHARS || note.chars().any(odd) {
        return Err(RequestRefusal::SystemNote);
    }
    Ok(note)
}

/// What goes to a partner's system: all of it, and never who asked (item 118).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemAsk {
    /// A book or a copy.
    pub kind: RequestKind,
    /// What is asked for.
    pub work: WorkAsked,
    /// Until when it is of use.
    pub needed_before: Option<Timestamp>,
    /// The name of the branch of the request.
    pub branch: String,
    /// The note to the partner.
    pub note: String,
}

/// Why a partner's system refused what was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemRefusal {
    /// It does not know the account, or the code is another.
    Account,
    /// It could not read the message.
    Message,
    /// It does not know a value of the message.
    Value,
    /// It does not take what it is told, or not now.
    Action,
    /// It answered, not by the standard, that it takes nothing at the address.
    Status(u16),
    /// Something else.
    Other,
}

/// What became of a message to a partner's system (item 119).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemAnswer {
    /// It has the request, by this number of ours.
    Confirmed {
        /// The number that went.
        number: String,
    },
    /// It refused it.
    Refused {
        /// Why.
        why: SystemRefusal,
        /// What it said, as it said it; empty when nothing.
        said: String,
    },
    /// Nothing went.
    NotReached,
    /// It may have the request: no confirmation came.
    Unconfirmed,
}

/// Port: what is done with the systems of the partners. The binary implements it, over the
/// store that keeps what the library said of them, the files with the codes, and the network.
pub trait PartnerSystems: Send + Sync {
    /// Keeps `system` of a partner read at a version, with the `code` typed or, with none,
    /// the one kept for the same address. Blocking.
    ///
    /// # Errors
    ///
    /// Why it was refused, or that it could not be written.
    fn save_system(
        &self,
        actor: StaffId,
        read: (PartnerId, i64),
        system: PartnerSystem,
        code: Option<&SecurityCode>,
    ) -> Result<(), PartnerError>;

    /// Takes the system of a partner off, and erases its code. Blocking.
    ///
    /// # Errors
    ///
    /// Why it was refused, or that it could not be written.
    fn remove_system(&self, actor: StaffId, read: (PartnerId, i64)) -> Result<(), PartnerError>;

    /// Asks a partner's system for what `request` wants, by a number of its own. Blocking.
    ///
    /// Koha: none; it has the side that supplies alone.
    fn ask_system(&self, partner: PartnerId, request: RequestId, ask: &SystemAsk) -> SystemAnswer;

    /// Tells a partner's system something of what it was asked for (item 134). Blocking.
    ///
    /// Koha: none; it has the side that supplies alone.
    fn tell_system(&self, told: &ToTell) -> SystemAnswer;
}

/// What became of each partner asked, by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskedOne {
    /// It confirmed, and it is kept as asked.
    Asked,
    /// It confirmed, and that could not be kept.
    NotKept,
    /// Not tried, for one before it could not be kept.
    NotTried,
    /// It has no request of ours, or may not have.
    Not(SystemAnswer),
}

/// Asks each of `partners` and keeps each one that confirmed. Blocking, so that whoever
/// closes the page meanwhile does not leave one asked and not kept.
pub fn ask_by_system(
    (port, systems): (&dyn Requests, &dyn PartnerSystems),
    (actor, request, on): (StaffId, RequestId, Date),
    ask: &SystemAsk,
    partners: Vec<(PartnerId, String)>,
) -> Vec<(String, AskedOne)> {
    let mut stopped = false;
    let mut done = Vec::new();
    for (partner, name) in partners {
        let became = if stopped {
            AskedOne::NotTried
        } else {
            match systems.ask_system(partner, request, ask) {
                SystemAnswer::Confirmed { number } => {
                    // Why it could not is on the page of the request, which comes next.
                    if keep(port, (actor, request, on), partner, number).is_ok() {
                        AskedOne::Asked
                    } else {
                        stopped = true;
                        AskedOne::NotKept
                    }
                }
                answer => AskedOne::Not(answer),
            }
        };
        done.push((name, became));
    }
    done
}

/// Keeps that `partner` was asked by `number`, over a change made meanwhile.
fn keep(
    port: &dyn Requests,
    (actor, request, on): (StaffId, RequestId, Date),
    partner: PartnerId,
    number: String,
) -> Result<(), RequestError> {
    let kept = port
        .request(actor, request)?
        .ok_or(RequestRefusal::Unknown)?;
    let command = RequestCommand::Act {
        request,
        row_version: kept.row_version,
        act: Act::Ask {
            partner,
            reference: String::new(),
            by_mail: false,
            system_number: number,
        },
        on,
        tell: None,
    };
    port.write_request(actor, command).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn system() -> PartnerSystem {
        let symbol = |value: &str| Symbol {
            list: SymbolList::Isil,
            value: value.to_owned(),
        };
        PartnerSystem {
            address: " https://ill.example.org/iso18626 ".to_owned(),
            ours: symbol("XX-REQ"),
            theirs: symbol(" XX-SUP "),
            account: "conta".to_owned(),
            ..PartnerSystem::default()
        }
    }

    #[test]
    fn a_system_is_all_given_and_its_texts_are_trimmed() {
        let kept = system().checked().unwrap();
        assert_eq!(kept.address, "https://ill.example.org/iso18626");
        assert_eq!(kept.theirs.value, "XX-SUP");
        let none = PartnerSystem {
            account: " ".to_owned(),
            ..system()
        };
        assert_eq!(
            none.checked(),
            Err(SystemProblem::Missing(SystemField::Account))
        );
        let long = PartnerSystem {
            account: "x".repeat(MAX_ACCOUNT_CHARS + 1),
            ..system()
        };
        assert_eq!(
            long.checked(),
            Err(SystemProblem::BadText(SystemField::Account))
        );
    }

    #[test]
    fn the_address_is_secure_and_has_no_login() {
        for bad in [
            "http://ill.example.org/",
            "https://",
            "https:///iso",
            "https://:443/",
            "https://a:b@ill.example.org/",
            "https://ill.example.org/a b",
            "ill.example.org",
        ] {
            let system = PartnerSystem {
                address: bad.to_owned(),
                ..system()
            };
            assert_eq!(system.checked(), Err(SystemProblem::BadAddress), "{bad}");
        }
    }

    #[test]
    fn who_waits_or_has_no_code_is_not_asked_and_stops_the_others() {
        let partner = |id: i64, waits: bool| Supplier {
            id: PartnerId(id),
            name: format!("P{id}"),
            email: String::new(),
            not_mailed: Some(if waits {
                NotMailed::StillWaits
            } else {
                NotMailed::NoAddress
            }),
        };
        let kept = PartnerSystem {
            code: CodeState::Kept("a".to_owned()),
            ..system()
        };
        let partners = [
            partner(1, false),
            partner(2, true),
            partner(3, false),
            partner(4, false),
        ];
        let systems = [
            (PartnerId(1), kept.clone()),
            (PartnerId(2), kept),
            (PartnerId(3), system()),
        ];
        // One with no e-mail is asked all the same, and one with no system is not here.
        let here = suppliers(&partners, &systems);
        let why: Vec<_> = here.iter().map(|one| one.not_asked).collect();
        assert_eq!(
            why,
            [
                None,
                Some(NotAskedHere::StillWaits),
                Some(NotAskedHere::NoCode)
            ]
        );
        let ask = |ids: &[i64]| {
            let ids: Vec<_> = ids.iter().copied().map(PartnerId).collect();
            chosen(&here, &ids).map(|all| all.len())
        };
        assert_eq!(ask(&[1]), Ok(1));
        assert_eq!(ask(&[]), Err(RequestRefusal::NobodyChosen));
        assert_eq!(ask(&[1, 4]), Err(RequestRefusal::UnknownPartner));
        assert_eq!(
            ask(&[1, 2]),
            Err(RequestRefusal::StillWaits("P2".to_owned()))
        );
        assert_eq!(
            ask(&[1, 3]),
            Err(RequestRefusal::NoPartnerCode("P3".to_owned()))
        );
    }

    #[test]
    fn a_note_has_its_limit() {
        assert_eq!(checked_note(" a\r\nb "), Ok("a\nb".to_owned()));
        for bad in ["x".repeat(MAX_NOTE_CHARS + 1), "a\u{0}b".to_owned()] {
            assert_eq!(checked_note(&bad), Err(RequestRefusal::SystemNote));
        }
    }

    #[test]
    fn a_code_shows_nowhere() {
        let code = SecurityCode::new(" segredo-ficticio ").unwrap();
        assert_eq!(code.expose(), "segredo-ficticio");
        assert!(!format!("{code:?}").contains("segredo"));
        assert_eq!(
            SecurityCode::new(" ").err(),
            Some(SystemProblem::Missing(SystemField::Code))
        );
    }
}
