// SPDX-License-Identifier: GPL-3.0-or-later
//! What is said of the connections, of the messages, and of what was refused.

use elzevir_app::edi::{
    Answer, EdiCommand, EdiKind, EdiRefusal, EdifactError, GivenBy, LeftOut, MAX_CODE,
    MAX_CONNECTIONS, MAX_DESCRIPTION, MAX_MESSAGES, MAX_REASON, Standing, Trouble, WhyLeftOut,
};
use elzevir_web_templates::I18n;

use crate::cash::counted;
use crate::patrons::shown;

/// What a message is for.
pub(super) fn kind(t: &I18n, kind: EdiKind) -> String {
    t.get(match kind {
        EdiKind::Quote => "edi-kind-quote",
        EdiKind::Response => "edi-kind-response",
        EdiKind::Invoice => "edi-kind-invoice",
    })
}

/// A message by what it is and its number.
pub(super) fn heading(t: &I18n, kind: EdiKind, number: &str) -> String {
    let key = match kind {
        EdiKind::Quote => "edi-quote-number",
        EdiKind::Response => "edi-response-number",
        EdiKind::Invoice => "edi-invoice-number",
    };
    t.get_with(key, "number", number)
}

/// Who gives a code.
pub(super) fn given_by(t: &I18n, one: GivenBy) -> String {
    t.get(match one {
        GivenBy::Ean => "edi-given-by-ean",
        GivenBy::San => "edi-given-by-san",
        GivenBy::Vendor => "edi-given-by-vendor",
        GivenBy::Library => "edi-given-by-library",
    })
}

/// How a message stands.
pub(super) fn standing(t: &I18n, standing: &Standing) -> String {
    match standing {
        Standing::Waiting => t.get("edi-standing-waiting"),
        Standing::Done => t.get("edi-standing-done"),
        Standing::SetAside(reason) => t.get_with("edi-standing-set-aside-for", "reason", reason),
    }
}

/// Why something was refused: the fact, the value, and the next step.
pub(super) fn said(t: &I18n, refusal: &EdiRefusal) -> String {
    let most = |key: &str, most: usize| t.get_with(key, "most", &most.to_string());
    match refusal {
        EdiRefusal::BadDescription => most("edi-refused-bad-description", MAX_DESCRIPTION),
        EdiRefusal::BadCode => most("edi-refused-bad-code", MAX_CODE),
        EdiRefusal::NoKind => t.get("edi-refused-no-kind"),
        EdiRefusal::TooManyConnections => most("edi-refused-too-many-connections", MAX_CONNECTIONS),
        EdiRefusal::CodeTaken(other) => t.get_with("edi-refused-code-taken", "connection", other),
        EdiRefusal::CodeTwice(code) => t.get_with("edi-refused-code-twice", "code", code),
        EdiRefusal::UnknownVendor => t.get("edi-refused-unknown-vendor"),
        EdiRefusal::UnknownBranch => t.get("edi-refused-unknown-branch"),
        EdiRefusal::UnknownConnection => t.get("edi-refused-unknown-connection"),
        EdiRefusal::Stale => t.get("edi-refused-stale"),
        EdiRefusal::HasMessages(messages) => {
            t.get_numbers("edi-refused-has-messages", &[("messages", *messages)])
        }
        EdiRefusal::Unreadable(error) => unreadable(t, error),
        EdiRefusal::TooManyMessages => most("edi-refused-too-many-messages", MAX_MESSAGES),
        EdiRefusal::NothingToKeep(_) => t.get("edi-refused-nothing-to-keep"),
        EdiRefusal::UnknownMessage => t.get("edi-refused-unknown-message"),
        EdiRefusal::BadReason => most("edi-refused-bad-reason", MAX_REASON),
        EdiRefusal::StandsSo => t.get("edi-refused-stands-so"),
    }
}

/// What is wrong with a file (item 29).
fn unreadable(t: &I18n, error: &EdifactError) -> String {
    match error {
        EdifactError::TooLarge(_) => t.get("edi-refused-file-too-large"),
        EdifactError::TooManySegments => t.get("edi-refused-file-too-many-segments"),
        EdifactError::SegmentTooLong(at) => {
            t.get_with("edi-refused-file-segment-too-long", "at", &at.to_string())
        }
        EdifactError::BadMarks => t.get("edi-refused-file-bad-marks"),
        EdifactError::NotEdifact => t.get("edi-refused-file-not-edifact"),
        EdifactError::Truncated => t.get("edi-refused-file-truncated"),
        EdifactError::OutOfPlace { at, tag } => t.get_texts(
            "edi-refused-file-out-of-place",
            &[("at", &at.to_string()), ("tag", tag)],
        ),
    }
}

