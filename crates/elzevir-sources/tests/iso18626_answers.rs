// SPDX-License-Identifier: GPL-3.0-or-later
//! What Koha sends of a request, as recorded on the oracle, read in the words of the library
//! (docs/specs/circulation/interlibrary-loan.md, items 124 to 130).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helpers fail the test on error"
)]

use elzevir_app::interlibrary::partner_answers::{News, PartnerSays, WhyNot};
use elzevir_sources::iso18626::{Arrived, Fault, MAX_ANSWER_BYTES, arrived, confirm};
use jiff::civil::date;
use jiff::tz::{TimeZone, offset};

const RECORDED: &str = include_str!("data/koha-iso18626-oracle.tsv");

/// Three hours behind, as a library in Brazil.
fn zone() -> TimeZone {
    TimeZone::fixed(offset(-3))
}

fn said(body: &str) -> PartnerSays {
    match arrived(body.as_bytes(), &zone()) {
        Arrived::Answer(_, says) => *says,
        other => panic!("{other:?} of {body}"),
    }
}

/// What Koha sent in `case`; its moments, masked in the recording, all become `moment`.
fn told(case: &str, moment: &str) -> PartnerSays {
    let start = format!("told\t{case}\t");
    let line = RECORDED.lines().find_map(|line| line.strip_prefix(&start));
    said(&line.unwrap().replace("HOUR", moment))
}

#[test]
fn each_message_of_koha_is_read() {
    let mut read = 0;
    for (case, news, why) in [
        ("ExpectToSupply", News::WillSend, None),
        ("WillSupply", News::WillSend, None),
        ("Loaned", News::Lent, None),
        ("Loaned, with its loan", News::Lent, None),
        ("Unfilled", News::Cannot, Some(WhyNot::NotHeld)),
        (
            "RetryPossible with no day",
            News::AskAgain,
            Some(WhyNot::OnLoan),
        ),
        ("cancelled, yes", News::CancelAgreed, None),
        ("cancelled, no", News::CancelRefused, None),
        ("LoanCompleted", News::Completed, None),
        ("CopyCompleted", News::CopySent, None),
        ("Overdue", News::Late, None),
        ("Recalled", News::WantsBack, None),
        ("CompletedWithoutReturn", News::Completed, None),
    ] {
        let says = told(case, "2026-12-20 10:00:00");
        assert_eq!((says.news, says.why), (news, why), "{case}");
        assert!(says.number.starts_with("E-"), "{case}");
        assert_eq!(says.reference, "KOHA-ID", "{case}");
        read += 1;
    }
    let sent =
        |line: &&str| line.starts_with("told\t") && line.contains("<supplyingAgencyMessage>");
    assert_eq!(RECORDED.lines().filter(sent).count(), read);

    assert_eq!(told("WillSupply", "x").note, "Vai amanhã");
    let day = Some(date(2026, 12, 20));
    let expected = told("ExpectToSupply", "2026-12-20 23:30:00");
    assert_eq!((expected.expected, expected.due), (day, None));
    let lent = told("Loaned, with its loan", "2026-12-20 23:30:00");
    assert_eq!((lent.due, lent.label.as_str()), (day, "FICTICIO-1"));
}

#[test]
fn a_day_is_of_the_library_and_one_that_is_none_is_left_out() {
    let due = |moment: &str| told("Loaned, with its loan", moment).due;
    assert_eq!(due("2026-12-21T01:00:00Z"), Some(date(2026, 12, 20)));
    assert_eq!(due("2026-12-21T01:00:00+03:00"), Some(date(2026, 12, 20)));
    assert_eq!(due("-009999-01-01T00:00:00"), None);
    assert_eq!(due("tomorrow"), None);
}

fn message(inside: &str) -> String {
    format!(
        "<ISO18626Message><supplyingAgencyMessage>{inside}</supplyingAgencyMessage></ISO18626Message>"
    )
}

#[test]
fn what_is_too_long_is_cut_and_what_has_no_word_is_other_news() {
    let long = "a".repeat(2_000);
    let says = said(&message(&format!(
        "<header><requestingAgencyRequestId>7-a</requestingAgencyRequestId></header>\
         <messageInfo><note>{long}</note></messageInfo><statusInfo><status>New</status></statusInfo>"
    )));
    assert_eq!(says.news, News::Other);
    assert_eq!(says.note.len(), 1_000);
}

#[test]
fn what_is_not_an_answer_is_told_apart_from_what_cannot_be_read() {
    let zone = zone();
    for other in [
        message("<statusInfo><status>Loaned</status></statusInfo>"),
        "<ISO18626Message><request/></ISO18626Message>".to_owned(),
        "<html></html>".to_owned(),
    ] {
        let found = arrived(other.as_bytes(), &zone);
        assert!(matches!(found, Arrived::Other(_)), "{other}: {found:?}");
    }
    let deep = format!("{}{}", "<a>".repeat(20), "</a>".repeat(20));
    let large = format!("<a>{}</a>", "x".repeat(MAX_ANSWER_BYTES));
    let entity = "<!DOCTYPE a [<!ENTITY b \"c\">]><a>&b;</a>";
    for bad in ["", "<a>", entity, &deep, &large] {
        assert_eq!(arrived(bad.as_bytes(), &zone), Arrived::Unreadable);
    }
    assert_eq!(arrived(b"\xff", &zone), Arrived::Unreadable);
}

#[test]
fn the_confirmation_says_back_what_the_message_said() {
    let body = message(
        "<header><supplyingAgencyId><agencyIdType>ISIL</agencyIdType><agencyIdValue>A&amp;B\
         </agencyIdValue></supplyingAgencyId><requestingAgencyRequestId>7-a\
         </requestingAgencyRequestId></header><messageInfo><reasonForMessage>StatusChange\
         </reasonForMessage></messageInfo>",
    );
    let Arrived::Answer(header, _) = arrived(body.as_bytes(), &zone()) else {
        panic!("not read")
    };
    let now = "2026-12-20T10:00:00Z".parse().unwrap();
    let good = confirm(&header, Ok(()), now);
    for text in [
        "<agencyIdValue>A&amp;B</agencyIdValue>",
        "<requestingAgencyRequestId>7-a</requestingAgencyRequestId>",
        "<timestampReceived>2026-12-20T10:00:00Z</timestampReceived>",
        "<messageStatus>OK</messageStatus></confirmationHeader>\
         <reasonForMessage>StatusChange</reasonForMessage></supplyingAgencyMessageConfirmation>",
    ] {
        assert!(good.contains(text), "no {text} in {good}");
    }
    let bad = confirm(&header, Err(Fault::Number), now);
    assert!(bad.contains("<messageStatus>ERROR</messageStatus>"));
    assert!(bad.contains("<errorType>UnrecognisedDataValue</errorType>"));
}
