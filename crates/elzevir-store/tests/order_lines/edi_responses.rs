// SPDX-License-Identifier: GPL-3.0-or-later
//! What the response of a vendor does to the lines of the orders, through the real store
//! (docs/specs/acquisitions/edifact.md, items 49 to 56). Every code is invented.
#![expect(
    clippy::indexing_slicing,
    reason = "integration test: a mismatch fails the test"
)]

use elzevir_app::edi::{
    ConnectionDetails, Edi, EdiCommand, EdiError, EdiKind, EdiMessageId, EdiOutput, EdiRefusal,
    LineFate, ReceivedFile, Standing, WhyNothing,
};

use super::edi_orders::{for_real, taking};
use super::*;

/// A response whose lines are of these order lines, each with what was done with it and the
/// rest of what it says.
fn response(number: &str, test: bool, lines: &[(&str, &str, &str)]) -> Vec<u8> {
    use std::fmt::Write as _;
    let mark = if test { "++++++1" } else { "" };
    let mut message = format!(
        "UNB+UNOC:3+7890000000017:14+7890000000024:14+270110:1200+R{number}{mark}'\
         UNH+1+ORDRSP:D:96A:UN:EAN005'BGM+231+{number}+29'"
    );
    for (at, (line, action, said)) in (1..).zip(lines) {
        write!(message, "LIN+{at}+{action}'{said}RFF+LI:{line}'").unwrap();
    }
    write!(
        message,
        "UNS+S'CNT+2:{}'UNT+9+1'UNZ+1+R{number}'",
        lines.len()
    )
    .unwrap();
    message.into_bytes()
}

fn receive(library: &Library, actor: StaffId, bytes: Vec<u8>) -> EdiMessageId {
    let file = ReceivedFile::read("resposta.edi", bytes).unwrap();
    match library.store.change_edi(actor, EdiCommand::Receive(file)) {
        Ok(EdiOutput::Received { kept, .. }) => kept[0],
        other => panic!("{other:?}"),
    }
}

fn respond(
    library: &Library,
    actor: StaffId,
    (message, row_version): (EdiMessageId, i64),
    said: &[&str],
) -> Result<EdiOutput, EdiError> {
    let command = EdiCommand::Respond {
        message,
        row_version,
        said: said.iter().map(|&one| one.to_owned()).collect(),
    };
    library.store.change_edi(actor, command)
}

fn refused(refusal: EdiRefusal) -> Result<EdiOutput, EdiError> {
    Err(EdiError::Refused(refusal))
}

/// A library whose vendor sends responses, and who receives and applies them.
fn answering() -> (Library, StaffId, VendorId) {
    let (library, keeper, vendor) = taking(for_real());
    let kept = library.store.connections().unwrap().remove(0);
    let change = EdiCommand::Change {
        connection: kept.id,
        row_version: kept.row_version,
        details: ConnectionDetails {
            kinds: vec![EdiKind::Response],
            ..kept.details
        },
    };
    library.store.change_edi(keeper, change).unwrap();
    let clerk = account(
        &library.store,
        "respostas",
        &[Permission::EdiMessages, Permission::AllOrders],
    );
    (library, clerk, vendor)
}

