// SPDX-License-Identifier: GPL-3.0-or-later
//! Holding any edition of a Work, on the OPAC and through the API
//! (docs/specs/circulation/any-edition.md, items 18 to 21; docs/specs/opac/api.md, item
//! 16c; evolution item W4-13).

use elzevir_app::circulation_settings::CirculationSettingsStore as _;

use super::*;

const REQUESTS: &str = "/api/v1/patron/hold-requests";
const REQUEST: &str = "/api/v1/patron/holds/{id}/request";
const FORM: &str = "/conta/reservar/1";
const PAGE: &str = "/conta/reservar/1/qualquer-edicao";

/// Both editions offered by the page, and both marked.
const BOTH: &str = "offered=1&offered=2&edition=1&edition=2";

/// Two editions of one Work, the records 1 and 2, in a library that takes requests for any
/// edition when `on`, and the running server.
fn editions(data: &Path, on: bool) -> (Server, SocketAddr) {
    let ana = library(data);
    stock(data);
    let store = open(data);
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: "Dom Casmurro".to_owned(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: Vec::new(),
            subjects: Vec::new(),
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: "Dom Casmurro anotado".to_owned(),
                date: Some("2019".to_owned()),
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
            instance,
            item: ItemData {
                barcode: Some("0099".to_owned()),
                ..ItemData::new("B2", "P1")
            },
        }))),
    );
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::AnyEdition),
            value: ChoiceValue::Boolean(on),
            row_version: store.circulation_row().unwrap().row_version,
            reason: None,
        }),
    );
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("reservesallowed".to_owned(), Some("3".to_owned()))],
        })),
    );
    store.shutdown().unwrap();
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE instances SET work_id = (SELECT work_id FROM instances WHERE id = 1)
             WHERE id = ?1",
            [instance.0],
        )
        .unwrap();
    start_with_password(data, ana)
}

fn post(address: SocketAddr, who: &str, path: &str, body: &str) -> String {
    let headers = format!("{who}Content-Type: application/x-www-form-urlencoded\r\n");
    request(address, "POST", path, &headers, body)
}

#[test]
fn the_patron_asks_once_for_any_edition_and_may_take_one_out() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = editions(data.path(), true);
    let ana = patron_sign_in(address);
    let form = request(address, "GET", FORM, &ana, "");
    assert!(
        form.contains("2 editions of this title serve.")
            && form.contains(&format!("<a href=\"{PAGE}\">Hold any edition</a>")),
        "{form}"
    );
    let page = request(address, "GET", PAGE, &ana, "");
    assert_status(&page, 200);
    assert!(
        page.contains(
            "name=\"edition\" value=\"2\" checked> Dom Casmurro anotado (2019): nobody waiting"
        ) && page.contains("<option value=\"1\""),
        "{page}"
    );
    let token = csrf(&page);
    assert_status(&post(address, &ana, PAGE, "csrf=forged&pickup=1"), 403);
    let refused = post(
        address,
        &ana,
        PAGE,
        &format!("csrf={token}&pickup=99&{BOTH}"),
    );
    assert_status(&refused, 422);
    assert!(
        refused.contains("The item cannot be picked up at that library; choose another."),
        "{refused}"
    );

    // The days are asked and refused as in the hold form, and what was typed stays.
    let late = format!("csrf={token}&pickup=1&{BOTH}&last_day=2000-01-01");
    let refused = post(address, &ana, PAGE, &late);
    assert_status(&refused, 422);
    assert!(refused.contains("value=\"2000-01-01\""), "{refused}");
    let odd = format!("csrf={token}&pickup=1&{BOTH}&last_day=soon");
    assert_status(&post(address, &ana, PAGE, &odd), 400);

    let asked = post(
        address,
        &ana,
        PAGE,
        &format!("csrf={token}&pickup=1&{BOTH}"),
    );
    let account = follow(address, &ana, &asked);
    assert!(
        account.contains("Request made.")
            && account.contains(">1 hold</h2>")
            && account.contains("Any of 2 editions, the first to come free")
            && account.contains("Dom Casmurro anotado (2019) · Place 1"),
        "{account}"
    );
    // The second request finds every edition taken, and says so with no form.
    let again = request(address, "GET", PAGE, &ana, "");
    assert_status(&again, 422);
    assert!(
        again.contains("Fewer than two editions of this title can be held for you now.")
            && !again.contains("name=\"pickup\""),
        "{again}"
    );
    assert!(!request(address, "GET", FORM, &ana, "").contains("any-edition-offer"));

    let out = post(
        address,
        &ana,
        "/conta/reservas/2/tirar-edicao",
        &format!("csrf={token}"),
    );
    let account = follow(address, &ana, &out);
    assert!(
        account.contains("Edition taken out.") && !account.contains("request-editions"),
        "{account}"
    );
}

