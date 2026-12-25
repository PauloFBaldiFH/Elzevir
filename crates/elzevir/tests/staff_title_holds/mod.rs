// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff hold the titles selected, for one patron
//! (docs/specs/circulation/holds.md, items 62 to 66).

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
};

use super::several_titles::four_titles;
use super::*;

const PAGE: &str = "/equipe/circulacao/reservar";
const TITLES: &str = "registro=1&registro=4&registro=2&registro=3";

/// How many holds the database keeps for `patron`.
fn holds_of(data: &Path, patron: i64) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT count(*) FROM holds WHERE patron_id = ?1 AND item_id IS NULL",
            [patron],
            |row| row.get(0),
        )
        .unwrap()
}

/// The library places holds on one title at a time.
fn one_at_a_time(data: &Path) {
    let store = open(data);
    let choice = ChoiceKey::SeveralTitles;
    let row_version = store.rows().unwrap().version(choice);
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value: ChoiceValue::Boolean(false),
            row_version,
            reason: None,
        }),
    );
    store.shutdown().unwrap();
}

/// Where every hold placed leads, read as the browser does.
pub(super) fn done(address: SocketAddr, who: &str, answer: &str) -> String {
    assert_status(answer, 303);
    let to = answer.split_once("location: ").unwrap().1;
    let to = to.lines().next().unwrap().trim();
    request(address, "GET", to, who, "")
}

