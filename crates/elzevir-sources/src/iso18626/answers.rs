// SPDX-License-Identifier: GPL-3.0-or-later
//! What a partner's system sends of what it was asked for, and what is answered to it
//! (docs/specs/circulation/interlibrary-loan.md, items 124 to 130).

use elzevir_app::interlibrary::partner_answers::{
    MAX_LABEL_CHARS, MAX_PARTNER_NOTE_CHARS, News, PartnerSays, WhyNot,
};
use jiff::Timestamp;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;

use super::{ENVELOPE, MAX_ANSWER_BYTES, NAMESPACE, VERSION, Writer, hour, read};

/// Most characters of what a header says of itself, which goes back in the confirmation.
const MAX_HEADER_CHARS: usize = 100;

/// What a header says, to be said back in the confirmation: Koha's own check wants it so.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Header {
    /// The list and the symbol of who answers.
    supplier: [String; 2],
    /// The list and the symbol of who asked.
    requester: [String; 2],
    /// The number the request went by.
    number: String,
    /// The moment it was written.
    sent: String,
    /// Why it was sent.
    reason: String,
}

/// What arrived at the address of the answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arrived {
    /// What a partner says of a request.
    Answer(Header, Box<PartnerSays>),
    /// A whole document that is another message, or says of no request.
    Other(Header),
    /// Nothing that can be read.
    Unreadable,
}

/// Why a message is not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// It cannot be read, or is another one.
    Message,
    /// No request went by its number.
    Number,
}

/// The texts of a message.
#[derive(Default)]
struct Found {
    header: Header,
    reference: String,
    status: String,
    answer: String,
    why: String,
    note: String,
    due: String,
    expected: String,
    label: String,
}

/// Reads `body`, whatever the order of its elements. A moment with no time zone is of
/// `zone`, that of the library.
///
/// Koha: `Koha::ILL::ISO18626::Request::progress_request` writes it.
#[must_use]
pub fn arrived(body: &[u8], zone: &TimeZone) -> Arrived {
    let mut found = Found::default();
    let whole = (body.len() <= MAX_ANSWER_BYTES)
        .then(|| std::str::from_utf8(body).ok())
        .flatten()
        .and_then(|text| read(text, |open, text| found.keep(open, text)));
    if whole.is_none() {
        return Arrived::Unreadable;
    }
    if found.header.number.is_empty() || (found.status.is_empty() && found.header.reason.is_empty())
    {
        return Arrived::Other(found.header);
    }
    let says = PartnerSays {
        number: found.header.number.clone(),
        reference: first(&found.reference, MAX_HEADER_CHARS),
        sent: found.header.sent.clone(),
        news: news(&found),
        why: why(&found.why),
        note: first(&found.note, MAX_PARTNER_NOTE_CHARS),
        due: day(&found.due, zone),
        expected: day(&found.expected, zone),
        label: first(&found.label, MAX_LABEL_CHARS),
    };
    Arrived::Answer(found.header, Box::new(says))
}

impl Found {
    fn keep(&mut self, open: &[&str], text: &str) {
        let ["supplyingAgencyMessage", inside @ ..] = open else {
            return;
        };
        let header = &mut self.header;
        let field = match inside {
            ["header", "supplyingAgencyId", "agencyIdType"] => &mut header.supplier[0],
            ["header", "supplyingAgencyId", "agencyIdValue"] => &mut header.supplier[1],
            ["header", "requestingAgencyId", "agencyIdType"] => &mut header.requester[0],
            ["header", "requestingAgencyId", "agencyIdValue"] => &mut header.requester[1],
            ["header", "requestingAgencyRequestId"] => &mut header.number,
            ["header", "timestamp"] => &mut header.sent,
            ["messageInfo", "reasonForMessage"] => &mut header.reason,
            ["header", "supplyingAgencyRequestId"] => &mut self.reference,
            ["messageInfo", "answerYesNo"] => &mut self.answer,
            ["messageInfo", "note"] => &mut self.note,
            ["messageInfo", "reasonUnfilled" | "reasonRetry"] => &mut self.why,
            ["statusInfo", "status"] => &mut self.status,
            ["statusInfo", "dueDate"] => &mut self.due,
            ["statusInfo", "expectedDeliveryDate"] => &mut self.expected,
            ["deliveryInfo", "itemId"] => &mut self.label,
            _ => return,
        };
        let is_of_header = matches!(inside, ["header", ..] | [_, "reasonForMessage"]);
        *field = if is_of_header {
            first(text, MAX_HEADER_CHARS)
        } else {
            text.to_owned()
        };
    }
}

