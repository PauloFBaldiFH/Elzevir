// SPDX-License-Identifier: GPL-3.0-or-later
//! Someone with the permission authorizes an exception at the screen of an operator without
//! it, with their own password and for that operation alone
//! (docs/specs/circulation/desk-exceptions.md, items 39 to 43; W2-35).

use super::*;

const PASSWORD: &str = "&authorizer_login=exc&authorizer_password=synthetic-password";

#[test]
fn an_exception_is_authorized_at_the_operators_screen_for_one_loan() {
    let data = tempfile::tempdir().unwrap();
    let patron = owing(data.path());
    several_loans(data.path(), patron);
    let (server, address) = start(data.path());
    let at_desk = desk(address, patron, "cir");
    let history = |login: &str| {
        let cookie = sign_in(address, login);
        let path = format!("/equipe/leitores/{patron}/historico");
        request(address, "GET", &path, &cookie, "")
    };

    // Who authorizes has no permission either: nothing is lent, and the form keeps what was
    // typed, but the password.
    let lacks = at_desk(
        "except%3A0001",
        "&exception_note=Coursework&authorizer_login=adm&authorizer_password=synthetic-password",
    );
    assert!(lacks.starts_with("HTTP/1.0 422 "), "{lacks}");
    assert!(
        lacks.contains("Nothing was done: adm does not have the Desk exceptions permission."),
        "{lacks}"
    );
    assert!(lacks.contains(">Coursework</textarea>"), "{lacks}");
    assert!(
        lacks.contains("name=\"authorizer_login\" value=\"adm\""),
        "{lacks}"
    );
    assert!(!lacks.contains("synthetic-password"), "{lacks}");

    // The reason is asked of who authorizes too.
    let unexplained = at_desk("except%3A0001", PASSWORD);
    assert!(
        unexplained.contains("Write the reason for the exception."),
        "{unexplained}"
    );

    // Enter in the password field presses "Lend" with no code: it opens the exception.
    let lent = at_desk(
        "lend",
        &format!("&exception_for=except%3A0001&exception_note=Coursework{PASSWORD}"),
    );
    assert!(lent.contains("Lent until"), "{lent}");

    // One operation only: the next loan asks again, and the session is still the operator's.
    let next = at_desk("lend", "0002");
    assert!(next.contains("name=\"authorizer_password\""), "{next}");
    let unauthorized = at_desk("except%3A0002", "&exception_note=Coursework");
    assert!(
        unauthorized.contains("Nothing was done: the username and the password"),
        "{unauthorized}"
    );

    let told = history("exc");
    assert!(
        told.contains("through a desk exception: Coursework. Authorized by exc."),
        "{told}"
    );
    drop(server);
    let log: String = rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row("SELECT group_concat(command) FROM audit_log", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert!(!log.contains("synthetic-password"), "the password is kept");
}

/// The password counts as at a sign-in: the fifth refusal starts a wait, during which not
/// even the right one is checked.
#[test]
fn refused_passwords_wait_as_at_the_sign_in() {
    let data = tempfile::tempdir().unwrap();
    let patron = owing(data.path());
    let (server, address) = start(data.path());
    let at_desk = desk(address, patron, "cir");
    let wrong = "&exception_note=Coursework&authorizer_login=exc&authorizer_password=wrong";
    for nth in 1..=5 {
        let refused = at_desk("except%3A0001", wrong);
        assert!(
            refused.contains("Invalid username or password."),
            "{refused}"
        );
        assert_eq!(refused.contains("Wait 30 seconds"), nth == 5, "{refused}");
    }
    let waiting = at_desk(
        "except%3A0001",
        &format!("&exception_note=Coursework{PASSWORD}"),
    );
    assert!(waiting.contains("Too many refused attempts"), "{waiting}");
    assert!(!waiting.contains("Lent until"), "{waiting}");
    drop(server);
}