#[test]
fn an_edition_left_unmarked_stays_out_of_the_request() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = editions(data.path(), true);
    let ana = patron_sign_in(address);
    let page = request(address, "GET", PAGE, &ana, "");
    let token = csrf(&page);
    // One edition alone is no request for any: the page comes back as it was marked.
    let one = format!("csrf={token}&pickup=1&offered=1&offered=2&edition=1");
    let refused = post(address, &ana, PAGE, &one);
    assert_status(&refused, 422);
    assert!(
        refused.contains("name=\"edition\" value=\"1\" checked>")
            && refused.contains("name=\"edition\" value=\"2\">"),
        "{refused}"
    );
    let account = request(address, "GET", "/conta", &ana, "");
    assert!(!account.contains(">1 hold<"), "{account}");
    let unknown = format!("csrf={token}&pickup=1&edition=x");
    assert_status(&post(address, &ana, PAGE, &unknown), 400);
}

#[test]
fn the_desk_asks_for_any_edition_by_the_barcode_of_one() {
    for on in [true, false] {
        let data = tempfile::tempdir().unwrap();
        let (_server, address) = editions(data.path(), on);
        let staff = sign_in(address, "cir");
        let record = request(address, "GET", "/equipe/leitores/1", &staff, "");
        assert_status(&record, 200);
        assert_eq!(
            record.contains("name=\"level\" value=\"any\""),
            on,
            "{record}"
        );
        if !on {
            continue;
        }
        let (token, desk) = (csrf(&record), selected_desk(&record));
        let send = |body: &str| {
            let body = format!("csrf={token}&desk={desk}&{body}");
            post(address, &staff, "/equipe/leitores/1/reservas", &body)
        };
        let any = format!("level=any&pickup={desk}&op=place");
        assert_status(&send(&format!("barcode=nothing&{any}")), 422);
        let placed = send(&format!("barcode=0099&{any}"));
        assert_status(&placed, 200);
        assert!(
            placed.contains("Request placed on 2 editions: the first item to come free meets it."),
            "{placed}"
        );
        let hold = placed
            .split_once("value=\"take_out:")
            .and_then(|(_, rest)| rest.split_once('"'))
            .unwrap()
            .0;
        let out = send(&format!("op=take_out:{hold}"));
        assert_status(&out, 200);
        assert!(out.contains("Edition taken out of the request."), "{out}");
    }
}

#[test]
fn a_library_that_does_not_take_requests_shows_nothing_of_them() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = editions(data.path(), false);
    let ana = patron_sign_in(address);
    assert!(!request(address, "GET", FORM, &ana, "").contains("any-edition-offer"));
    assert_status(&request(address, "GET", PAGE, &ana, ""), 404);
    let token = api_token(address);
    let body = "{\"instance\": 1, \"pickup\": 1}";
    let answer = api(address, "POST", REQUESTS, REQUESTS, Some(&token), body);
    assert_eq!(answer.0, 404);
}

