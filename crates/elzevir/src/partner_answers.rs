// SPDX-License-Identifier: GPL-3.0-or-later
//! What the systems of the partner libraries send, from the message to the store
//! (docs/specs/circulation/interlibrary-loan.md, section 16).

use std::sync::Arc;

use elzevir_app::interlibrary::partner_answers::{
    AnswerDoor, NotKept, NotTaken, PartnerAnswers, Reply, WhyNot,
};
use elzevir_sources::iso18626::{Arrived, Fault, Header, arrived, confirm};
use jiff::Zoned;

/// The address of the answers, over the store that keeps them.
pub struct PartnerDoor(pub Arc<dyn PartnerAnswers>);

impl AnswerDoor for PartnerDoor {
    fn is_open(&self) -> Result<bool, NotTaken> {
        self.0.awaits_answers()
    }

    fn hear(
        &self,
        message: &[u8],
        at: &Zoned,
        reason: &dyn Fn(Option<WhyNot>) -> String,
    ) -> Result<Reply, NotTaken> {
        let (header, taken) = match arrived(message, at.time_zone()) {
            Arrived::Answer(header, says) => {
                let why = reason(says.why);
                let taken = match self.0.take(*says, why, at.clone())? {
                    Ok(_) | Err(NotKept::Again) => Ok(()),
                    Err(NotKept::Unknown) => Err(Fault::Number),
                    Err(NotKept::Full) => Err(Fault::Message),
                };
                (header, taken)
            }
            Arrived::Other(header) => (header, Err(Fault::Message)),
            Arrived::Unreadable => (Header::default(), Err(Fault::Message)),
        };
        Ok(Reply {
            document: confirm(&header, taken, at.timestamp()),
            wrong_number: taken == Err(Fault::Number),
        })
    }
}
