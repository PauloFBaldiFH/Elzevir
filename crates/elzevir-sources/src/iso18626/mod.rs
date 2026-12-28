// SPDX-License-Identifier: GPL-3.0-or-later
//! The messages of ISO 18626 (2021-3) between this library and a partner's system
//! (docs/specs/circulation/interlibrary-loan.md, sections 15 to 17).
//!
//! This is the only place with the words of the standard: no table and no other module has
//! them (ADR 0040, item 8). It writes and reads text; who sends it is elsewhere.

use elzevir_app::interlibrary::partner_system::{
    PartnerSystem, SecurityCode, Symbol, SystemAsk, SystemRefusal,
};
use elzevir_app::interlibrary::partner_told::{ToTell, Told};
use elzevir_domain::catalog::isbn13;
use elzevir_domain::interlibrary::RequestKind;
use elzevir_domain::serial::cover_code::Issn;
use jiff::{Timestamp, Unit};
use quick_xml::events::{BytesRef, Event};
use zeroize::Zeroizing;

/// The largest answer read (item 119).
pub const MAX_ANSWER_BYTES: usize = 64 * 1024;
/// The deepest element read: a confirmation is three deep, in its envelope.
const MAX_DEPTH: usize = 16;
/// Most characters kept of what a partner says of a refusal.
const MAX_SAID_CHARS: usize = 300;

const NAMESPACE: &str = "http://illtransactions.org/2013/iso18626";
/// The element around every message.
const ENVELOPE: &str = "ISO18626Message";
const VERSION: &str = "2021-3";

mod answers;

pub use answers::{Arrived, Fault, Header, arrived, confirm};

/// An element being written, with its children in the order of the standard.
struct Writer(Zeroizing<String>);

impl Writer {
    fn new() -> Self {
        // With room for a whole message, so that the code is not left in a buffer that was
        // outgrown.
        let mut text = String::with_capacity(MAX_ANSWER_BYTES);
        text.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
        Self(Zeroizing::new(text))
    }

    fn raw(&mut self, text: &str) {
        self.0.push_str(text);
    }

    fn within(&mut self, name: &str, children: impl FnOnce(&mut Self)) {
        self.0.extend(["<", name, ">"]);
        children(self);
        self.0.extend(["</", name, ">"]);
    }

    /// An element with `text`, or none when there is no text.
    fn text(&mut self, name: &str, text: &str) {
        let text = text.trim();
        if !text.is_empty() {
            self.within(name, |inner| {
                inner.raw(&quick_xml::escape::escape(text));
            });
        }
    }

    fn agency(&mut self, name: &str, symbol: &Symbol) {
        self.within(name, |inner| {
            inner.text("agencyIdType", symbol.list.name());
            inner.text("agencyIdValue", &symbol.value);
        });
    }
}

/// The hour as the standard writes it.
fn hour(at: Timestamp) -> String {
    // Rounding to a second fails only at the end of time, where the hour goes as it is.
    at.round(Unit::Second).unwrap_or(at).to_string()
}

/// The message that asks for `ask` by `number`, sent at `now` to `system` with its `code`
/// (item 118).
#[must_use]
pub fn request(
    (system, code): (&PartnerSystem, &SecurityCode),
    (number, now): (&str, Timestamp),
    ask: &SystemAsk,
) -> Zeroizing<String> {
    enveloped("request", |out| {
        header(out, (system, code), (number, ""), now);
        described(out, ask);
        out.within("serviceInfo", |out| {
            out.text("requestType", "New");
            out.text(
                "serviceType",
                match ask.kind {
                    RequestKind::Loan => "Loan",
                    RequestKind::Copy => "Copy",
                },
            );
            if let Some(until) = ask.needed_before {
                out.text("needBeforeDate", &hour(until));
            }
            out.text("note", &ask.note);
        });
        if !ask.branch.trim().is_empty() {
            out.within("requestingAgencyInfo", |out| out.text("name", &ask.branch));
        }
    })
}

