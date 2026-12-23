// SPDX-License-Identifier: GPL-3.0-or-later
//! The OPAC hold form under `opacitemholds` (docs/specs/opac/patron-account.md, item 21;
//! docs/specs/circulation/holds.md, item 4.9; evolution item W2-20).

use elzevir_app::catalog::CatalogReader;
use elzevir_app::opac_rules::{ItemRule, OpacRulesCommand, OpacRulesStore};

use super::*;

/// A library whose only record has one Item on the shelf, with `opacitemholds` set to
/// `value` for every policy, and its server with Ana signed in on the OPAC.
fn opac_with(data: &Path, value: Option<&str>) -> (Server, SocketAddr, String) {
    let ana = library(data);
    stock(data);
    let store = open(data);
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                ("reservesallowed".to_owned(), Some("3".to_owned())),
                ("opacitemholds".to_owned(), value.map(str::to_owned)),
            ],
        })),
    );
    store.shutdown().unwrap();
    let (server, address) = start_with_password(data, ana);
    let patron = patron_sign_in(address);
    (server, address, patron)
}

/// The Item ids the form lets the patron choose.
fn chosen_items(form: &str) -> Vec<String> {
    form.split("name=\"item\" value=\"")
        .skip(1)
        .filter_map(|rest| rest.split_once('"').map(|(id, _)| id.to_owned()))
        .filter(|id| !id.is_empty())
        .collect()
}

#[test]
fn without_a_rule_the_patron_chooses_the_next_item_or_one_item() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address, patron) = opac_with(data.path(), None);
    let form = request(address, "GET", "/conta/reservar/1", &patron, "");
    assert_status(&form, 200);
    assert!(
        form.contains("Which item")
            && form.contains("name=\"item\" value=\"\" checked")
            && form.contains("The next item available")
            && form.contains("Livros · Anexo · 0001"),
        "{form}"
    );
    let items = chosen_items(&form);
    assert_eq!(items.len(), 1, "{form}");
    let (token, pickup) = (csrf(&form).to_owned(), selected_option(&form).to_owned());
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let placed = request(
        address,
        "POST",
        "/conta/reservar/1",
        &headers,
        &format!("csrf={token}&pickup={pickup}&item={}", items[0]),
    );
    assert_status(&placed, 303);
    let account = request(address, "GET", "/conta", &patron, "");
    assert!(account.contains("Place 1"), "{account}");
}

#[test]
fn under_n_the_form_offers_the_next_item_only_and_the_server_refuses_a_choice() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address, patron) = opac_with(data.path(), Some("N"));
    let form = request(address, "GET", "/conta/reservar/1", &patron, "");
    assert!(
        !form.contains("Which item") && chosen_items(&form).is_empty(),
        "{form}"
    );
    let (token, pickup) = (csrf(&form).to_owned(), selected_option(&form).to_owned());
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    // A hand-made request for the Item is refused, with the next step.
    let chosen = request(
        address,
        "POST",
        "/conta/reservar/1",
        &headers,
        &format!("csrf={token}&pickup={pickup}&item=1"),
    );
    assert_status(&chosen, 422);
    assert!(
        chosen.contains("for the next item available only; choose that option"),
        "{chosen}"
    );
    let record = request(
        address,
        "POST",
        "/conta/reservar/1",
        &headers,
        &format!("csrf={token}&pickup={pickup}"),
    );
    assert_status(&record, 303);
}

#[test]
fn under_f_the_patron_must_choose_the_item() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address, patron) = opac_with(data.path(), Some("F"));
    let form = request(address, "GET", "/conta/reservar/1", &patron, "");
    let items = chosen_items(&form);
    assert!(
        !form.contains("The next item available")
            && form.contains("The library asks you to choose the item.")
            && form.contains(" required>")
            && items.len() == 1,
        "{form}"
    );
    let (token, pickup) = (csrf(&form).to_owned(), selected_option(&form).to_owned());
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let record = request(
        address,
        "POST",
        "/conta/reservar/1",
        &headers,
        &format!("csrf={token}&pickup={pickup}&item="),
    );
    assert_status(&record, 422);
    assert!(
        record.contains("ask you to choose the item; choose one of the list"),
        "{record}"
    );
    let chosen = request(
        address,
        "POST",
        "/conta/reservar/1",
        &headers,
        &format!("csrf={token}&pickup={pickup}&item={}", items[0]),
    );
    assert_status(&chosen, 303);
}

#[test]
fn a_copy_a_rule_hides_is_neither_offered_nor_taken() {
    // docs/specs/catalog/opac-visibility.md, item 15.
    let data = tempfile::tempdir().unwrap();
    let (server, address, patron) = opac_with(data.path(), None);
    let form = request(address, "GET", "/conta/reservar/1", &patron, "");
    let items = chosen_items(&form);
    drop(server);
    let rule = |hide_emptied_records, exempt_categories| {
        let store = open(data.path());
        let policy = store.codes().unwrap().policies.first().unwrap().id;
        let row_version = store.opac_rules().unwrap().row_version;
        submit(
            &store,
            WriteCommand::OpacRules(OpacRulesCommand::Save {
                rules: vec![ItemRule::Policy(policy)],
                hide_emptied_records,
                exempt_categories,
                row_version,
            }),
        );
        store.shutdown().unwrap();
    };
    // The record stays in the OPAC without its copy: there is nothing to hold.
    rule(Some(false), Vec::new());
    let (server, address) = start(data.path());
    let patron = patron_sign_in(address);
    assert_status(&request(address, "GET", "/record/1", "", ""), 200);
    let form = request(address, "GET", "/conta/reservar/1", &patron, "");
    assert_eq!(chosen_items(&form), Vec::<String>::new(), "{form}");
    let (token, pickup) = (csrf(&form).to_owned(), selected_option(&form).to_owned());
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    for item in ["", items[0].as_str()] {
        let asked = format!("csrf={token}&pickup={pickup}&item={item}");
        let placed = request(address, "POST", "/conta/reservar/1", &headers, &asked);
        assert_status(&placed, 422);
    }
    drop(server);
    // The record leaves with its copy: so does the form.
    rule(None, Vec::new());
    let (server, address) = start(data.path());
    let patron = patron_sign_in(address);
    let form = request(address, "GET", "/conta/reservar/1", &patron, "");
    assert_status(&form, 404);
    drop(server);
    // The library lets her category see what the rules hide: she chooses the copy and
    // holds it (item 26).
    let store = open(data.path());
    let hers = store.categories().unwrap();
    store.shutdown().unwrap();
    rule(None, hers.iter().map(|category| category.id).collect());
    let (_server, address) = start(data.path());
    let patron = patron_sign_in(address);
    assert_status(&request(address, "GET", "/record/1", "", ""), 404);
    let form = request(address, "GET", "/conta/reservar/1", &patron, "");
    assert_eq!(chosen_items(&form), items, "{form}");
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let asked = format!(
        "csrf={}&pickup={}&item={}",
        csrf(&form),
        selected_option(&form),
        items[0]
    );
    let placed = request(address, "POST", "/conta/reservar/1", &headers, &asked);
    assert_status(&placed, 303);
}
