// SPDX-License-Identifier: GPL-3.0-or-later
//! The slip printed for the Item set aside for a hold
//! (docs/specs/circulation/holds.md, items 47 to 51; task W2-22, PR 4).

use super::{assert_status, body, library, request, sign_in, start, today};
use elzevir_app::audit_entities::AuditEntity;
use jiff::ToSpan;

const LIST: &str = "/equipe/circulacao/aguardando";

fn slip_of(hold: i64) -> String {
    format!("/equipe/circulacao/reservas/{hold}/papeleta")
}

#[test]
fn the_slip_says_where_the_item_goes_and_for_whom() {
    let data = tempfile::tempdir().unwrap();
    let ids = library(data.path());
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let hold = |n: usize| -> i64 {
        let patron = ids.get(n).unwrap();
        db.query_row(
            "SELECT id FROM holds WHERE patron_id = ?1",
            [patron],
            |row| row.get(0),
        )
        .unwrap()
    };
    let (first, second, queued) = (hold(0), hold(1), hold(3));
    db.execute(
        "UPDATE patrons SET phone = '555-0101', email = 'leitor@example.org',
                            address = 'Rua Inventada, 1' WHERE id = ?1",
        [ids.first().unwrap()],
    )
    .unwrap();
    db.execute_batch(&format!(
        "UPDATE items SET call_number = '869.3 M149d' WHERE barcode = '0001';
         INSERT INTO agents (id, kind, heading) VALUES (900, 1, 'Assis, Machado de');
         INSERT INTO contributions (work_id, position, agent_id, is_primary)
             SELECT id, 1, 900, 1 FROM works;
         UPDATE holds SET found = 'T', waiting_since = NULL, expires_on = NULL WHERE id = {second};
         UPDATE holds SET found = NULL, priority = 1 WHERE id = {queued};"
    ))
    .unwrap();
    let (server, address) = start(data.path());
    let res = sign_in(address, "res");

    let list = request(address, "GET", LIST, &res, "");
    assert!(
        list.contains(&format!("href=\"{}\" target=\"_blank\"", slip_of(first))),
        "{list}"
    );
    let waiting = request(address, "GET", &slip_of(first), &res, "");
    assert_status(&waiting, 200);
    let since = today() - 7.days();
    for text in [
        "<h1>Hold for pickup at ",
        "Leitor 01",
        "W0001",
        "Dom Casmurro",
        "Assis, Machado de",
        "0001",
        "869.3 M149d",
        &since.strftime("%Y").to_string(),
        "Last day",
        "Printed on ",
    ] {
        assert!(body(&waiting).contains(text), "{text} not in\n{waiting}");
    }
    // What the shelf does not need stays on the record.
    for private in ["555-0101", "leitor@example.org", "Rua Inventada"] {
        assert!(!waiting.contains(private), "{private} in\n{waiting}");
    }

    // On its way it says where to send it, with no day yet.
    let sent = request(address, "GET", &slip_of(second), &res, "");
    assert_status(&sent, 200);
    assert!(sent.contains("<h1>Send to "), "{sent}");
    assert!(!sent.contains("Last day"), "{sent}");

    // A hold in the queue and one that does not exist get the same explained answer.
    for other in [queued, 999_999] {
        let none = request(address, "GET", &slip_of(other), &res, "");
        assert_status(&none, 404);
        assert!(
            none.contains("This hold has no Item set aside") && none.contains(LIST),
            "{none}"
        );
        assert!(!none.contains("Leitor"), "{none}");
    }

    // Who only operates the desk does not open it.
    let cir = sign_in(address, "cir");
    let refused = request(address, "GET", &slip_of(first), &cir, "");
    assert_status(&refused, 403);
    assert!(!refused.contains("Leitor 01"), "{refused}");
    drop(server);

    // Each slip shown is an opening of its patron's record; the others logged nothing.
    let openings: Vec<i64> = db
        .prepare(
            "SELECT e.entity_id FROM audit_log l JOIN audit_entities e ON e.audit_seq = l.seq
             WHERE l.kind = 'patrons.view' AND e.entity_kind = ?1 ORDER BY l.seq",
        )
        .unwrap()
        .query_map([AuditEntity::Patron.number()], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(openings, ids[..2]);
}
