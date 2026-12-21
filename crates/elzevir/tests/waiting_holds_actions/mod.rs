// SPDX-License-Identifier: GPL-3.0-or-later
//! Acting on the ticked holds of the list: notify again, change the last day, cancel
//! (docs/specs/circulation/holds.md, items 32 to 36; task W2-22, PR 1).

use super::{assert_status, csrf, library, request, sign_in, start, today};
use jiff::ToSpan;
use std::net::SocketAddr;
use std::path::Path;

const PATH: &str = "/equipe/circulacao/aguardando";

/// The id of the hold `patron` placed.
fn hold_of(data: &Path, patron: i64) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT id FROM holds WHERE patron_id = ?1",
            [patron],
            |row| row.get(0),
        )
        .unwrap()
}

/// Posts the list's form with `fields` after the page's token; returns the response.
fn post(address: SocketAddr, account: &str, fields: &str) -> String {
    let page = request(address, "GET", PATH, account, "");
    let form = format!("{account}Content-Type: application/x-www-form-urlencoded\r\n");
    request(
        address,
        "POST",
        PATH,
        &form,
        &format!("csrf={}&{fields}", csrf(&page)),
    )
}

fn ticked(holds: &[i64]) -> String {
    holds
        .iter()
        .map(|hold| format!("reserva={hold}"))
        .collect::<Vec<_>>()
        .join("&")
}

fn assert_shows(page: &str, texts: &[&str]) {
    assert_status(page, 200);
    for text in texts {
        assert!(page.contains(text), "{text} not in\n{page}");
    }
}

/// The first patron takes the "hold waiting" notice (on paper, with no address); the
/// library has one cancellation reason. Returns the reason's id.
fn preferences(data: &Path, patron: i64) -> i64 {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute(
        "INSERT INTO due_notice_preferences (patron_id, kind, digest, email, sms)
         VALUES (?1, 'HOLD', 0, 1, 0)",
        [patron],
    )
    .unwrap();
    db.execute(
        "INSERT INTO hold_cancellation_reasons (name) VALUES ('Não retirado')",
        [],
    )
    .unwrap();
    db.last_insert_rowid()
}

#[test]
fn the_ticked_holds_are_notified_again_moved_and_cancelled() {
    let data = tempfile::tempdir().unwrap();
    let ids = library(data.path());
    let reason = preferences(data.path(), ids[0]);
    let hold = |n: usize| hold_of(data.path(), ids[n]);
    let (first, second, past, fourth, fifth) = (hold(0), hold(1), hold(2), hold(3), hold(4));
    let (server, address) = start(data.path());
    let res = sign_in(address, "res");

    // The page offers the ticks and the three actions.
    let list = request(address, "GET", PATH, &res, "");
    assert_shows(
        &list,
        &[
            &format!("name=\"reserva\" value=\"{first}\""),
            "name=\"acao\" value=\"avisar\"",
            "name=\"acao\" value=\"ultimo-dia\"",
            "name=\"acao\" value=\"cancelar\"",
            &format!("<option value=\"{reason}\">Não retirado</option>"),
            &format!("min=\"{}\"", today()),
        ],
    );

    // Notify again: the first patron takes the notice; the fourth takes none.
    let notified = post(
        address,
        &res,
        &format!("acao=avisar&{}", ticked(&[first, fourth])),
    );
    assert_shows(
        &notified,
        &[
            "Notified again: 1 hold.",
            "1 patron takes no “hold waiting” notice, so none was sent.",
        ],
    );

    // Change the last day: a later day moves both; a day before today moves none.
    let later = today() + 10.days();
    let moved = post(
        address,
        &res,
        &format!(
            "acao=ultimo-dia&ultimo_dia={later}&{}",
            ticked(&[fourth, fifth])
        ),
    );
    assert_shows(&moved, &["for 2 holds."]);
    let earlier = today() - 1.days();
    let kept = post(
        address,
        &res,
        &format!("acao=ultimo-dia&ultimo_dia={earlier}&{}", ticked(&[second])),
    );
    assert_shows(&kept, &["is before today, so no hold changed."]);
    assert!(!kept.contains("Last day changed"), "{kept}");

    // Cancel the hold past its day with the reason; ticked again, it no longer waits.
    let cancelled = post(
        address,
        &res,
        &format!("acao=cancelar&motivo={reason}&{}", ticked(&[past])),
    );
    assert_shows(
        &cancelled,
        &["Cancelled: 1 hold.", "Past the pickup day: 0."],
    );
    let again = post(address, &res, &format!("acao=cancelar&{}", ticked(&[past])));
    assert_shows(&again, &["1 ticked hold no longer waits"]);
    assert!(!again.contains("Cancelled:"), "{again}");
    drop(server);
    assert_written(data.path(), &ids, [second, fourth, fifth], later);
}