/// The first `most` characters of `text`, without those that are not text.
fn first(text: &str, most: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(most)
        .collect()
}

fn news(found: &Found) -> News {
    if found.header.reason == "CancelResponse" {
        return match found.answer.as_str() {
            "Y" => News::CancelAgreed,
            "N" => News::CancelRefused,
            _ => News::Other,
        };
    }
    match found.status.as_str() {
        "RequestReceived" => News::HasRequest,
        "ExpectToSupply" | "WillSupply" => News::WillSend,
        "Loaned" => News::Lent,
        "CopyCompleted" => News::CopySent,
        "Unfilled" => News::Cannot,
        "RetryPossible" => News::AskAgain,
        "Cancelled" => News::CancelAgreed,
        "Recalled" => News::WantsBack,
        "Overdue" => News::Late,
        "LoanCompleted" | "CompletedWithoutReturn" => News::Completed,
        _ => News::Other,
    }
}

fn why(reason: &str) -> Option<WhyNot> {
    Some(match reason {
        "NonCirculating" => WhyNot::StaysInside,
        "NotAvailableForILL" => WhyNot::NotForLibraries,
        "NotHeld" => WhyNot::NotHeld,
        "NotOnShelf" => WhyNot::NotOnShelf,
        "PolicyProblem" => WhyNot::Rules,
        "PoorCondition" => WhyNot::PoorCondition,
        "AtBindery" => WhyNot::AtBinder,
        "CostExceedsMaxCost" => WhyNot::Cost,
        "CourierNotSupp" => WhyNot::Courier,
        "MultiVolAvail" => WhyNot::SeveralVolumes,
        "MustMeetLoanCondition" => WhyNot::Condition,
        "NotCurrentAvailableForILL" => WhyNot::NotNow,
        "NotFoundAsCited" => WhyNot::NotAsDescribed,
        "OnLoan" => WhyNot::OnLoan,
        "OnOrder" => WhyNot::OnOrder,
        "ReqDelDateNotPossible" => WhyNot::Day,
        "ReqDelMethodNotSupp" => WhyNot::Delivery,
        "ReqEditionNotPossible" => WhyNot::Edition,
        "ReqFormatNotPossible" => WhyNot::Format,
        "ReqPayMethodNotSupported" => WhyNot::Payment,
        "ReqServLevelNotSupp" => WhyNot::ServiceLevel,
        "ReqServTypeNotPossible" => WhyNot::Service,
        _ => return None,
    })
}

/// The day of a moment, in the library. Koha writes moments with no time zone.
fn day(moment: &str, zone: &TimeZone) -> Option<Date> {
    let day = match moment.parse::<Timestamp>() {
        Ok(moment) => moment.to_zoned(zone.clone()).date(),
        Err(_) => moment.parse::<DateTime>().ok()?.date(),
    };
    // Further than that it is a mistake, and no page could show it well.
    (1900..=2999).contains(&day.year()).then_some(day)
}

/// The confirmation of a message with this `header`, taken at `now`, or why it was not.
#[must_use]
pub fn confirm(header: &Header, taken: Result<(), Fault>, now: Timestamp) -> String {
    let mut out = Writer::new();
    out.raw(&format!(
        "<{ENVELOPE} xmlns=\"{NAMESPACE}\" xmlns:ill=\"{NAMESPACE}\" ill:version=\"{VERSION}\">"
    ));
    out.within("supplyingAgencyMessageConfirmation", |out| {
        out.within("confirmationHeader", |out| {
            for (name, [list, symbol]) in [
                ("supplyingAgencyId", &header.supplier),
                ("requestingAgencyId", &header.requester),
            ] {
                if !symbol.is_empty() {
                    out.within(name, |out| {
                        out.text("agencyIdType", list);
                        out.text("agencyIdValue", symbol);
                    });
                }
            }
            out.text("timestamp", &hour(now));
            out.text("requestingAgencyRequestId", &header.number);
            out.text("timestampReceived", &hour(now));
            let status = if taken.is_ok() { "OK" } else { "ERROR" };
            out.text("messageStatus", status);
        });
        out.text("reasonForMessage", &header.reason);
        if let Err(fault) = taken {
            out.within("errorData", |out| match fault {
                Fault::Message => {
                    out.text("errorType", "BadlyFormedMessage");
                }
                Fault::Number => {
                    out.text("errorType", "UnrecognisedDataValue");
                    out.text("errorValue", "requestingAgencyRequestId");
                }
            });
        }
    });
    out.raw(&format!("</{ENVELOPE}>"));
    out.0.to_string()
}
