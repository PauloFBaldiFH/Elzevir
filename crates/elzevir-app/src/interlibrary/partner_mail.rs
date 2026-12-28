// SPDX-License-Identifier: GPL-3.0-or-later
//! Partner libraries asked by e-mail for a book or a copy
//! (docs/specs/circulation/interlibrary-loan.md, section 8).

use elzevir_domain::interlibrary::RequestKind;
use elzevir_domain::notice_text::NoticeText;
use jiff::civil::Date;

use super::partners::{Partner, PartnerId};
use super::requests::{
    Act, Request, RequestCommand, RequestError, RequestId, RequestRefusal, Requests,
};
use crate::notices::MailNowError;
use crate::registries::BranchContact;
use crate::serial_claims::Recipient;
use crate::staff::StaffId;

/// Why a partner has no box (item 67).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotMailed {
    /// It has no e-mail address.
    NoAddress,
    /// It was asked, and has not answered.
    StillWaits,
}

/// A partner in use that supplies what is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Supplier {
    /// Which one.
    pub id: PartnerId,
    /// Its name.
    pub name: String,
    /// Its e-mail address; empty when it has none.
    pub email: String,
    /// Why it cannot be asked by e-mail now.
    pub not_mailed: Option<NotMailed>,
}

/// What the message to the partners is written from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartnerMail {
    /// The request, whose patron the message never names.
    pub request: Request,
    /// The partners, by name.
    pub suppliers: Vec<Supplier>,
    /// How people reach the branch of the request.
    pub contact: BranchContact,
    /// The text of the branch, or that of the library; `None` for the built-in one.
    pub text: Option<NoticeText>,
    /// Where the answer goes; `None` for the reply address of the notices (item 70).
    pub reply_to: Option<String>,
}

impl PartnerMail {
    /// Those of `partners` that supply what `request` asks for, each with why it cannot be
    /// asked by e-mail now.
    #[must_use]
    pub fn suppliers(request: &Request, partners: Vec<Partner>) -> Vec<Supplier> {
        partners
            .into_iter()
            .filter(|one| one.details.in_use && one.supplies(request.row.kind))
            .map(|one| Supplier {
                not_mailed: if request.waits_for(one.id) {
                    Some(NotMailed::StillWaits)
                } else if one.details.email.trim().is_empty() {
                    Some(NotMailed::NoAddress)
                } else {
                    None
                },
                id: one.id,
                name: one.details.name,
                email: one.details.email,
            })
            .collect()
    }

    /// The partners `chosen`, in the order of the page (item 68).
    ///
    /// # Errors
    ///
    /// Why one of them, or none, cannot be asked: then nothing goes to any.
    pub fn chosen(&self, chosen: &[PartnerId]) -> Result<Vec<&Supplier>, RequestRefusal> {
        if chosen.is_empty() {
            return Err(RequestRefusal::NobodyChosen);
        }
        if chosen
            .iter()
            .any(|id| !self.suppliers.iter().any(|one| one.id == *id))
        {
            return Err(RequestRefusal::UnknownPartner);
        }
        self.suppliers
            .iter()
            .filter(|one| chosen.contains(&one.id))
            .map(|one| match one.not_mailed {
                None => Ok(one),
                Some(NotMailed::NoAddress) => Err(RequestRefusal::NoPartnerMail(one.name.clone())),
                Some(NotMailed::StillWaits) => Err(RequestRefusal::StillWaits(one.name.clone())),
            })
            .collect()
    }
}

impl Partner {
    /// Whether it supplies `kind`.
    #[must_use]
    pub const fn supplies(&self, kind: RequestKind) -> bool {
        match kind {
            RequestKind::Loan => self.details.lends_books,
            RequestKind::Copy => self.details.sends_copies,
        }
    }
}

/// A message to one partner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskMessage {
    /// Who it goes to.
    pub to: Recipient,
    /// Where its answer goes; `None` for the reply address of the notices.
    pub reply_to: Option<String>,
    /// What it says.
    pub text: NoticeText,
}

/// The library's mail server for what is asked of a partner, which goes at once and not
/// through the notice queue (item 69).
pub trait AskMail: Send + Sync {
    /// Sends `message` from the sender of the notices.
    ///
    /// Koha: `Koha::ILL::Request::generic_confirm`.
    ///
    /// # Errors
    ///
    /// When an address does not read, or the server refuses or cannot be reached.
    fn send_ask(&self, message: &AskMessage) -> Result<(), MailNowError>;
}

/// What became of the messages to the partners (item 69), each partner by its name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AskedByMail {
    /// Asked, and kept as asked.
    pub asked: Vec<String>,
    /// The message did not go, and nothing was kept.
    pub not_sent: Vec<String>,
    /// The message went, and could not be kept.
    pub not_kept: Vec<String>,
    /// Not tried, for one before it could not be kept.
    pub not_tried: Vec<String>,
}

/// Sends each of `messages` and keeps each partner whose message went as asked. Blocking,
/// so that whoever closes the page meanwhile does not leave one sent and not kept.
///
/// Koha: `Koha::ILL::Request::generic_confirm`.
pub fn ask_by_mail(
    (port, mail): (&dyn Requests, &dyn AskMail),
    (actor, request, on): (StaffId, RequestId, Date),
    messages: &[(PartnerId, AskMessage)],
) -> AskedByMail {
    let mut done = AskedByMail::default();
    for (partner, message) in messages {
        let name = message.to.name.clone();
        if !done.not_kept.is_empty() {
            done.not_tried.push(name);
        } else if mail.send_ask(message).is_err() {
            // The mail server's own log line says it; the page names the partner.
            done.not_sent.push(name);
        } else if keep(port, (actor, request, on), *partner).is_err() {
            done.not_kept.push(name);
        } else {
            done.asked.push(name);
        }
    }
    done
}

/// Keeps that `partner` was asked. What went is kept over a change made meanwhile, so the
/// version is that of now.
fn keep(
    port: &dyn Requests,
    (actor, request, on): (StaffId, RequestId, Date),
    partner: PartnerId,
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
            by_mail: true,
            system_number: String::new(),
        },
        on,
        tell: None,
    };
    port.write_request(actor, command).map(drop)
}