/// Why a message of a file was left out (item 30).
pub(super) fn left(t: &I18n, one: &LeftOut) -> String {
    let why = match &one.why {
        WhyLeftOut::UnknownSender(code) => t.get_with("edi-left-unknown-sender", "code", code),
        WhyLeftOut::ConnectionOff(name) => {
            t.get_with("edi-left-connection-off", "connection", name)
        }
        WhyLeftOut::NotFromIt(of) => t.get_with("edi-left-not-from-it", "kind", &kind(t, *of)),
        WhyLeftOut::OtherKind(code) => t.get_with("edi-left-other-kind", "code", code),
        WhyLeftOut::CameBefore(day) => t.get_with("edi-left-came-before", "day", &shown(t, *day)),
    };
    t.get_texts("edi-left", &[("number", &one.number), ("why", &why)])
}

/// What does not add up in a message (item 7).
pub(super) fn trouble(t: &I18n, trouble: &Trouble) -> String {
    let counts = |key: &str, said: &str, found: usize| {
        t.get_texts(key, &[("said", said), ("found", &found.to_string())])
    };
    match trouble {
        Trouble::UnknownCharacters(set) => t.get_with("edi-trouble-characters", "set", set),
        Trouble::Messages { said, found } => counts("edi-trouble-messages", said, *found),
        Trouble::Segments { said, found } => counts("edi-trouble-segments", said, *found),
        Trouble::Lines { said, found } => counts("edi-trouble-lines", said, *found),
        Trouble::Reference { opened, closed } => t.get_texts(
            "edi-trouble-reference",
            &[("opened", opened), ("closed", closed)],
        ),
        Trouble::Unreadable { line, what, text } => t.get_texts(
            if line.is_empty() {
                "edi-trouble-unreadable"
            } else {
                "edi-trouble-unreadable-line"
            },
            &[("line", line), ("what", what), ("text", text)],
        ),
    }
}

/// What a whole message does; `None` for the original, and for what the standard does not
/// say.
pub(super) fn function(t: &I18n, kind: EdiKind, code: &str) -> Option<String> {
    let key = match code {
        "1" => "edi-function-cancels",
        // Of a response, the order is what changes, and not a message that came before.
        "4" if kind == EdiKind::Response => "edi-function-amends",
        "4" => "edi-function-changes",
        "7" => "edi-function-again",
        "27" => "edi-function-refuses",
        "29" => "edi-function-accepts",
        _ => return None,
    };
    Some(t.get(key))
}

/// What was done with a line; `None` when it does not say.
///
/// Koha: `Koha::Edifact::Line::_translate_action`
pub(super) fn action(t: &I18n, code: &str) -> Option<String> {
    let key = match code {
        "" => return None,
        "2" => "edi-action-cancelled",
        "3" => "edi-action-change",
        "4" => "edi-action-none",
        "5" => "edi-action-accepted",
        "10" => "edi-action-not-found",
        "24" => "edi-action-accepted-changed",
        other => return Some(t.get_with("edi-action-other", "code", other)),
    };
    Some(t.get(key))
}

/// What the vendor says of a line by a code.
pub(super) fn answer(t: &I18n, answer: &Answer) -> String {
    match answer {
        Answer::Known(code) => t.get(&format!("edi-answer-{code}")),
        Answer::Other(code) => t.get_with("edi-answer-other", "code", code),
    }
}

/// How many copies, with what the number is.
pub(super) fn copies(t: &I18n, (code, count): &(String, u32)) -> String {
    let key = match code.as_str() {
        "1" => "edi-copies-offered",
        "21" => "edi-copies-ordered",
        "12" => "edi-copies-sent",
        "47" => "edi-copies-invoiced",
        "83" => "edi-copies-to-come",
        _ => "edi-copies-other",
    };
    t.get_with(key, "count", &count.to_string())
}

/// The price of one copy, with what it is.
pub(super) fn price(t: &I18n, code: &str, amount: &str) -> String {
    let key = match code {
        "AAA" => "edi-price-net",
        "AAB" => "edi-price-gross",
        "AAE" => "edi-price-list",
        "AAF" => "edi-price-all",
        _ => "edi-price-other",
    };
    t.get_with(key, "amount", amount)
}

/// What a command did, for the History (item 35).
pub(crate) fn logged(t: &I18n, command: &EdiCommand) -> String {
    match command {
        EdiCommand::Connect(details) => {
            t.get_with("trail-edi-connected", "name", details.description.trim())
        }
        EdiCommand::Change { details, .. } => t.get_with(
            if details.on {
                "trail-edi-changed-on"
            } else {
                "trail-edi-changed-off"
            },
            "name",
            details.description.trim(),
        ),
        EdiCommand::Remove { .. } => t.get("trail-edi-removed"),
        EdiCommand::SetOwnCodes { codes, .. } => counted(t, "trail-edi-own-codes", codes.len()),
        EdiCommand::Receive(file) => t.get_with("trail-edi-received", "file", &file.name),
        EdiCommand::Stand { standing, .. } => match standing {
            Standing::Waiting => t.get("trail-edi-waits-again"),
            Standing::Done => t.get("trail-edi-done"),
            Standing::SetAside(reason) => {
                t.get_with("trail-edi-set-aside", "reason", reason.trim())
            }
        },
    }
}
