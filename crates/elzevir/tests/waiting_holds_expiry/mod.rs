// SPDX-License-Identifier: GPL-3.0-or-later
//! The hourly run cancels the holds past their pickup day when the library chose it
//! (docs/specs/operations/policy-choices.md, item 31; evolution roadmap item W2-28).

use std::path::Path;
use std::time::{Duration, Instant};

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand,
};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

use super::{assert_status, library, request, sign_in, start, submit};

/// Saves each of the yes/no `choices` as yes.
fn choose(database: &Path, choices: &[ChoiceKey]) {
    let store = ElzevirStore::open(database, &StoreConfig::default(), ElzevirHandler).unwrap();
    for (row_version, choice) in (1..).zip(choices) {
        let saved = submit(
            &store,
            WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
                choice: Choice(*choice),
                value: ChoiceValue::Boolean(true),
                row_version,
                reason: None,
            }),
        );
        assert!(matches!(saved, WriteOutput::CirculationSettings));
    }
    store.shutdown().unwrap();
}

/// Waits for the run at the server's start, and counts the holds that ended.
fn wait_for_an_ended_hold(db: &rusqlite::Connection) -> i64 {
    let ended = || -> i64 {
        db.query_row("SELECT count(*) FROM ended_holds", [], |row| row.get(0))
            .unwrap()
    };
    let deadline = Instant::now() + Duration::from_mins(1);
    while ended() == 0 {
        assert!(Instant::now() < deadline, "no hold was cancelled");
        std::thread::sleep(Duration::from_millis(50));
    }
    ended()
}

/// The file says no and the library's saved choice says yes: the run at the server's start
/// follows the choice, and cancels only the hold past its day.
#[test]
fn the_saved_choice_cancels_the_holds_past_their_day() {
    let data = tempfile::tempdir().unwrap();
    let ids = library(data.path());
    let toml = data.path().join("elzevir.toml");
    let text = std::fs::read_to_string(&toml).unwrap();
    std::fs::write(
        &toml,
        format!("{text}[circulation.holds]\nexpire_waiting = false\n"),
    )
    .unwrap();
    let database = data.path().join("elzevir.db");
    choose(&database, &[ChoiceKey::ExpireWaitingHolds]);

    let (_server, _) = start(data.path());
    let db = rusqlite::Connection::open(&database).unwrap();
    assert_eq!(wait_for_an_ended_hold(&db), 1);
    let left: i64 = db
        .query_row(
            "SELECT count(*) FROM holds WHERE patron_id = ?1",
            [ids.get(2).unwrap()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(left, 0, "the hold past its day is still there");
}

/// The Item of the hold past its day goes to the next one in the queue, which the page shows
/// apart with what to do, and its History says that nobody set it aside.
#[test]
fn the_item_of_an_expired_hold_passes_to_the_next_one() {
    let data = tempfile::tempdir().unwrap();
    let ids = library(data.path());
    let database = data.path().join("elzevir.db");
    let (next, past) = (ids[0], ids[2]);
    let db = rusqlite::Connection::open(&database).unwrap();
    // Only these two: the fixture's other holds wait without an Item.
    db.execute(
        "DELETE FROM holds WHERE patron_id NOT IN (?1, ?2)",
        [next, past],
    )
    .unwrap();
    db.execute(
        "UPDATE holds SET item_id = (SELECT id FROM items WHERE barcode = '0001')
         WHERE patron_id = ?1",
        [past],
    )
    .unwrap();
    db.execute(
        "UPDATE holds SET item_id = NULL, found = NULL, priority = 1, waiting_since = NULL,
                          expires_on = NULL
         WHERE patron_id = ?1",
        [next],
    )
    .unwrap();
    choose(
        &database,
        &[ChoiceKey::ExpireWaitingHolds, ChoiceKey::PassExpiredHoldOn],
    );

    let (_server, address) = start(data.path());
    assert_eq!(wait_for_an_ended_hold(&db), 1);
    let hold: i64 = db
        .query_row(
            "SELECT id FROM holds WHERE patron_id = ?1 AND found = 'W'",
            [next],
            |row| row.get(0),
        )
        .unwrap();
    let staff = sign_in(address, "res");
    let page = request(address, "GET", "/equipe/circulacao/aguardando", &staff, "");
    assert_status(&page, 200);
    let (_, section) = page.split_once("Passed to the next hold (1)").unwrap();
    let (section, _) = section.split_once("</section>").unwrap();
    assert!(section.contains("<td>0001</td>"), "{section}");
    assert!(section.contains("Keep it on the hold shelf with a new slip."));
    assert!(section.contains(&format!("/equipe/leitores/{next}?secao=reservas")));
    let history = format!("/equipe/leitores/{next}/reservas/{hold}/historico");
    let page = request(address, "GET", &history, &staff, "");
    assert_status(&page, 200);
    assert!(
        page.contains("Set aside by itself, when the hold before it ended"),
        "{page}"
    );
}
