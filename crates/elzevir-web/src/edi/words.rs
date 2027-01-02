// SPDX-License-Identifier: GPL-3.0-or-later
//! What is said of the connections, of the messages, and of what was refused.

use elzevir_app::edi::{
    Answer, EdiCommand, EdiKind, EdiMessage, EdiRefusal, EdifactError, Fault, FaultKind, GivenBy,
    LeftOut, LineFate, LineSeen, LineTrouble, MAX_CODE, MAX_CONNECTIONS, MAX_DESCRIPTION,
    MAX_DIRECTORY, MAX_MESSAGES, MAX_ORDER_NUMBER, MAX_ORDER_RECORDS, MAX_REASON, MAX_RULE_VALUE,
    MAX_RULES, MAX_USER, MessageSeen, RecordTrouble, Standing, Trouble, VendorSaid, WhyLeftOut,
    WhyNothing,
};
use elzevir_app::invoices::InvoiceChangeRefusal;
use elzevir_domain::acquisitions::receipt::ReceiptRefusal;
use elzevir_web_templates::I18n;

use crate::cash::counted;
use crate::order_file_page::{file_problem_text, problem_text};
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

/// A message by what it is and its number, or a MARC file by its name.
pub(super) fn document(t: &I18n, message: &EdiMessage) -> String {
    if message.marc {
        t.get_with("edi-marc-file", "name", &message.file_name)
    } else {
        heading(t, message.kind, &message.number)
    }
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
        EdiRefusal::BadFolder => t.get("edi-refused-folder"),
        EdiRefusal::FolderTaken(other) => {
            t.get_with("edi-refused-folder-taken", "connection", other)
        }
        EdiRefusal::FolderAndServer => t.get("edi-refused-folder-and-server"),
        EdiRefusal::BadHost => t.get("edi-refused-host"),
        EdiRefusal::BadUser => most("edi-refused-user", MAX_USER),
        EdiRefusal::BadDirectory => most("edi-refused-directory", MAX_DIRECTORY),
        EdiRefusal::KeyWithoutSftp => t.get("edi-refused-key-without-sftp"),
        EdiRefusal::BadSecret => t.get("edi-refused-secret"),
        EdiRefusal::NoServer => t.get("edi-refused-no-server"),
        EdiRefusal::UnknownGroup => t.get("edi-refused-unknown-group"),
        EdiRefusal::GroupOpen => t.get("edi-refused-group-open"),
        EdiRefusal::OfBasket(basket, why) => t.get_texts(
            "edi-refused-of-basket",
            &[("basket", &basket.0.to_string()), ("why", &said(t, why))],
        ),
        EdiRefusal::BadField => t.get("edi-refused-field"),
        EdiRefusal::BadRuleValue => most("edi-refused-rule-value", MAX_RULE_VALUE),
        EdiRefusal::UnknownRule => t.get("edi-refused-unknown-rule"),
        EdiRefusal::TooManyRules => most("edi-refused-too-many-rules", MAX_RULES),
        EdiRefusal::MarcOfWhom => t.get("edi-refused-marc-of-whom"),
        EdiRefusal::NoRecords => t.get("edi-refused-no-records"),
        EdiRefusal::TooManyRecords => t.get_numbers(
            "edi-refused-too-many-records",
            &[("most", MAX_ORDER_RECORDS)],
        ),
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
        EdiRefusal::NotAResponse => t.get("edi-refused-not-a-response"),
        EdiRefusal::IsTest => t.get("edi-refused-is-test"),
        EdiRefusal::Applied => t.get("edi-refused-applied"),
        EdiRefusal::NotWaiting => t.get("edi-refused-not-waiting"),
        EdiRefusal::NothingToApply => t.get("edi-refused-nothing-to-apply"),
        EdiRefusal::BasketNotYours(basket) => t.get_with(
            "edi-refused-basket-not-yours",
            "basket",
            &basket.0.to_string(),
        ),
        EdiRefusal::NotAQuote => t.get("edi-refused-not-a-quote"),
        EdiRefusal::NotAnInvoice => t.get("edi-refused-not-an-invoice"),
        EdiRefusal::UnknownFund => t.get("edi-refused-unknown-fund"),
        EdiRefusal::CurrencyNotOffered(code) => {
            t.get_with("edi-refused-currency", "currency", code)
        }
        EdiRefusal::LineInTrouble(at, trouble) => of_a_line(t, *at, &line_trouble(t, trouble)),
        EdiRefusal::Basket(why) => {
            t.get_with("edi-refused-basket", "why", &t.get(why.message_key()))
        }
        EdiRefusal::OrderLine(at, why) => of_a_line(t, *at, &t.get(why.message_key())),
        EdiRefusal::Invoice(why) => {
            t.get_with("edi-refused-invoice", "why", &t.get(why.message_key()))
        }
        EdiRefusal::Receipt(
            at,
            InvoiceChangeRefusal::Receipt(ReceiptRefusal::BeforeOrder { entered }),
        ) => {
            let why = t.get_with("edi-refused-before-order", "day", &shown(t, *entered));
            of_a_line(t, *at, &why)
        }
        EdiRefusal::Receipt(at, why) => of_a_line(t, *at, &t.get(why.message_key())),
        EdiRefusal::OrdersTaken(other) => {
            t.get_with("edi-refused-orders-taken", "connection", other)
        }
        EdiRefusal::NoOrdersConnection => t.get("edi-refused-no-orders-connection"),
        EdiRefusal::UnknownBasket => t.get("edi-refused-unknown-basket"),
        EdiRefusal::NotYours => t.get("edi-refused-not-yours"),
        EdiRefusal::BasketOpen => t.get("edi-refused-basket-open"),
        EdiRefusal::NothingOrdered => t.get("edi-refused-nothing-ordered"),
        EdiRefusal::NoOwnCode => t.get("edi-refused-no-own-code"),
        EdiRefusal::MixedCurrencies => t.get("edi-refused-mixed-currencies"),
        EdiRefusal::NameTooLong => most("edi-refused-name-too-long", MAX_ORDER_NUMBER),
        EdiRefusal::NameTaken(other) => {
            t.get_with("edi-refused-name-taken", "basket", &other.0.to_string())
        }
        EdiRefusal::OrderChanged => t.get("edi-refused-order-changed"),
    }
}

