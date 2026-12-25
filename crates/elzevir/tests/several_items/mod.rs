// SPDX-License-Identifier: GPL-3.0-or-later
//! Holds on several Items of a title in one step, by the patron and by the staff
//! (docs/specs/opac/patron-account.md, item 23c; docs/specs/circulation/holds.md, item 67).

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
};

use super::staff_title_holds::done;
use super::*;

const STAFF: &str = "/equipe/circulacao/reservar";

/// One record with three Items, where a patron may keep two holds on it, and whether the
/// library lets several Items be chosen.
pub(super) fn three_items(data: &Path, several: bool) -> i64 {
    let ana = library(data);
    stock(data);
    let store = open(data);
    for barcode in ["0002", "0003"] {
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                instance: elzevir_domain::catalog::InstanceId(1),
                item: ItemData {
                    barcode: Some(barcode.to_owned()),
                    ..ItemData::new("B2", "P1")
                },
            }))),
        );
    }
    let values = [
        ("reservesallowed", "5"),
        ("holds_per_record", "2"),
        ("opacitemholds", "Y"),
    ];
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: values
                .map(|(rule, value)| (rule.to_owned(), Some(value.to_owned())))
                .into(),
        })),
    );
    if several {
        let choice = ChoiceKey::SeveralItems;
        let row_version = store.rows().unwrap().version(choice);
        submit(
            &store,
            WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
                choice: Choice(choice),
                value: ChoiceValue::Boolean(true),
                row_version,
                reason: None,
            }),
        );
    }
    store.shutdown().unwrap();
    ana
}

/// The fields of a form where every one of `items` is checked under `name`.
fn all_checked(name: &str, items: &[String]) -> String {
    let fields: Vec<String> = items.iter().map(|id| format!("&{name}={id}")).collect();
    fields.concat()
}

/// The Items the page lets the person choose, in order, by the name of their field.
fn offered(page: &str, field: &str) -> Vec<String> {
    page.split(&format!("name=\"{field}\" value=\""))
        .skip(1)
        .filter_map(|rest| rest.split_once('"').map(|(id, _)| id.to_owned()))
        .filter(|id| !id.is_empty())
        .collect()
}

/// How many Item-level holds the database keeps for `patron`.
fn item_holds(data: &Path, patron: i64) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT count(*) FROM holds WHERE patron_id = ?1 AND item_level = 1",
            [patron],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn a_patron_holds_the_items_checked_and_the_refused_ones_stay_with_why() {
    let data = tempfile::tempdir().unwrap();
    let ana = three_items(data.path(), true);
    let (_server, address) = start_with_password(data.path(), ana);
    let patron = patron_sign_in(address);
    let path = "/conta/reservar/1";
    let form = request(address, "GET", path, &patron, "");
    let items = offered(&form, "item");
    assert!(
        items.len() == 3
            && form.matches("type=\"checkbox\" name=\"item\"").count() == 3
            && form.contains("Leave them all unchecked for the next item available."),
        "{form}"
    );
    let (token, pickup) = (csrf(&form).to_owned(), selected_option(&form).to_owned());
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let checked = all_checked("item", &items);
    // The third is one more than the rules allow on one record.
    let body = format!("csrf={token}&pickup={pickup}&last_day=2099-01-31{checked}");
    let some = request(address, "POST", path, &headers, &body);
    assert_status(&some, 422);
    assert!(
        some.contains("2 holds placed; the checked items were left out.")
            && offered(&some, "item") == [items[2].clone()]
            && some.contains("class=\"opac-hold-why\"")
            && some.contains("value=\"2099-01-31\""),
        "{some}"
    );
    assert_eq!(item_holds(data.path(), ana), 2);
}

