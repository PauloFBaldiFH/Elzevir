// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron asks to cancel a hold waiting for pickup, on the OPAC and through the API,
//! and the desk collects it (docs/specs/circulation/holds.md, items 41 to 46; evolution
//! item W2-22, PR 3).

use elzevir_app::circulation_rules::CirculationOutput;
use elzevir_app::holds::{HoldAside, HoldId, HoldLevel, HoldRequest};

use super::*;

const ACCOUNT: &str = "/conta";
const WAITING: &str = "/equipe/circulacao/aguardando";
const HOLD: &str = "/api/v1/patron/holds/{id}";
const HOLDS: &str = "/api/v1/patron/holds";

/// The Item "0001" waiting at Central for Ana, where `waiting_hold_cancellation` is
/// `value`, and the running server.
pub(super) fn waiting(data: &Path, value: Option<&str>) -> (Server, SocketAddr, i64) {
    let ana = library(data);
    stock(data);
    let store = open(data);
    let central = BranchId(1);
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                ("reservesallowed".to_owned(), Some("3".to_owned())),
                (
                    "waiting_hold_cancellation".to_owned(),
                    value.map(str::to_owned),
                ),
            ],
        })),
    );
    let WriteOutput::Circulation(CirculationOutput::HoldPlaced(placed)) = submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
            exception: None,
            patron: PatronId(ana),
            barcode: "0001".to_owned(),
            level: HoldLevel::Record,
            pickup: central,
            from: None,
            until: None,
            note: None,
            at: jiff::Zoned::now(),
            send: None,
            by_patron: false,
        })),
    ) else {
        panic!("no hold");
    };
    let HoldId(hold) = placed.hold;
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetHoldAside(HoldAside {
            hold: placed.hold,
            barcode: "0001".to_owned(),
            desk: central,
            branch_desk: None,
            at: jiff::Zoned::now(),
        })),
    );
    store.shutdown().unwrap();
    let (server, address) = start_with_password(data, ana);
    (server, address, hold)
}

/// The patron's answer to a form posted on their account, followed to the account page.
fn post_as_patron(address: SocketAddr, patron: &str, path: &str) -> String {
    let account = request(address, "GET", ACCOUNT, patron, "");
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!("csrf={}", csrf(&account));
    let answer = request(address, "POST", path, &headers, &body);
    assert_status(&answer, 303);
    let next = answer
        .lines()
        .find_map(|line| line.strip_prefix("location: "))
        .unwrap()
        .split('#')
        .next()
        .unwrap()
        .to_owned();
    request(address, "GET", &next, patron, "")
}

#[test]
fn the_patron_asks_on_the_opac_and_the_checkin_ends_the_hold() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address, hold) = waiting(data.path(), Some("1"));
    let patron = patron_sign_in(address);
    let account = request(address, "GET", ACCOUNT, &patron, "");
    let ask = format!("/conta/reservas/{hold}/pedir-cancelamento");
    assert!(
        account.contains(&ask)
            && account.contains("Ask to cancel")
            && !account.contains(&format!("/conta/reservas/{hold}/cancelar")),
        "{account}"
    );
    let asked = post_as_patron(address, &patron, &ask);
    assert!(
        asked.contains("Request made. The hold ends when")
            && asked.contains("Waiting for you until")
            && asked.contains("You asked to cancel this hold.")
            && !asked.contains(&ask),
        "{asked}"
    );
    // Another hold, or one that does not exist, changes nothing and says nothing.
    let unknown = post_as_patron(address, &patron, "/conta/reservas/999/pedir-cancelamento");
    assert!(!unknown.contains("Request made."), "{unknown}");

    // The desk sees it on the home, on the list and on the record.
    let cir = sign_in(address, "cir");
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    // The home counts at the active branch, which starts as the first by name.
    let elsewhere = request(address, "GET", "/equipe", &cir, "");
    assert!(
        !elsewhere.contains("asked to cancel a waiting hold"),
        "{elsewhere}"
    );
    let central = format!("csrf={}&unidade=1", csrf(&elsewhere));
    let changed = request(address, "POST", "/equipe/unidade", &form, &central);
    assert_status(&changed, 303);
    let home = request(address, "GET", "/equipe", &cir, "");
    assert!(
        home.contains("1 patron asked to cancel a waiting hold"),
        "{home}"
    );
    let list = request(address, "GET", WAITING, &cir, "");
    assert!(
        list.contains("Patron asked to cancel, to collect (1)")
            && list.contains(
                "Waiting: 0. Past the pickup day: 0. Patron asked to cancel: 1. In all: 1."
            ),
        "{list}"
    );
    let record = request(address, "GET", "/equipe/leitores/1", &cir, "");
    assert!(record.contains("the patron asked to cancel;"), "{record}");

    let returned = request(
        address,
        "POST",
        "/equipe/circulacao/devolucao",
        &form,
        &format!(
            "csrf={}&barcode=0001&desk={}",
            csrf(&record),
            selected_desk(&record)
        ),
    );
    assert_status(&returned, 200);
    assert!(
        returned.contains("was cancelled, as its patron had asked.")
            && !returned.contains("It is already waiting here"),
        "{returned}"
    );
    assert!(!below_header(&returned).contains("Silva"), "{returned}");
    let after = request(address, "GET", ACCOUNT, &patron, "");
    assert!(after.contains("You have no holds."), "{after}");
}