/// Posts `fields` to the page, as the page's own form does.
fn post(address: SocketAddr, who: &str, fields: &str) -> String {
    let form = request(address, "GET", &format!("{PAGE}?registro=1"), who, "");
    let token = csrf(&form);
    let headers = format!("{who}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!("csrf={token}&op=place&{fields}");
    request(address, "POST", PAGE, &headers, &body)
}

#[test]
fn the_titles_selected_are_held_for_the_patron_picked() {
    let data = tempfile::tempdir().unwrap();
    let ana = four_titles(data.path());
    let (_server, address) = start(data.path());
    let staff = sign_in(address, "cir");
    let get = |path: &str| request(address, "GET", path, &staff, "");

    let form = get(&format!("{PAGE}?{TITLES}"));
    assert_status(&form, 200);
    assert!(
        form.contains("no-store") && form.matches("name=\"registro\"").count() == 4,
        "{form}"
    );
    let pickup = selected_option(&form).to_owned();
    let nothing = get(PAGE);
    assert_status(&nothing, 200);
    assert!(
        nothing.contains("Select the titles in the catalog"),
        "{nothing}"
    );
    assert_status(&get(&format!("{PAGE}?registro=x")), 400);

    let common = format!("{TITLES}&pickup={pickup}&first-day=&last-day=2099-01-31&note=Aula");
    // Nobody typed, nobody found, and a name, which never chooses by itself.
    let nobody = post(address, &staff, &format!("{common}&leitor="));
    assert_status(&nobody, 422);
    assert!(nobody.contains("Type the patron’s card number or name."));
    let unknown = post(address, &staff, &format!("{common}&leitor=Ningu%C3%A9m"));
    assert_status(&unknown, 422);
    assert!(
        unknown.contains("No patron was found with these words."),
        "{unknown}"
    );
    let found = post(address, &staff, &format!("{common}&leitor=silva"));
    assert_status(&found, 422);
    assert!(
        found.contains("Choose which patron the holds are for.")
            && found.contains(&format!("name=\"escolhido\" value=\"{ana}\""))
            && found.contains("name=\"buscado\" value=\"silva\"")
            && found.contains("value=\"2099-01-31\"")
            && found.contains("000123"),
        "{found}"
    );
    assert_eq!(holds_of(data.path(), ana), 0);

    // One title has no Item, and the third hold is one more than the rules allow.
    let picked = format!("{common}&leitor=silva&buscado=silva&escolhido={ana}");
    let some = post(address, &staff, &picked);
    assert_status(&some, 422);
    assert!(
        some.contains("2 holds placed. The titles below were left out")
            && some.contains("This title has no item with a barcode")
            && some.contains(&format!("/equipe/leitores/{ana}?secao=reservas"))
            && some.matches("name=\"registro\"").count() == 2
            && some.contains("Dom Pedro")
            && !some.contains("Dom Quixote"),
        "{some}"
    );
    assert_eq!(holds_of(data.path(), ana), 2);
}

#[test]
fn a_card_number_goes_on_at_once_and_reloading_holds_nothing_again() {
    let data = tempfile::tempdir().unwrap();
    let ana = four_titles(data.path());
    let (_server, address) = start(data.path());
    let staff = sign_in(address, "cir");
    let form = request(address, "GET", &format!("{PAGE}?registro=2"), &staff, "");
    let pickup = selected_option(&form).to_owned();
    let fields = format!("registro=2&registro=3&pickup={pickup}&leitor=000123");
    let placed = done(address, &staff, &post(address, &staff, &fields));
    // The answer leads to a page of its own, so reloading it places nothing.
    assert!(
        placed.contains("2 holds placed.")
            && placed.contains(&format!("/equipe/leitores/{ana}?secao=reservas"))
            && !placed.contains("name=\"registro\""),
        "{placed}"
    );
    assert_eq!(holds_of(data.path(), ana), 2);
    let broken = format!("{fields}&last-day=ontem");
    assert_status(&post(address, &staff, &broken), 400);
    assert_status(&post(address, &staff, "registro=2&leitor=000123"), 400);
    let headers = format!("{staff}Content-Type: application/x-www-form-urlencoded\r\n");
    let forged = format!("csrf=forged&op=place&{fields}");
    assert_status(&request(address, "POST", PAGE, &headers, &forged), 403);
}

#[test]
fn the_catalog_offers_what_the_library_chose_to_who_places_holds() {
    let data = tempfile::tempdir().unwrap();
    let ana = four_titles(data.path());
    let selection = "class=\"selection-title-holds\"";
    let card = "href=\"/equipe/circulacao/reservar?registro=2\"";
    {
        let (_server, address) = start(data.path());
        let staff = sign_in(address, "cir");
        // Without the desk there is no way in, and the address explains.
        let cataloguer = sign_in(address, "cat");
        let catalog = request(address, "GET", "/equipe/acervo", &cataloguer, "");
        assert!(!catalog.contains(selection) && !catalog.contains(card));
        let page = format!("{PAGE}?registro=2");
        assert_status(&request(address, "GET", &page, &cataloguer, ""), 403);
        let catalog = request(address, "GET", "/equipe/acervo", &staff, "");
        assert!(
            catalog.contains(selection) && catalog.contains(card),
            "{catalog}"
        );
    }
    one_at_a_time(data.path());
    let (_server, address) = start(data.path());
    let staff = sign_in(address, "cir");
    let catalog = request(address, "GET", "/equipe/acervo", &staff, "");
    assert!(!catalog.contains(selection) && catalog.contains(card));
    let several = request(address, "GET", &format!("{PAGE}?{TITLES}"), &staff, "");
    assert_status(&several, 422);
    assert!(
        several.contains("one title at a time, under “Holds” in Policy choices")
            && !several.contains("name=\"registro\""),
        "{several}"
    );
    let form = request(address, "GET", &format!("{PAGE}?registro=2"), &staff, "");
    let pickup = selected_option(&form).to_owned();
    let refused = post(
        address,
        &staff,
        &format!("registro=2&registro=3&pickup={pickup}&leitor=000123"),
    );
    assert_status(&refused, 422);
    assert_eq!(holds_of(data.path(), ana), 0);
    let one = format!("registro=2&pickup={pickup}&leitor=000123");
    let placed = done(address, &staff, &post(address, &staff, &one));
    assert!(placed.contains("1 hold placed."), "{placed}");
    assert_eq!(holds_of(data.path(), ana), 1);
}

#[test]
fn a_patron_out_of_the_accounts_sight_is_answered_as_nobody() {
    let data = tempfile::tempdir().unwrap();
    let ana = four_titles(data.path());
    // The account works at a branch that is not the patron's.
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (9001, 'Unidade Fictícia');
             INSERT INTO staff_reach (staff_id)
                 SELECT id FROM staff_accounts WHERE login = 'cir';
             INSERT INTO staff_reach_branches (staff_id, branch_id)
                 SELECT id, 9001 FROM staff_accounts WHERE login = 'cir';
             DELETE FROM staff_permissions
                 WHERE permission = 'see_other_branch_patrons'
                   AND staff_id = (SELECT id FROM staff_accounts WHERE login = 'cir');",
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let staff = sign_in(address, "cir");
    // By card number, by name, and picked on a page kept from before.
    for who in [
        "leitor=000123".to_owned(),
        "leitor=silva".to_owned(),
        format!("leitor=silva&buscado=silva&escolhido={ana}"),
    ] {
        let fields = format!("registro=2&pickup=9001&{who}");
        let answer = post(address, &staff, &fields);
        assert_status(&answer, 422);
        assert!(
            answer.contains("No patron was found with these words.")
                && !answer.contains(&format!("/equipe/leitores/{ana}"))
                && !answer.contains("name=\"escolhido\""),
            "{who}: {answer}"
        );
    }
    assert_eq!(holds_of(data.path(), ana), 0);
}
