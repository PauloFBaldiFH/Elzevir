// SPDX-License-Identifier: GPL-3.0-or-later
//! A hold for one volume of a title, on the OPAC, at the desk and through the API
//! (docs/specs/circulation/volume-holds.md, items 3 to 6 and 15).

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand,
};
use elzevir_domain::catalog::InstanceId;

use super::several_titles::four_titles;
use super::*;

const OWN: &str = "/conta/reservar/1";
const DESK: &str = "/equipe/circulacao/reservar";

/// The title of the record 1 in two volumes, with two copies of the first and one Item that says
/// no volume.
fn in_volumes(data: &Path, by_volume: bool) -> i64 {
    let ana = four_titles(data);
    let store = open(data);
    for (barcode, volume) in [("1-A", "v. 1"), ("1-B", "v. 1"), ("2-A", "v. 2")] {
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                instance: InstanceId(1),
                item: ItemData {
                    barcode: Some(barcode.to_owned()),
                    enumeration: Some(volume.to_owned()),
                    ..ItemData::new("B2", "P1")
                },
            }))),
        );
    }
    let values = vec![(
        Choice(ChoiceKey::HoldByVolume),
        ChoiceValue::Boolean(by_volume),
    )];
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha { values }),
    );
    store.shutdown().unwrap();
    ana
}

/// The volumes the database keeps for the holds, in order.
fn volumes_asked(data: &Path) -> Vec<Option<String>> {
    let database = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let mut statement = database
        .prepare("SELECT volume FROM holds ORDER BY id")
        .unwrap();
    let rows = statement.query_map([], |row| row.get(0)).unwrap();
    rows.collect::<Result<_, _>>().unwrap()
}

/// The id of the Item with `barcode`.
fn item(data: &Path, barcode: &str) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT id FROM items WHERE barcode = ?1",
            [barcode],
            |row| row.get(0),
        )
        .unwrap()
}

/// The value of the choice of the volume named `label`.
fn choice<'a>(form: &'a str, label: &str) -> &'a str {
    let (before, _) = form.split_once(&format!("> {label}</label>")).unwrap();
    let (_, value) = before.rsplit_once("name=\"volume\" value=\"").unwrap();
    value.split_once('"').unwrap().0
}

#[test]
fn off_as_in_koha_no_form_speaks_of_volumes() {
    let data = tempfile::tempdir().unwrap();
    let ana = in_volumes(data.path(), false);
    let (_server, address) = start_with_password(data.path(), ana);
    let patron = patron_sign_in(address);
    let own = request(address, "GET", OWN, &patron, "");
    assert_status(&own, 200);
    assert!(!own.contains("name=\"volume\""), "{own}");
    let staff = sign_in(address, "cir");
    let desk = request(address, "GET", &format!("{DESK}?registro=1"), &staff, "");
    assert_status(&desk, 200);
    assert!(!desk.contains("name=\"volume\""), "{desk}");
}

#[test]
fn the_patron_chooses_the_volume_and_reads_it_in_their_account() {
    let data = tempfile::tempdir().unwrap();
    let ana = in_volumes(data.path(), true);
    let (_server, address) = start_with_password(data.path(), ana);
    let patron = patron_sign_in(address);
    let form = request(address, "GET", OWN, &patron, "");
    assert!(form.contains("Which volume"), "{form}");
    // Each volume once, and none chosen for the patron.
    assert_eq!(form.matches("> v. 1</label>").count(), 1, "{form}");
    assert!(!form.contains("name=\"volume\" value=\"any\" required checked"));
    let (token, pickup) = (csrf(&form).to_owned(), selected_option(&form).to_owned());
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |fields: &str| {
        let body = format!("csrf={token}&pickup={pickup}&{fields}");
        request(address, "POST", OWN, &headers, &body)
    };
    let missing = post("");
    assert_status(&missing, 422);
    assert!(missing.contains("Choose the volume."), "{missing}");
    assert_eq!(volumes_asked(data.path()), []);
    assert_status(&post("volume=nenhum"), 422);
    assert_status(&post(&format!("volume={}", choice(&form, "v. 2"))), 303);
    assert_eq!(volumes_asked(data.path()), [Some("v. 2".to_owned())]);
    let account = request(address, "GET", "/conta", &patron, "");
    assert!(account.contains(" · v. 2"), "{account}");
}

#[test]
fn the_desk_chooses_the_volume_of_a_title_held_by_itself() {
    let data = tempfile::tempdir().unwrap();
    in_volumes(data.path(), true);
    let (_server, address) = start(data.path());
    let staff = sign_in(address, "cir");
    let form = request(address, "GET", &format!("{DESK}?registro=1"), &staff, "");
    let (token, pickup) = (csrf(&form).to_owned(), selected_option(&form).to_owned());
    let headers = format!("{staff}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |fields: &str| {
        let body = format!("csrf={token}&op=place&pickup={pickup}&leitor=000123&{fields}");
        request(address, "POST", DESK, &headers, &body)
    };
    let missing = post("registro=1");
    assert_status(&missing, 422);
    assert!(missing.contains("Choose the volume."), "{missing}");
    // Among other titles nobody is asked, so the title in volumes stays to be held by itself.
    let among = post("registro=1&registro=2");
    assert!(among.contains("hold it by itself, to choose"), "{among}");
    let wanted = choice(&form, "v. 1");
    assert_status(&post(&format!("registro=1&volume={wanted}")), 303);
    assert_eq!(volumes_asked(data.path()), [None, Some("v. 1".to_owned())]);
    let queue = request(address, "GET", "/equipe/circulacao/filas/1", &staff, "");
    assert!(queue.contains("Any Item of “v. 1”"), "{queue}");
}

#[test]
fn the_api_takes_the_volume_of_an_item_and_answers_its_name() {
    const HOLDS: &str = "/api/v1/patron/holds";
    for by_volume in [false, true] {
        let data = tempfile::tempdir().unwrap();
        let ana = in_volumes(data.path(), by_volume);
        let (_server, address) = start_with_password(data.path(), ana);
        let token = api_token(address);
        let send = |method: &str, body: &str| {
            api(address, method, HOLDS, HOLDS, Some(token.as_str()), body)
        };
        let of = |barcode: &str| {
            let item = item(data.path(), barcode);
            format!(r#"{{"instance": 1, "pickup": 1, "volume_of": {item}}}"#)
        };
        let both = r#"{"instance": 1, "pickup": 1, "item": 1, "volume_of": 1}"#;
        assert_eq!(send("POST", both).0, 400);
        // This Item says no volume.
        let (status, _, answer) = send("POST", &of("0001"));
        assert_eq!((status, &answer["reason"]), (409, &"volume".into()));
        let (status, _, answer) = send("POST", &of("1-B"));
        if by_volume {
            assert_eq!(status, 201, "{answer}");
            let (_, _, list) = send("GET", "");
            assert_eq!(list[0]["volume"], "v. 1");
        } else {
            assert_eq!((status, &answer["reason"]), (409, &"volume".into()));
        }
    }
}