/// Why nothing was done, for what is wrong with the line `at` of the message.
fn of_a_line(t: &I18n, at: usize, why: &str) -> String {
    t.get_texts(
        "edi-refused-line",
        &[("line", &at.to_string()), ("why", why)],
    )
}

/// Why a line of a quote or of an invoice cannot be applied (items 60 to 62, 71 and 72).
pub(super) fn line_trouble(t: &I18n, trouble: &LineTrouble) -> String {
    let two = |key: &str, one: (&str, String), other: (&str, String)| {
        t.get_texts(key, &[(one.0, &one.1), (other.0, &other.1)])
    };
    match trouble {
        LineTrouble::NoTitle => t.get("edi-line-no-title"),
        LineTrouble::BadRecord => t.get("edi-line-bad-record"),
        LineTrouble::BadQuantity(copies) => {
            t.get_with("edi-line-bad-quantity", "copies", &copies.to_string())
        }
        LineTrouble::CopiesDiffer { said, described } => two(
            "edi-line-copies-differ",
            ("said", said.to_string()),
            ("described", described.to_string()),
        ),
        LineTrouble::NoFund(_) => t.get("edi-line-no-fund"),
        LineTrouble::NoBranch(_) => t.get("edi-line-no-branch"),
        LineTrouble::NoPolicy(_) => t.get("edi-line-no-policy"),
        LineTrouble::NoOrderLine => t.get("edi-line-no-order-line"),
        LineTrouble::TwoOrderLines => t.get("edi-line-two-order-lines"),
        LineTrouble::OtherVendor => t.get("edi-line-other-vendor"),
        LineTrouble::Cancelled => t.get("edi-line-cancelled"),
        LineTrouble::Received => t.get("edi-line-received"),
        LineTrouble::NotOrdered => t.get("edi-line-not-ordered"),
        LineTrouble::TooMany { invoiced, waiting } => two(
            "edi-line-too-many",
            ("invoiced", invoiced.to_string()),
            ("waiting", waiting.to_string()),
        ),
        LineTrouble::NoPrice => t.get("edi-line-no-price"),
        LineTrouble::BarcodeTaken(barcode) => {
            t.get_with("edi-line-barcode-taken", "barcode", barcode)
        }
        LineTrouble::Record(RecordTrouble::Unreadable) => t.get("edi-line-unreadable"),
        LineTrouble::Record(RecordTrouble::Fields(why)) => {
            t.get_with("edi-line-of-file", "why", &file_problem_text(t, why))
        }
        LineTrouble::Record(RecordTrouble::Value(why)) => {
            t.get_with("edi-line-of-file", "why", &problem_text(t, why))
        }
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

/// What a vendor says of a line in words: the codes of the trade spelled out, and what it
/// wrote.
pub(super) fn of_line(t: &I18n, line: &LineSeen) -> Vec<String> {
    (line.answers.iter().map(|one| answer(t, one)))
        .chain(line.notes.iter().cloned())
        .collect()
}

/// What applying a response does to a line (item 50).
pub(super) fn fate(t: &I18n, fate: LineFate) -> String {
    t.get(match fate {
        LineFate::Cancels(_) => "edi-fate-cancels",
        LineFate::Says(_) => "edi-fate-says",
        LineFate::Nothing(WhyNothing::NoSuchLine) => "edi-fate-no-such-line",
        LineFate::Nothing(WhyNothing::TwoLines) => "edi-fate-two-lines",
        LineFate::Nothing(WhyNothing::OtherVendor) => "edi-fate-other-vendor",
        LineFate::Nothing(WhyNothing::CancelledBefore) => "edi-fate-cancelled-before",
        LineFate::Nothing(WhyNothing::Received) => "edi-fate-received",
    })
}

/// What the vendor last said of an order line, on the page of its basket (item 53).
pub(crate) fn vendor_said(t: &I18n, said: &VendorSaid) -> String {
    let day = said.available_on.map(|day| shown(t, day));
    let parts: Vec<String> = action(t, &said.action)
        .into_iter()
        .chain((!said.text.is_empty()).then(|| said.text.clone()))
        .chain(day.map(|day| t.get_with("edi-available-on", "day", &day)))
        .collect();
    parts.join(" · ")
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
        EdiCommand::SetServer { details, .. } => {
            t.get_with("trail-edi-server-set", "address", details.host.trim())
        }
        EdiCommand::ConfirmKey { key, .. } => t.get_with("trail-edi-key-confirmed", "key", key),
        EdiCommand::RemoveServer { .. } => t.get("trail-edi-server-removed"),
        EdiCommand::SetRule { says, .. } => {
            t.get_with("trail-edi-rule-set", "name", says.description.trim())
        }
        EdiCommand::RemoveRule { .. } => t.get("trail-edi-rule-removed"),
        EdiCommand::SetOwnCodes { codes, .. } => counted(t, "trail-edi-own-codes", codes.len()),
        EdiCommand::Receive(file) => t.get_with("trail-edi-received", "file", &file.name),
        EdiCommand::Respond { .. } => t.get("trail-edi-responded"),
        EdiCommand::MakeBasket { .. } => t.get("trail-edi-basket-made"),
        EdiCommand::ReceiveInvoice { .. } => t.get("trail-edi-invoice-received"),
        EdiCommand::Order { .. } | EdiCommand::OrderGroup { .. } => t.get("trail-edi-ordered"),
        EdiCommand::Alone(command) => t.get_with("trail-edi-alone", "what", &logged(t, command)),
        EdiCommand::Exchanged { sent, .. } => counted(t, "trail-edi-exchanged", sent.len()),
        EdiCommand::Stand { standing, .. } => match standing {
            Standing::Waiting => t.get("trail-edi-waits-again"),
            Standing::Done => t.get("trail-edi-done"),
            Standing::SetAside(reason) => {
                t.get_with("trail-edi-set-aside", "reason", reason.trim())
            }
        },
    }
}

/// What could not be done at a round, and what to do about it (item 85).
pub(super) fn fault(t: &I18n, fault: &Fault) -> String {
    let key = format!("edi-fault-{}", fault.kind.stored());
    t.get_with(&key, "file", &fault.file)
}

/// What stopped a visit to a server, and what to do about it (item 95).
pub(super) fn fault_kind(t: &I18n, kind: FaultKind) -> String {
    t.get(&format!("edi-fault-{}", kind.stored()))
}

/// What the vendor says of each line of a response, as it is kept (item 53).
pub(super) fn said_of_lines(t: &I18n, seen: &MessageSeen) -> Vec<String> {
    (seen.lines.iter())
        .map(|line| of_line(t, line).join("; "))
        .collect()
}