#[test]
fn an_application_asks_for_any_edition_and_takes_one_out() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = editions(data.path(), true);
    let token = api_token(address);
    let body = "{\"instance\": 2, \"pickup\": 1, \"last_day\": \"2099-12-31\"}";
    let (status, _, asked) = api(address, "POST", REQUESTS, REQUESTS, Some(&token), body);
    assert_eq!(status, 201, "{asked}");
    let requested = asked.get("request").unwrap().as_i64().unwrap();
    assert_eq!(asked.get("holds").unwrap().as_array().unwrap().len(), 2);
    let holds = api(address, "GET", HOLDS, HOLDS, Some(&token), "").2;
    let of: Vec<_> = holds
        .as_array()
        .unwrap()
        .iter()
        .map(|hold| hold.get("request").unwrap().as_i64())
        .collect();
    assert_eq!(of, [Some(requested), Some(requested)]);
    for hold in holds.as_array().unwrap() {
        assert_eq!(hold.get("expires_on").unwrap(), "2099-12-31");
    }

    let refused = api(address, "POST", REQUESTS, REQUESTS, Some(&token), body);
    assert_eq!(refused.0, 409);
    assert_eq!(refused.2.get("reason").unwrap(), "too_few_editions");

    let first = holds.pointer("/0/hold").unwrap().as_i64().unwrap();
    let path = REQUEST.replace("{id}", &first.to_string());
    let gone = api(address, "DELETE", &path, REQUEST, Some(&token), "");
    assert_eq!(gone.0, 204);
    let gone = api(address, "DELETE", &path, REQUEST, Some(&token), "");
    assert_eq!(gone.0, 404);
    let holds = api(address, "GET", HOLDS, HOLDS, Some(&token), "").2;
    assert!(holds.pointer("/0/request").unwrap().is_null());
}

/// The library chooses where patrons pick holds up (holds.md, item 5a).
fn library_chooses_pickup(data: &Path) {
    let store = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let changed = store
        .execute(
            "UPDATE circulation_settings SET patrons_choose_pickup = 0",
            [],
        )
        .unwrap();
    assert_eq!(changed, 1);
}

#[test]
fn a_library_that_chooses_the_branch_does_not_ask_for_it() {
    let data = tempfile::tempdir().unwrap();
    let (server, address) = editions(data.path(), true);
    let token = api_token(address);
    let body = "{\"instance\": 1}";
    let without = api(address, "POST", REQUESTS, REQUESTS, Some(&token), body);
    assert_eq!(without.0, 400, "patrons choose, so a branch is needed");
    let ana = patron_sign_in(address);
    let page = request(address, "GET", PAGE, &ana, "");
    let unsaid = post(address, &ana, PAGE, &format!("csrf={}", csrf(&page)));
    assert_status(&unsaid, 422);
    drop(server);

    library_chooses_pickup(data.path());
    let (_server, address) = start(data.path());
    let ana = patron_sign_in(address);
    let page = request(address, "GET", PAGE, &ana, "");
    assert!(
        page.contains("You pick it up at Biblioteca Central.") && !page.contains("name=\"pickup\""),
        "{page}"
    );
    // A form left open still names another branch: the request goes to the patron's own.
    let body = format!("csrf={}&pickup=2", csrf(&page));
    assert_status(&post(address, &ana, PAGE, &body), 303);
    let account = request(address, "GET", "/conta", &ana, "");
    assert!(
        account.contains("pick up at Biblioteca Central") && !account.contains("pick up at Anexo"),
        "{account}"
    );

    let token = api_token(address);
    let holds = api(address, "GET", HOLDS, HOLDS, Some(&token), "").2;
    let first = holds.pointer("/0/hold").unwrap();
    let path = format!("{HOLDS}/{first}");
    let gone = api(
        address,
        "DELETE",
        &path,
        "/api/v1/patron/holds/{id}",
        Some(&token),
        "",
    );
    assert_eq!(gone.0, 204);
    let body = "{\"instance\": 1}";
    let asked = api(address, "POST", REQUESTS, REQUESTS, Some(&token), body);
    assert_eq!(asked.0, 201, "{}", asked.2);
}