/// The message that tells `system`, with its `code`, what `told` says, sent at `now`
/// (item 134).
#[must_use]
pub fn action(
    from: (&PartnerSystem, &SecurityCode),
    told: &ToTell,
    now: Timestamp,
) -> Zeroizing<String> {
    enveloped("requestingAgencyMessage", |out| {
        header(out, from, (&told.number, &told.reference), now);
        out.text(
            "action",
            match told.what {
                Told::Arrived => "Received",
                Told::SentBack => "ShippedReturn",
                Told::NoLonger => "Cancel",
                Told::WhereIsIt => "StatusRequest",
            },
        );
    })
}

/// A whole document with the message `name`.
fn enveloped(name: &str, children: impl FnOnce(&mut Writer)) -> Zeroizing<String> {
    let mut out = Writer::new();
    out.raw(&format!(
        "<{ENVELOPE} xmlns=\"{NAMESPACE}\" xmlns:ill=\"{NAMESPACE}\" ill:version=\"{VERSION}\">"
    ));
    out.within(name, children);
    out.raw(&format!("</{ENVELOPE}>"));
    out.0
}

/// Who writes to whom, about the request that is `ours` here and `theirs` there.
fn header(
    out: &mut Writer,
    (system, code): (&PartnerSystem, &SecurityCode),
    (ours, theirs): (&str, &str),
    now: Timestamp,
) {
    out.within("header", |out| {
        out.agency("supplyingAgencyId", &system.theirs);
        out.agency("requestingAgencyId", &system.ours);
        out.text("timestamp", &hour(now));
        out.text("requestingAgencyRequestId", ours);
        out.text("supplyingAgencyRequestId", theirs);
        out.within("requestingAgencyAuthentication", |out| {
            out.text("accountId", &system.account);
            out.text("securityCode", code.expose());
        });
    });
}

/// What is asked for. Of a part, the title is that of what it is in.
fn described(out: &mut Writer, ask: &SystemAsk) {
    let work = &ask.work;
    let is_part = ask.kind == RequestKind::Copy && !work.container.trim().is_empty();
    out.within("bibliographicInfo", |out| {
        if is_part {
            out.text("title", &work.container);
        } else {
            out.text("title", &work.title);
            out.text("author", &work.author);
        }
        out.text("edition", &work.edition);
        if is_part {
            out.text("titleOfComponent", &work.title);
            out.text("authorOfComponent", &work.author);
        }
        out.text("volume", &work.volume);
        out.text("issue", &work.issue);
        out.text("pagesRequested", &work.pages);
        if let Some((code, number)) = identifier(&work.number) {
            out.within("bibliographicItemId", |out| {
                out.text("bibliographicItemIdentifierCode", code);
                out.text("bibliographicItemIdentifier", &number);
            });
        }
    });
    if [&work.publisher, &work.year]
        .iter()
        .any(|text| !text.trim().is_empty())
    {
        out.within("publicationInfo", |out| {
            out.text("publisher", &work.publisher);
            out.text("publicationDate", &work.year);
        });
    }
}

/// The number described, when it is one the standard names.
fn identifier(number: &str) -> Option<(&'static str, String)> {
    let number = number.trim();
    if let Some(issn) = Issn::read(number) {
        return Some(("ISSN", issn.to_string()));
    }
    isbn13(number).map(|isbn| ("ISBN", isbn))
}

/// What a partner's system answered to a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirmation {
    /// It took it.
    Taken,
    /// It refused it.
    Refused {
        /// Why.
        why: SystemRefusal,
        /// What it said, as it said it; empty when nothing.
        said: String,
    },
}