#[test]
fn the_patron_asks_through_the_api_and_the_list_collects_the_item() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address, hold) = waiting(data.path(), Some("1"));
    let token = api_token(address);
    let me = Some(token.as_str());
    let stands = || api(address, "GET", HOLDS, HOLDS, me, "").2[0]["cancellation"].clone();
    let give_up = || {
        let uri = format!("{HOLDS}/{hold}");
        api(address, "DELETE", &uri, HOLD, me, "").0
    };
    assert_eq!(stands(), "request");
    // The request is kept, and asking again answers the same.
    assert_eq!((give_up(), give_up()), (202, 202));
    assert_eq!(stands(), "requested");

    let cir = sign_in(address, "cir");
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let list = request(address, "GET", WAITING, &cir, "");
    let collected = request(
        address,
        "POST",
        WAITING,
        &form,
        &format!("csrf={}&acao=recolher&codigo=0001", csrf(&list)),
    );
    assert!(collected.contains("0001: hold cancelled."), "{collected}");
    assert!(collected.contains("In all: 0."), "{collected}");
    assert_eq!(give_up(), 404);
}

#[test]
fn without_the_rule_only_the_desk_cancels_a_waiting_hold() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address, hold) = waiting(data.path(), None);
    let patron = patron_sign_in(address);
    let account = request(address, "GET", ACCOUNT, &patron, "");
    assert!(
        !account.contains("Ask to cancel") && account.contains("Waiting for you until"),
        "{account}"
    );
    let ask = format!("/conta/reservas/{hold}/pedir-cancelamento");
    let refused = post_as_patron(address, &patron, &ask);
    assert!(
        refused.contains("to cancel, please ask at the library desk"),
        "{refused}"
    );
    // A form without the page's token is refused before anything is read.
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    assert_status(
        &request(address, "POST", &ask, &headers, "csrf=forged"),
        403,
    );
    let token = api_token(address);
    let uri = format!("{HOLDS}/{hold}");
    let (status, _, answer) = api(address, "DELETE", &uri, HOLD, Some(&token), "");
    assert_eq!((status, &answer["reason"]), (409, &"set_aside".into()));
}

/// What a self-service terminal asks about a hold still in the queue (sip2.md, item 46):
/// the home and the list tell it apart, the record says it, and the list cancels it.
#[test]
fn the_desk_cancels_a_hold_in_the_queue_its_patron_asked_about() {
    let data = tempfile::tempdir().unwrap();
    let (server, address, hold) = waiting(data.path(), None);
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute(
        "UPDATE holds SET found = NULL, item_id = NULL, priority = 1, waiting_since = NULL,
                expires_on = NULL WHERE id = ?1",
        [hold],
    )
    .unwrap();
    let cir = sign_in(address, "cir");
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let before = request(address, "GET", WAITING, &cir, "");
    assert!(!before.contains("waiting-queued"), "{before}");
    db.execute(
        "INSERT INTO hold_cancellation_requests (hold_id, requested_at) VALUES (?1, ?2)",
        rusqlite::params![hold, jiff::Zoned::now().to_string()],
    )
    .unwrap();

    let list = request(address, "GET", WAITING, &cir, "");
    assert!(
        list.contains("Patron asked to cancel, still in the queue (1)")
            && list.contains(&format!("name=\"reserva\" value=\"{hold}\""))
            && list.contains("Patron asked to cancel: 0. In all: 0."),
        "{list}"
    );
    let central = format!("csrf={}&unidade=1", csrf(&list));
    let changed = request(address, "POST", "/equipe/unidade", &form, &central);
    assert_status(&changed, 303);
    let home = request(address, "GET", "/equipe", &cir, "");
    assert!(
        home.contains("1 patron asked to cancel a hold in the queue"),
        "{home}"
    );
    let record = request(address, "GET", "/equipe/leitores/1", &cir, "");
    assert!(
        record.contains("the patron asked to cancel; cancel it to end the hold"),
        "{record}"
    );
    let body = format!("csrf={}&acao=cancelar&reserva={hold}", csrf(&list));
    let cancelled = request(address, "POST", WAITING, &form, &body);
    assert!(
        cancelled.contains("Cancelled: 1 hold.") && !cancelled.contains("still in the queue ("),
        "{cancelled}"
    );
    drop(server);
}