#[test]
fn a_patron_chooses_one_item_unless_the_library_lets_several() {
    let data = tempfile::tempdir().unwrap();
    let ana = three_items(data.path(), false);
    let (_server, address) = start_with_password(data.path(), ana);
    let patron = patron_sign_in(address);
    let path = "/conta/reservar/1";
    let form = request(address, "GET", path, &patron, "");
    let items = offered(&form, "item");
    assert!(items.len() == 3 && !form.contains("type=\"checkbox\" name=\"item\""));
    let (token, pickup) = (csrf(&form).to_owned(), selected_option(&form).to_owned());
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!(
        "csrf={token}&pickup={pickup}&item={}&item={}",
        items[0], items[1]
    );
    assert_status(&request(address, "POST", path, &headers, &body), 400);
    assert_eq!(item_holds(data.path(), ana), 0);
    // The empty choice of the next Item goes with the page, and counts for none.
    let body = format!("csrf={token}&pickup={pickup}&item=&item={}", items[1]);
    assert_status(&request(address, "POST", path, &headers, &body), 303);
    assert_eq!(item_holds(data.path(), ana), 1);
}

#[test]
fn the_staff_choose_the_items_of_one_title() {
    let data = tempfile::tempdir().unwrap();
    let ana = three_items(data.path(), true);
    let (_server, address) = start(data.path());
    let staff = sign_in(address, "cir");
    let page = format!("{STAFF}?registro=1");
    let form = request(address, "GET", &page, &staff, "");
    let items = offered(&form, "exemplar");
    assert!(
        items.len() == 3 && form.matches("type=\"checkbox\" name=\"exemplar\"").count() == 3,
        "{form}"
    );
    let (token, pickup) = (csrf(&form).to_owned(), selected_option(&form).to_owned());
    let headers = format!("{staff}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |fields: &str| {
        let body = format!("csrf={token}&op=place&registro=1&pickup={pickup}{fields}");
        request(address, "POST", STAFF, &headers, &body)
    };
    let checked = all_checked("exemplar", &items);
    // What was checked stays while the patron is not found.
    let nobody = post(&format!("{checked}&leitor="));
    assert_status(&nobody, 422);
    // The page has other marked boxes, those of its own search.
    let kept = nobody
        .lines()
        .filter(|line| line.contains("name=\"exemplar\"") && line.contains(" checked>"));
    assert_eq!(kept.count(), 3, "{nobody}");
    let some = post(&format!("{checked}&leitor=000123"));
    assert_status(&some, 422);
    assert!(
        some.contains("2 holds placed; the checked items were left out.")
            && offered(&some, "exemplar") == [items[2].clone()]
            && some.contains("class=\"opac-hold-why\""),
        "{some}"
    );
    assert_eq!(item_holds(data.path(), ana), 2);
}

#[test]
fn the_staff_choose_one_item_or_the_next_one_when_the_library_does_not_let_several() {
    let data = tempfile::tempdir().unwrap();
    let ana = three_items(data.path(), false);
    let (_server, address) = start(data.path());
    let staff = sign_in(address, "cir");
    let page = format!("{STAFF}?registro=1");
    let form = request(address, "GET", &page, &staff, "");
    let items = offered(&form, "exemplar");
    assert!(
        items.len() == 3 && form.contains("name=\"exemplar\" value=\"\" checked"),
        "{form}"
    );
    let (token, pickup) = (csrf(&form).to_owned(), selected_option(&form).to_owned());
    let headers = format!("{staff}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |fields: &str| {
        let common = "op=place&registro=1&leitor=000123";
        let body = format!("csrf={token}&{common}&pickup={pickup}{fields}");
        request(address, "POST", STAFF, &headers, &body)
    };
    let two = format!("&exemplar={}&exemplar={}", items[0], items[1]);
    assert_status(&post(&two), 400);
    assert_eq!(item_holds(data.path(), ana), 0);
    let one = done(address, &staff, &post(&format!("&exemplar={}", items[1])));
    assert!(one.contains("1 hold placed."), "{one}");
    assert_eq!(item_holds(data.path(), ana), 1);
}