/// The notice queued, the last days moved, the hold ended with its reason, and the
/// History entries (holds.md, items 33 to 36).
fn assert_written(
    data: &Path,
    ids: &[i64],
    [second, fourth, fifth]: [i64; 3],
    later: jiff::civil::Date,
) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let notices: i64 = db
        .query_row(
            "SELECT count(*) FROM notices WHERE kind = 'HOLD' AND patron_id = ?1",
            [*ids.first().unwrap()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(notices, 1);
    let last_day = |hold: i64| -> String {
        db.query_row(
            "SELECT expires_on FROM holds WHERE id = ?1",
            [hold],
            |row| row.get(0),
        )
        .unwrap()
    };
    assert_eq!(last_day(fourth), later.to_string());
    assert_eq!(last_day(fifth), later.to_string());
    assert_eq!(last_day(second), (today() + 3.days()).to_string());
    let ended: (String, String) = db
        .query_row(
            "SELECT outcome, cancellation_reason FROM ended_holds",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(ended, ("CANCELLED".to_owned(), "Não retirado".to_owned()));
    // Each action is one entry in the History of the holds and of the patrons acted on.
    let logged: i64 = db
        .query_row(
            "SELECT count(*) FROM audit_log WHERE kind = 'circ.act_on_waiting_holds'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(logged, 5);
    let in_history: i64 = db
        .query_row(
            "SELECT count(*) FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
             WHERE l.kind = 'circ.act_on_waiting_holds' AND e.entity_kind = ?1
               AND e.entity_id = ?2",
            [
                elzevir_app::audit_entities::AuditEntity::Patron.number(),
                *ids.get(3).unwrap(),
            ],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(in_history, 1);
}

#[test]
fn a_post_without_holds_token_or_permission_changes_nothing() {
    let data = tempfile::tempdir().unwrap();
    let ids = library(data.path());
    let first = hold_of(data.path(), ids[0]);
    let (server, address) = start(data.path());
    let res = sign_in(address, "res");
    let form = format!("{res}Content-Type: application/x-www-form-urlencoded\r\n");

    let none = post(address, &res, "acao=cancelar");
    assert_shows(&none, &["Tick at least one hold first."]);
    let no_day = post(
        address,
        &res,
        &format!("acao=ultimo-dia&{}", ticked(&[first])),
    );
    assert_shows(&no_day, &["Choose the new last day before changing it."]);
    let no_action = post(address, &res, &ticked(&[first]));
    assert_shows(&no_action, &["Choose what to do with the ticked holds."]);
    let too_many: Vec<i64> = (1..=201).collect();
    let refused = post(address, &res, &format!("acao=avisar&{}", ticked(&too_many)));
    assert_shows(&refused, &["At most 200 holds at once."]);
    let forged = request(
        address,
        "POST",
        PATH,
        &form,
        &format!("csrf=forged&acao=cancelar&{}", ticked(&[first])),
    );
    assert_status(&forged, 403);
    let unknown = post(
        address,
        &res,
        &format!("acao=cancelar&x=1&{}", ticked(&[first])),
    );
    assert_status(&unknown, 400);

    // Without the holds permission the post is refused (a form post reads the bare
    // status; the page that explains answers the list's GET).
    let cir = sign_in(address, "cir");
    let cir_form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let denied = request(
        address,
        "POST",
        PATH,
        &cir_form,
        &format!("csrf=x&acao=cancelar&{}", ticked(&[first])),
    );
    assert_status(&denied, 403);
    drop(server);

    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let waiting: i64 = db
        .query_row("SELECT count(*) FROM holds WHERE found = 'W'", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(waiting, 62);
    let logged: i64 = db
        .query_row(
            "SELECT count(*) FROM audit_log WHERE kind = 'circ.act_on_waiting_holds'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(logged, 0);
}
