// SPDX-License-Identifier: GPL-3.0-or-later
//! A yes answers what the page asked: EMP-13 of the audit of 2026-12, with the probe's assertion
//! inverted (docs/specs/circulation/checkout.md, item 24a).

use super::*;

#[test]
fn a_yes_does_not_pass_what_came_up_after_the_question() {
    let data = tempfile::tempdir().unwrap();
    let patron = owing(data.path());
    let (server, address) = start(data.path());
    let at_desk = desk(address, patron, "exc");
    let asked = at_desk("lend", "0001");
    assert!(
        asked.contains(r#"<input type="hidden" name="asked" value="DEBT:600">"#),
        "{asked}"
    );
    // The page was asked about 3.00, and the patron owes 6.00 by now: it asks again.
    let since = at_desk(
        "except%3A0001",
        "&exception_note=Sick+note&asked=DEBT%3A300",
    );
    assert!(since.starts_with("HTTP/1.0 422 "), "{since}");
    assert!(since.contains(r#"value="except:0001""#), "{since}");
    assert!(
        since.contains(r#"name="asked" value="DEBT:600""#),
        "{since}"
    );
    // A reason of another kind is not in the question either.
    let other = at_desk("except%3A0001", "&exception_note=Sick+note&asked=RESERVED");
    assert!(other.starts_with("HTTP/1.0 422 "), "{other}");
    // The refused reason keeps the question, and the right answer lends.
    let empty = at_desk("except%3A0001", "&exception_note=+&asked=DEBT%3A600");
    assert!(
        empty.contains(r#"name="asked" value="DEBT:600""#),
        "{empty}"
    );
    let lent = at_desk(
        "except%3A0001",
        "&exception_note=Sick+note&asked=DEBT%3A600",
    );
    assert!(lent.starts_with("HTTP/1.0 200 "), "{lent}");
    assert!(!lent.contains(r#"name="asked""#), "{lent}");
    drop(server);
}
