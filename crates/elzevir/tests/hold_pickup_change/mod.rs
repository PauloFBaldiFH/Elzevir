// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron moves their own hold to another pickup branch, on the OPAC and through the
//! API (docs/specs/opac/patron-account.md, item 25b; docs/specs/opac/api.md, item 16b;
//! evolution item W2-26).

use elzevir_app::circulation_rules::CirculationOutput;
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, OptionSet,
};
use elzevir_app::holds::{HoldAside, HoldId, HoldLevel, HoldRequest};

use super::*;

mod any_edition;
mod loan_notes;
mod next_shelf;
mod own_searches;
mod page_problems;
mod policy_consent;
mod popular_titles;
mod recalls;
mod record_reports;
mod search_feed;

const ACCOUNT: &str = "/conta";
const HOLDS: &str = "/api/v1/patron/holds";
const PICKUP: &str = "/api/v1/patron/holds/{id}/pickup";
const LINK: &str = "Change the pickup branch";

/// A record hold of Ana's, picked up at Central, where patrons may move holds in
/// `statuses`, and the running server. The Item is set aside when `waits`.
fn held(data: &Path, statuses: &str, waits: bool) -> (Server, SocketAddr, i64) {
    let ana = library(data);
    stock(data);
    let store = open(data);
    let central = BranchId(1);
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha {
            values: vec![(
                Choice(ChoiceKey::PatronChangesPickup),
                ChoiceValue::OptionSet(OptionSet::from_text(statuses).unwrap()),
            )],
        }),
    );
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("reservesallowed".to_owned(), Some("3".to_owned()))],
        })),
    );
    let WriteOutput::Circulation(CirculationOutput::HoldPlaced(placed)) = submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
            patron: PatronId(ana),
            barcode: "0001".to_owned(),
            level: HoldLevel::Record,
            pickup: central,
            at: jiff::Zoned::now(),
            send: None,
            by_patron: false,
            from: None,
            until: None,
            note: None,
            exception: None,
        })),
    ) else {
        panic!("no hold");
    };
    let HoldId(hold) = placed.hold;
    if waits {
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
    }
    store.shutdown().unwrap();
    let (server, address) = start_with_password(data, ana);
    (server, address, hold)
}

/// The page of the hold's pickup branch.
fn page_of(hold: i64) -> String {
    format!("/conta/reservas/{hold}/retirada")
}

fn send(address: SocketAddr, patron: &str, path: &str, token: &str, pickup: i64) -> String {
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!("csrf={token}&pickup={pickup}");
    request(address, "POST", path, &headers, &body)
}

/// Adds `adm`, a staff account with every permission.
fn with_every_permission(data: &Path) {
    let store = open(data);
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "adm".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: Permission::ALL.into_iter().collect(),
        }),
    );
    store.shutdown().unwrap();
}

/// The account page a redirect leads to.
fn follow(address: SocketAddr, patron: &str, answer: &str) -> String {
    assert_status(answer, 303);
    let next = answer
        .lines()
        .find_map(|line| line.strip_prefix("location: "))
        .unwrap()
        .split('#')
        .next()
        .unwrap();
    request(address, "GET", next, patron, "")
}