#[test]
fn a_response_cancels_a_line_and_keeps_what_is_said_of_another_once() {
    let (library, clerk, _) = answering();
    let coming = saved(add(&library, library.buyer, order(1, 2)));
    let gone = saved(add(&library, library.buyer, order(1, 1)));
    let received = saved(add(&library, library.buyer, order(1, 1)));
    library
        .connection()
        .execute_batch(&format!(
            "UPDATE baskets SET closed_on = '2027-03-10';
             UPDATE order_lines SET status = 'ordered';
             UPDATE order_lines SET status = 'complete' WHERE id = {};",
            received.0
        ))
        .unwrap();
    let (coming_id, gone_id) = (coming.0.to_string(), gone.0.to_string());
    let bytes = response(
        "10",
        false,
        &[
            (&coming_id, "5", "DTM+44:20270301:102'FTX+LIN++IB:8B:28'"),
            (&gone_id, "2", "FTX+LIN++OP:8B:28'"),
            (&received.0.to_string(), "2", ""),
            ("999", "2", ""),
            ("abc", "5", ""),
        ],
    );
    let message = receive(&library, clerk, bytes);
    let fates = library.store.fates(message).unwrap();
    let nothing = LineFate::Nothing;
    assert_eq!(
        fates,
        [
            LineFate::Says(library.basket),
            LineFate::Cancels(library.basket),
            nothing(WhyNothing::Received),
            nothing(WhyNothing::NoSuchLine),
            nothing(WhyNothing::NoSuchLine),
        ]
    );
    let said = ["Em estoque", "Fora de linha", "", "", ""];
    assert_eq!(
        respond(&library, clerk, (message, 1), &said[..4]),
        refused(EdiRefusal::Stale),
        "words of other lines"
    );
    let done = respond(&library, clerk, (message, 1), &said).unwrap();
    assert_eq!(
        done,
        EdiOutput::Responded {
            message,
            baskets: vec![library.basket],
            cancelled: 1,
            noted: 1,
            nothing: 3,
            copies_kept: 0,
        }
    );
    let (status, day, reason) = cancel_row(&library, gone);
    assert_eq!(
        (status.as_str(), reason.as_deref()),
        ("cancelled", Some("Fora de linha"))
    );
    assert!(day.is_some());
    assert_eq!(cancel_row(&library, coming).0, "ordered");
    let told = library.store.vendor_said(library.basket).unwrap();
    assert_eq!(told.len(), 2);
    let told = &told[&coming];
    assert_eq!(
        (told.action.as_str(), told.text.as_str()),
        ("5", "Em estoque")
    );
    assert_eq!(told.available_on, Some(date(2027, 3, 1)));

    let (kept, _) = library.store.message(message).unwrap().unwrap();
    assert!(kept.applied && kept.standing == Standing::Done, "{kept:?}");
    let version = kept.row_version;
    assert_eq!(
        respond(&library, clerk, (message, version), &said),
        refused(EdiRefusal::Applied)
    );
    let back = EdiCommand::Stand {
        message,
        row_version: version,
        standing: Standing::Waiting,
    };
    assert_eq!(
        library.store.change_edi(clerk, back),
        refused(EdiRefusal::Applied)
    );

    // A later one takes the place of what was said before.
    let later = receive(
        &library,
        clerk,
        response("11", false, &[(&coming_id, "24", "")]),
    );
    respond(&library, clerk, (later, 1), &["Atrasado"]).unwrap();
    let told = library.store.vendor_said(library.basket).unwrap();
    assert_eq!(
        (told[&coming].text.as_str(), told[&coming].available_on),
        ("Atrasado", None)
    );
}

#[test]
fn a_response_that_cannot_be_applied_whole_changes_nothing() {
    let (library, clerk, vendor) = answering();
    let line = saved(add(&library, library.buyer, order(1, 1)))
        .0
        .to_string();
    let go = |message, actor| respond(&library, actor, (message, 1), &["Esgotado"]);

    let test = receive(&library, clerk, response("20", true, &[(&line, "2", "")]));
    assert_eq!(go(test, clerk), refused(EdiRefusal::IsTest));
    let nobodys = receive(&library, clerk, response("21", false, &[("999", "2", "")]));
    assert_eq!(go(nobodys, clerk), refused(EdiRefusal::NothingToApply));

    // Who reads the messages and manages no basket of somebody else.
    let message = receive(&library, clerk, response("22", false, &[(&line, "2", "")]));
    let reader = account(
        &library.store,
        "leitura",
        &[Permission::EdiMessages, Permission::Orders],
    );
    assert_eq!(
        go(message, reader),
        refused(EdiRefusal::BasketNotYours(library.basket))
    );
    assert_eq!(go(message, library.buyer), Err(EdiError::Denied));

    let aside = EdiCommand::Stand {
        message,
        row_version: 1,
        standing: Standing::SetAside("Repetida".to_owned()),
    };
    library.store.change_edi(clerk, aside).unwrap();
    assert_eq!(
        respond(&library, clerk, (message, 2), &["Esgotado"]),
        refused(EdiRefusal::NotWaiting)
    );

    // The same number from another vendor is not of the order.
    let db = library.connection();
    db.execute_batch("INSERT INTO vendors (name, active, notes) VALUES ('Outra', 1, '');")
        .unwrap();
    let other = VendorId(db.last_insert_rowid());
    assert_ne!(other, vendor);
    db.execute("UPDATE edi_connections SET vendor_id = ?1", [other.0])
        .unwrap();
    let message = receive(&library, clerk, response("23", false, &[(&line, "2", "")]));
    assert_eq!(
        library.store.fates(message).unwrap(),
        [LineFate::Nothing(WhyNothing::OtherVendor)]
    );
    assert_eq!(go(message, clerk), refused(EdiRefusal::NothingToApply));
    let untouched: (i64, i64) = db
        .query_row(
            "SELECT (SELECT count(*) FROM order_lines WHERE status = 'new'),
                    (SELECT count(*) FROM order_line_vendor_says)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(untouched, (1, 0));
}
