use super::*;

/// An interchange from `sender`, with one message of `kind`.
fn file(sender: &str, kind: &str) -> Vec<u8> {
    format!(
        "UNB+UNOC:3+{sender}:14+7890000000024:14+270105:1849+R1'UNH+M1+{kind}:D:96A:UN:EAN005'\
         BGM+231+RESP1+4'DTM+137:20270105:102'RFF+ON:12'CUX+2:BRL:9'LIN+1+2'\
         PIA+5+0000000027:IB'QTY+21:1'FTX+LIN++OP:8B:28+Esgotado'PRI+AAE:25.50'RFF+LI:1202'\
         UNS+S'CNT+2:1'UNT+14+M1'UNZ+1+R1'"
    )
    .into_bytes()
}

#[test]
fn a_file_says_what_each_of_its_messages_is_known_by() {
    let read = ReceivedFile::read("resp\n1.edi", file("7890000000017", "ORDRSP")).unwrap();
    assert_eq!(read.name, "resp1.edi");
    let [message] = read.messages.as_slice() else {
        panic!("one message");
    };
    assert_eq!(message.kind, Ok(EdiKind::Response));
    assert_eq!(message.sender, "7890000000017");
    assert_eq!((&*message.interchange, &*message.reference), ("R1", "M1"));
    assert_eq!(message.order_number.as_deref(), Some("12"));
    assert_eq!((message.lines, message.warnings), (1, 0));

    let order = ReceivedFile::read("o.edi", file("7890000000017", "ORDERS")).unwrap();
    assert_eq!(order.messages[0].kind, Err("ORDERS".to_owned()));
    assert_eq!(
        ReceivedFile::read("x", b"PK".to_vec()),
        Err(EdiRefusal::Unreadable(EdifactError::NotEdifact))
    );
}

#[test]
fn the_audit_log_does_not_keep_the_bytes_of_a_file() {
    let read = ReceivedFile::read("r.edi", file("7890000000017", "ORDRSP")).unwrap();
    let line = serde_json::to_string(&EdiCommand::Receive(read)).unwrap();
    assert!(line.contains("r.edi") && !line.contains("bytes") && !line.contains("Esgotado"));
}

#[test]
fn a_message_says_what_its_lines_are_and_whether_it_is_for_the_library() {
    let bytes = file("7890000000017", "ORDRSP");
    let own = |code: &str| {
        [OwnCode {
            branch: None,
            code: code.to_owned(),
            given_by: "14".to_owned(),
        }]
    };
    let message = seen(&bytes, (0, 0), &own("7890000000024")).unwrap();
    assert!(!message.for_another);
    assert_eq!(message.day, Some(jiff::civil::date(2027, 1, 5)));
    let line = &message.lines[0];
    assert_eq!(line.action, "2");
    assert_eq!(line.answers, [Answer::Known("OP")]);
    assert_eq!(line.notes, ["Esgotado"]);
    assert_eq!(line.price, Some(("AAE".to_owned(), 25_500_000)));
    assert_eq!(line.order_line.as_deref(), Some("1202"));

    assert!(
        seen(&bytes, (0, 0), &own("7890000000031"))
            .unwrap()
            .for_another
    );
    assert!(!seen(&bytes, (0, 0), &[]).unwrap().for_another);
    assert!(seen(&bytes, (0, 1), &[]).is_none() && seen(&bytes, (1, 0), &[]).is_none());
}

fn details() -> ConnectionDetails {
    ConnectionDetails {
        description: " Livraria Fictícia ".to_owned(),
        vendor: VendorId(1),
        code: " 7890000000017 ".to_owned(),
        given_by: GivenBy::Ean,
        kinds: vec![EdiKind::Invoice, EdiKind::Quote, EdiKind::Invoice],
        on: true,
        orders: OrdersBy::default(),
        delivery_fund: None,
        alone: Alone::default(),
    }
}

#[test]
fn a_connection_is_kept_trimmed_and_needs_a_code_and_something_that_comes() {
    let kept = details().checked().unwrap();
    assert_eq!(kept.description, "Livraria Fictícia");
    assert_eq!(kept.code, "7890000000017");
    assert_eq!(kept.kinds, [EdiKind::Quote, EdiKind::Invoice]);

    let with = |change: fn(&mut ConnectionDetails)| {
        let mut details = details();
        change(&mut details);
        details.checked().map(|_| ())
    };
    assert_eq!(
        with(|one| one.description = " ".to_owned()),
        Err(EdiRefusal::BadDescription)
    );
    for code in ["", "78 90", "789é", &"7".repeat(MAX_CODE + 1)] {
        let mut details = details();
        code.clone_into(&mut details.code);
        assert_eq!(details.checked(), Err(EdiRefusal::BadCode), "{code}");
    }
    assert_eq!(with(|one| one.kinds.clear()), Err(EdiRefusal::NoKind));
}

#[test]
fn no_code_and_no_branch_is_there_twice() {
    let own = |branch: Option<i64>, code: &str| OwnCode {
        branch: branch.map(BranchId),
        code: code.to_owned(),
        given_by: "91".to_owned(),
    };
    let save = |codes: &[OwnCode]| {
        let read = own_codes_mark(&[]);
        let codes = codes.to_vec();
        EdiCommand::SetOwnCodes { codes, read }.checked()
    };
    assert!(save(&[own(None, "LIB"), own(Some(1), "LIB1")]).is_ok());
    assert_eq!(
        save(&[own(None, "LIB"), own(Some(1), "lib")]),
        Err(EdiRefusal::CodeTwice("lib".to_owned()))
    );
    assert_eq!(
        save(&[own(Some(1), "A"), own(Some(1), "B")]),
        Err(EdiRefusal::CodeTwice("B".to_owned()))
    );
}

#[test]
fn a_message_is_set_aside_for_a_reason() {
    let stand = |reason: &str| {
        EdiCommand::Stand {
            message: EdiMessageId(1),
            row_version: 1,
            standing: Standing::SetAside(reason.to_owned()),
        }
        .checked()
    };
    assert_eq!(stand("  "), Err(EdiRefusal::BadReason));
    assert_eq!(
        stand(&"a".repeat(MAX_REASON + 1)),
        Err(EdiRefusal::BadReason)
    );
    assert!(stand("repeated by hand").is_ok());
}