#[test]
fn the_patron_moves_a_hold_in_the_queue_to_another_branch() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address, hold) = held(data.path(), "pending", false);
    let patron = patron_sign_in(address);
    let path = page_of(hold);
    let account = request(address, "GET", ACCOUNT, &patron, "");
    assert!(
        account.contains(&format!("<a href=\"{path}\">{LINK}</a>"))
            && account.contains("pick up at Biblioteca Central"),
        "{account}"
    );
    let page = request(address, "GET", &path, &patron, "");
    assert_status(&page, 200);
    assert!(
        page.to_lowercase().contains("cache-control: no-store")
            && page.contains("Dom Casmurro")
            && page.contains("It is picked up at Biblioteca Central now.")
            && page.contains("<option value=\"1\" selected>Biblioteca Central</option>")
            && page.contains("<option value=\"2\">Anexo</option>"),
        "{page}"
    );
    let token = csrf(&page);

    // A branch the rules do not serve, or that does not exist, keeps the page with why.
    let refused = send(address, &patron, &path, token, 99);
    assert_status(&refused, 422);
    assert!(
        refused.contains("The item cannot be picked up at that library; choose another.")
            && refused.contains("It is picked up at Biblioteca Central now."),
        "{refused}"
    );
    assert_status(&send(address, &patron, &path, "forged", 2), 403);

    let moved = follow(address, &patron, &send(address, &patron, &path, token, 2));
    assert!(
        moved.contains("Pickup branch changed.")
            && moved.contains("pick up at Anexo")
            && moved.contains("Place 1"),
        "{moved}"
    );
    // The staff read it in the History of the patron, with the branch's name.
    let cir = sign_in(address, "cir");
    let history = request(address, "GET", "/equipe/leitores/1/historico", &cir, "");
    assert!(
        history.contains("Hold moved by the patron: now picked up at Anexo"),
        "{history}"
    );

    // Someone else's hold, or one that is gone, says nothing.
    let gone = follow(
        address,
        &patron,
        &send(address, &patron, &page_of(999), token, 2),
    );
    assert!(!gone.contains("Pickup branch changed."), "{gone}");
    let nobody = request(address, "GET", &path, "", "");
    assert_status(&nobody, 303);
    assert!(nobody.contains("location: /conta/entrar"), "{nobody}");
}

#[test]
fn a_hold_the_library_or_the_shelf_keeps_does_not_move() {
    for (statuses, waits, why) in [
        (
            "intransit,suspended",
            false,
            "The library does not let you change the pickup branch of this hold",
        ),
        (
            "pending,intransit,suspended",
            true,
            "The item already waits for you at the pickup branch",
        ),
    ] {
        let data = tempfile::tempdir().unwrap();
        let (_server, address, hold) = held(data.path(), statuses, waits);
        let patron = patron_sign_in(address);
        let path = page_of(hold);
        let account = request(address, "GET", ACCOUNT, &patron, "");
        assert!(!account.contains(LINK), "{account}");
        let token = csrf(&account);
        for answer in [
            request(address, "GET", &path, &patron, ""),
            send(address, &patron, &path, token, 2),
        ] {
            let page = follow(address, &patron, &answer);
            assert!(
                page.contains(why)
                    && page.contains("sk at the library desk")
                    && page.contains("pick up at Biblioteca Central"),
                "{page}"
            );
        }
        let token = api_token(address);
        let me = Some(token.as_str());
        let (_, _, list) = api(address, "GET", HOLDS, HOLDS, me, "");
        assert_eq!(list[0]["pickup_may_change"], false);
        let uri = format!("{HOLDS}/{hold}/pickup");
        let (status, _, answer) = api(address, "PUT", &uri, PICKUP, me, r#"{"pickup": 2}"#);
        let reason = if waits { "set_aside" } else { "not_allowed" };
        assert_eq!((status, &answer["reason"]), (409, &reason.into()));
    }
}

#[test]
fn an_application_moves_the_hold_through_the_api() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address, hold) = held(data.path(), "pending", false);
    let token = api_token(address);
    let me = Some(token.as_str());
    let uri = format!("{HOLDS}/{hold}/pickup");
    let put = |uri: &str, me: Option<&str>, body: &str| {
        let (status, _, answer) = api(address, "PUT", uri, PICKUP, me, body);
        (status, answer)
    };
    let list = || api(address, "GET", HOLDS, HOLDS, me, "").2[0].clone();
    assert_eq!(list()["pickup_may_change"], true);
    assert_eq!(put(&uri, None, r#"{"pickup": 2}"#).0, 401);
    assert_eq!(put(&uri, me, r#"{"branch": 2}"#).0, 400);
    let (status, answer) = put(&uri, me, r#"{"pickup": 99}"#);
    assert_eq!((status, &answer["reason"]), (409, &"pickup".into()));
    let gone = format!("{HOLDS}/999/pickup");
    assert_eq!(put(&gone, me, r#"{"pickup": 2}"#).0, 404);
    assert_eq!(list()["pickup"], "Biblioteca Central");
    assert_eq!(put(&uri, me, r#"{"pickup": 2}"#).0, 204);
    assert_eq!(list()["pickup"], "Anexo");
}