/// The confirmation of a request, or of an action on one, in `body`, whatever the order of its elements; `None` when
/// it is not one.
///
/// Koha: `Koha::ILL::ISO18626::confirmation_response` writes it.
#[must_use]
pub fn confirmation(body: &[u8]) -> Option<Confirmation> {
    if body.len() > MAX_ANSWER_BYTES {
        return None;
    }
    let mut found = Found::default();
    read(std::str::from_utf8(body).ok()?, |open, text| {
        found.keep(open, text);
    })?;
    match found.status?.as_str() {
        "OK" => Some(Confirmation::Taken),
        "ERROR" => {
            let [kind, value, message] =
                [found.kind, found.value, found.message].map(Option::unwrap_or_default);
            Some(Confirmation::Refused {
                why: refusal(&kind, &value),
                said: [value, message]
                    .iter()
                    .filter(|text| !text.is_empty())
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(": ")
                    .chars()
                    .take(MAX_SAID_CHARS)
                    .collect(),
            })
        }
        _ => None,
    }
}

/// Why a partner refused, from what it wrote. Koha says a wrong account in the value, with
/// no type; the standard has no type for it.
fn refusal(kind: &str, value: &str) -> SystemRefusal {
    if value.trim() == "AuthenticationFailed" {
        return SystemRefusal::Account;
    }
    match kind {
        "BadlyFormedMessage" => SystemRefusal::Message,
        // Koha has both ways of writing these.
        "UnrecognizedDataValue"
        | "UnrecognizedDataElement"
        | "UnrecognisedDataValue"
        | "UnrecognisedDataElement" => SystemRefusal::Value,
        "UnsupportedActionType" | "UnsupportedReasonForMessageType" => SystemRefusal::Action,
        _ => SystemRefusal::Other,
    }
}

/// The texts of a confirmation.
#[derive(Default)]
struct Found {
    status: Option<String>,
    kind: Option<String>,
    value: Option<String>,
    message: Option<String>,
}

/// Gives `keep` the path and the text of each element of `document`, without the envelope;
/// `None` when it is refused, which is when it is not whole, has a DTD, an entity that is not of
/// XML, or is too deep.
pub(crate) fn read(document: &str, mut keep: impl FnMut(&[&str], &str)) -> Option<()> {
    let mut reader = quick_xml::Reader::from_str(document);
    let mut open: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut ended = false;
    loop {
        match reader.read_event().ok()? {
            Event::Start(start) => {
                if ended || open.len() >= MAX_DEPTH {
                    return None;
                }
                open.push(local(start.local_name().as_ref())?);
                text.clear();
            }
            Event::End(_) => {
                let path: Vec<&str> = open.iter().map(String::as_str).collect();
                match path.as_slice() {
                    [ENVELOPE, inside @ ..] => keep(inside, text.trim()),
                    whole => keep(whole, text.trim()),
                }
                open.pop()?;
                text.clear();
                ended = open.is_empty();
            }
            Event::Text(more) => text.push_str(&more.decode().ok()?),
            Event::CData(more) => text.push_str(&more.decode().ok()?),
            Event::GeneralRef(more) => text.push_str(&character(&more)?),
            Event::DocType(_) => return None,
            Event::Eof => return (ended && open.is_empty()).then_some(()),
            Event::Empty(_) | Event::Comment(_) | Event::Decl(_) | Event::PI(_) => {}
        }
    }
}

fn local(name: &[u8]) -> Option<String> {
    std::str::from_utf8(name).ok().map(str::to_owned)
}

fn character(reference: &BytesRef<'_>) -> Option<String> {
    if let Some(character) = reference.resolve_char_ref().ok()? {
        return Some(character.to_string());
    }
    quick_xml::escape::resolve_xml_entity(&reference.decode().ok()?).map(str::to_owned)
}

impl Found {
    /// Keeps `text`, that of the innermost of `open`, when it is one of a confirmation.
    fn keep(&mut self, open: &[&str], text: &str) {
        let [
            "requestConfirmation" | "requestingAgencyMessageConfirmation",
            inside @ ..,
        ] = open
        else {
            return;
        };
        let field = match inside {
            ["confirmationHeader", "messageStatus"] => &mut self.status,
            ["errorData", "errorType"] => &mut self.kind,
            ["errorData", "errorValue"] => &mut self.value,
            ["errorData", "errorMessage"] => &mut self.message,
            _ => return,
        };
        *field = Some(text.to_owned());
    }
}
