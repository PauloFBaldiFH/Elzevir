// SPDX-License-Identifier: GPL-3.0-or-later
//! The catalog only for who signed in, and the OPAC without patron accounts, on every
//! address the server routes (docs/specs/opac/closed-catalog.md).

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
    OptionName, OptionSet,
};
use elzevir_app::commands::StaffCommand;
use elzevir_app::staff::Permission;

use super::*;

/// The titles nobody reads without signing in, and the published list that holds them.
const CATALOG: [&str; 3] = [EMPTIED, MIXED, "Novidades do farol"];
const BROWSER: &str = "Accept: text/html,application/xhtml+xml\r\n";

pub(crate) fn choose(data: &Path, choice: ChoiceKey, value: bool) {
    choose_value(data, choice, ChoiceValue::Boolean(value));
}

/// Saves `value`, one of the names `choice` lists.
pub(crate) fn choose_option(data: &Path, choice: ChoiceKey, value: &str) {
    let value = ChoiceValue::Option(OptionName::declared(value).unwrap());
    choose_value(data, choice, value);
}

fn choose_value(data: &Path, choice: ChoiceKey, value: ChoiceValue) {
    let store = open(data);
    let row_version = store.rows().unwrap().version(choice);
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value,
            row_version,
            reason: None,
        }),
    );
    store.shutdown().unwrap();
}

/// The library, a patron of card 000001 and the staff account `ana`.
fn library_with_people(data: &Path) {
    library(data);
    let store = open(data);
    patron(&store, "000001");
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "ana".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [Permission::StaffInterface, Permission::Cataloguing]
                .into_iter()
                .collect(),
        }),
    );
    store.shutdown().unwrap();
}

/// Every address the server routes outside the staff interface, the account included,
/// asked in each way the public asks.
fn every_address() -> BTreeSet<String> {
    let account = routed_addresses()
        .into_iter()
        .filter(|address| !address.starts_with("/equipe"));
    public_requests().into_iter().chain(account).collect()
}

fn status(address: SocketAddr, path: &str, headers: &str) -> String {
    let answer = request(address, "GET", path, headers, "");
    answer.lines().next().unwrap().to_owned()
}

#[test]
fn a_closed_catalog_answers_nobody_who_did_not_sign_in() {
    let data = tempfile::tempdir().unwrap();
    library_with_people(data.path());
    let asked = every_address();
    let (server, address) = start(data.path());
    indexed(address, "VISIVEL-2");
    // Open, the same walk finds what it looks for.
    assert!(said(address, "", &asked, &CATALOG).len() > 10);
    drop(server);

    choose(data.path(), ChoiceKey::PublicCatalog, false);
    let (_server, address) = start(data.path());
    let insider = signed_in(address, "000001");
    let deadline = Instant::now() + Duration::from_secs(30);
    while !request(address, "GET", "/search?q=anais", &insider, "").contains(MIXED) {
        assert!(Instant::now() < deadline, "the index never caught up");
        std::thread::sleep(Duration::from_millis(50));
    }

    assert_eq!(said(address, "", &asked, &CATALOG), BTreeMap::new());
    assert_eq!(said(address, BROWSER, &asked, &CATALOG), BTreeMap::new());
    // An invented session or token opens nothing.
    let invented = "Cookie: elzevir_patron=0; elzevir_session=0\r\nAuthorization: Bearer 0\r\n";
    assert_eq!(said(address, invented, &asked, &CATALOG), BTreeMap::new());
    // Covers and forms carry no text: they are refused by their answer.
    for path in [
        "/capa/2",
        "/capa/2/miniatura",
        "/sitemap.xml",
        "/oai",
        "/sru",
    ] {
        assert_eq!(
            status(address, path, ""),
            "HTTP/1.0 403 Forbidden",
            "{path}"
        );
    }
    assert_eq!(
        status(address, "/oai?verb=Identify", BROWSER),
        "HTTP/1.0 403 Forbidden"
    );
    let api = request(address, "GET", "/api/v1/search?q=anais", "", "");
    assert!(api.starts_with("HTTP/1.0 401 "), "{api}");
    assert_eq!(header(&api, "www-authenticate"), Some("Bearer"));
    let posted = request(address, "POST", "/record/2/report", "", "");
    assert!(posted.starts_with("HTTP/1.0 403 "), "{posted}");
    assert!(request(address, "GET", "/robots.txt", "", "").ends_with("Disallow: /\n"));
}

#[test]
fn who_signs_in_reads_the_closed_catalog_and_comes_back_to_the_page_asked() {
    let data = tempfile::tempdir().unwrap();
    library_with_people(data.path());
    choose(data.path(), ChoiceKey::PublicCatalog, false);
    let (_server, address) = start(data.path());

    // The browser goes to the sign-in, which says why and leads back.
    let sent = request(address, "GET", "/record/2?x=1", BROWSER, "");
    assert!(sent.starts_with("HTTP/1.0 303 "), "{sent}");
    let sign_in_page = header(&sent, "location").unwrap();
    assert_eq!(sign_in_page, "/conta/entrar?voltar=%2Frecord%2F2%3Fx%3D1");
    let form = request(address, "GET", sign_in_page, BROWSER, "");
    assert!(
        form.contains("catalog is only for who has an account"),
        "{form}"
    );
    assert!(
        form.contains("name=\"voltar\" value=\"/record/2?x=1\""),
        "{form}"
    );
    // Part of a page whose session ended goes to the sign-in as a whole.
    let part = request(address, "GET", "/search?q=x", "HX-Request: true\r\n", "");
    assert_eq!(header(&part, "hx-redirect"), Some("/conta/entrar"));

    let patron = signed_in(address, "000001");
    let page = request(address, "GET", "/record/2", &patron, "");
    assert!(page.contains(MIXED), "{page}");
    assert_eq!(header(&page, "cache-control"), Some("no-store"));
    let cover = request(address, "GET", "/capa/2", &patron, "");
    assert!(cover.starts_with("HTTP/1.0 200 "));
    assert_eq!(header(&cover, "cache-control"), Some("private, no-cache"));

    let (staff, _) = running_server::sign_in(address, "ana", "synthetic-password");
    assert!(request(address, "GET", "/record/2", &staff, "").contains(MIXED));

    // A program signs in with the patron's token.
    let issued = request(
        address,
        "POST",
        "/api/v1/patron/tokens",
        "Content-Type: application/json\r\n",
        "{\"card\":\"000001\",\"password\":\"leitura-segura\"}",
    );
    let bearer = format!(
        "Authorization: Bearer {}\r\n",
        between(&issued, "\"token\":\"", '"')
    );
    let record = request(address, "GET", "/api/v1/instances/2", &bearer, "");
    assert!(record.contains(MIXED), "{record}");
}

#[test]
fn an_opac_without_accounts_offers_none_and_ends_the_open_ones() {
    let data = tempfile::tempdir().unwrap();
    library_with_people(data.path());
    let (server, address) = start(data.path());
    let home = request(address, "GET", "/", "", "");
    assert!(home.contains("action=\"/conta/entrar\""), "{home}");
    let record = request(address, "GET", "/record/2", "", "");
    assert!(record.contains("href=\"/conta/"), "{record}");
    drop(server);

    choose(data.path(), ChoiceKey::PatronAccounts, false);
    let (server, address) = start(data.path());
    // The catalog goes on, with nothing that leads to an account.
    for path in ["/", "/search?q=anais", "/record/2", "/listas/1"] {
        let page = request(address, "GET", path, "", "");
        assert!(page.starts_with("HTTP/1.0 200 "), "{path}");
        assert!(!page.contains("=\"/conta"), "{path}: {page}");
    }
    for path in ["/conta", "/conta/entrar", "/conta/senha", "/conta/cadastro"] {
        let page = request(address, "GET", path, "", "");
        assert!(page.starts_with("HTTP/1.0 404 "), "{path}");
        assert!(page.contains("does not offer patron accounts"), "{page}");
    }
    let credentials = "{\"card\":\"000001\",\"password\":\"leitura-segura\"}";
    let json = "Content-Type: application/json\r\n";
    let refused = request(address, "POST", "/api/v1/patron/tokens", json, credentials);
    assert!(refused.starts_with("HTTP/1.0 404 "), "{refused}");
    drop(server);

    // With both choices only the staff gets in, and the page says it.
    choose(data.path(), ChoiceKey::PublicCatalog, false);
    let (_server, address) = start(data.path());
    let page = request(address, "GET", "/conta/entrar", "", "");
    assert!(page.contains("is not open to the public"), "{page}");
    let (staff, _) = running_server::sign_in(address, "ana", "synthetic-password");
    assert!(request(address, "GET", "/record/2", &staff, "").contains(MIXED));
}

/// The patron's token of the API.
fn token(address: SocketAddr) -> String {
    let issued = request(
        address,
        "POST",
        "/api/v1/patron/tokens",
        "Content-Type: application/json\r\n",
        "{\"card\":\"000001\",\"password\":\"leitura-segura\"}",
    );
    format!(
        "Authorization: Bearer {}\r\n",
        between(&issued, "\"token\":\"", '"')
    )
}

/// docs/specs/opac/patron-account.md, items 20a and 23d.
#[test]
fn a_library_that_renews_and_takes_holds_at_the_desk_offers_neither_online() {
    let data = tempfile::tempdir().unwrap();
    library_with_people(data.path());
    let (server, address) = start(data.path());
    let record = request(address, "GET", "/record/2", "", "");
    assert!(record.contains("/conta/reservar/2"), "{record}");
    drop(server);

    choose(data.path(), ChoiceKey::HoldRequests, false);
    choose(data.path(), ChoiceKey::Renewals, false);
    let (_server, address) = start(data.path());
    let patron = signed_in(address, "000001");
    for path in ["/record/2", "/search?q=anais"] {
        let page = request(address, "GET", path, &patron, "");
        assert!(!page.contains("/conta/reservar"), "{path}: {page}");
    }
    for path in ["/conta/reservar/2", "/conta/reservar?registro=2"] {
        let page = request(address, "GET", path, &patron, "");
        assert!(page.starts_with("HTTP/1.0 404 "), "{path}: {page}");
        assert!(page.contains("takes holds at the desk only"), "{page}");
    }
    let account = request(address, "GET", "/conta", &patron, "");
    let csrf = between(&account, "name=\"csrf\" value=\"", '"');
    let form = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    // A renewal sent from a page open since before the choice changes nothing.
    let sent = request(
        address,
        "POST",
        "/conta/renovar",
        &form,
        &format!("csrf={csrf}&barcode=VISIVEL-2"),
    );
    assert_eq!(
        header(&sent, "location"),
        Some("/conta?recusa=not_offered#loans-title")
    );
    let told = request(address, "GET", "/conta?recusa=not_offered", &patron, "");
    assert!(told.contains("renews loans at the desk only"), "{told}");

    let bearer = token(address);
    let json = format!("{bearer}Content-Type: application/json\r\n");
    let hold = "{\"instance\":2,\"pickup\":1}";
    for (path, body) in [
        ("/api/v1/patron/holds", hold),
        ("/api/v1/patron/hold-requests", hold),
        ("/api/v1/patron/loans/1/renewal", ""),
    ] {
        let answer = request(address, "POST", path, &json, body);
        assert!(answer.starts_with("HTTP/1.0 409 "), "{path}: {answer}");
        assert!(answer.contains("\"reason\":\"not_offered\""), "{answer}");
    }
    // The holds and loans are still read.
    let holds = request(address, "GET", "/api/v1/patron/holds", &bearer, "");
    assert!(holds.starts_with("HTTP/1.0 200 "), "{holds}");
}

/// What the API answers to the pair, by its status.
fn tried(address: SocketAddr, typed: &str, password: &str) -> String {
    let answer = request(
        address,
        "POST",
        "/api/v1/patron/tokens",
        "Content-Type: application/json\r\n",
        &format!("{{\"card\":\"{typed}\",\"password\":\"{password}\"}}"),
    );
    answer.split(' ').nth(1).unwrap().to_owned()
}

/// docs/specs/opac/patron-account.md, item 5a.
#[test]
fn an_email_or_an_id_number_signs_in_where_the_library_takes_it() {
    const RIGHT: &str = "leitura-segura";
    let data = tempfile::tempdir().unwrap();
    library_with_people(data.path());
    let store = open(data.path());
    for card in ["000002", "000003"] {
        patron(&store, card);
    }
    store.shutdown().unwrap();
    let details = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    details
        .execute_batch(
            "UPDATE patrons SET email = 'Lia@Example.org', cpf = '52998224725'
              WHERE cardnumber = '000001';
             UPDATE patrons SET second_email = 'casa@example.org'
              WHERE cardnumber IN ('000002', '000003');",
        )
        .unwrap();
    drop(details);

    // As the library has it, only the card number signs in.
    let (server, address) = start(data.path());
    for typed in ["lia@example.org", "529.982.247-25"] {
        assert_eq!(tried(address, typed, RIGHT), "401", "{typed}");
    }
    assert_eq!(tried(address, "000001", RIGHT), "201");
    drop(server);

    let any = OptionName::declared("any").unwrap();
    choose_value(data.path(), ChoiceKey::SignInWith, ChoiceValue::Option(any));
    let (server, address) = start(data.path());
    for typed in [
        "000001",
        " LIA@example.org",
        "529.982.247-25",
        "52998224725",
    ] {
        assert_eq!(tried(address, typed, RIGHT), "201", "{typed}");
    }
    // Two patrons have it, and nobody has the other: the same answer.
    for typed in ["casa@example.org", "ninguem@example.org"] {
        assert_eq!(tried(address, typed, RIGHT), "401", "{typed}");
    }
    let page = request(address, "GET", "/conta/entrar", "", "");
    assert!(page.contains("Card number, e-mail or ID number"), "{page}");

    // Three ways of writing the same patron are five tries, not fifteen, and the way not
    // tried yet does not tell that the patron exists.
    for typed in [
        "lia@example.org",
        "LIA@EXAMPLE.ORG",
        "52998224725",
        "529.982.247-25",
        "000001",
    ] {
        assert_eq!(tried(address, typed, "errada-mesmo"), "401", "{typed}");
    }
    assert_eq!(tried(address, "000001", RIGHT), "429");
    assert_eq!(tried(address, "lia@example.org", RIGHT), "401");
    assert_eq!(tried(address, "ninguem@example.org", RIGHT), "401");
    drop(server);
}

/// docs/specs/opac/virtual-card.md, items 1, 2 and 5, and patron-account.md, item 72a.
#[test]
fn the_account_shows_the_card_and_what_the_loans_would_have_cost() {
    let data = tempfile::tempdir().unwrap();
    library_with_people(data.path());
    let (server, address) = start(data.path());
    let patron = signed_in(address, "000001");
    let hidden = request(address, "GET", "/conta/cartao", &patron, "");
    assert!(hidden.starts_with("HTTP/1.0 404 "), "{hidden}");
    let account = request(address, "GET", "/conta", &patron, "");
    assert!(!account.contains("/conta/cartao"), "{account}");
    drop(server);

    choose(data.path(), ChoiceKey::VirtualCard, true);
    choose_value(
        data.path(),
        ChoiceKey::Savings,
        ChoiceValue::OptionSet(OptionSet::from_text("user,summary").unwrap()),
    );
    let lent = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    lent.execute_batch(
        "UPDATE items SET replacement_price_cents = 4550 WHERE barcode = 'VISIVEL-2';
         INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
         SELECT i.id, p.id, i.home_branch, '2026-12-01T10:00:00-03:00[America/Sao_Paulo]', '2099-12-31T23:59:00-03:00[America/Sao_Paulo]', 0
           FROM items i, patrons p
          WHERE i.barcode = 'VISIVEL-2' AND p.cardnumber = '000001';",
    )
    .unwrap();
    drop(lent);
    let (server, address) = start(data.path());
    let away = request(address, "GET", "/conta/cartao", "", "");
    assert_eq!(
        header(&away, "location"),
        Some("/conta/entrar?voltar=/conta/cartao")
    );
    let patron = signed_in(address, "000001");
    let card = request(address, "GET", "/conta/cartao", &patron, "");
    assert!(card.contains("<svg class=\"card-code\""), "{card}");
    assert!(card.contains("Code of the card number 000001"), "{card}");
    assert_eq!(header(&card, "cache-control"), Some("no-store"));
    for page in ["/conta", "/"] {
        let page = request(address, "GET", page, &patron, "");
        assert!(page.contains("would have cost"), "{page}");
        assert!(page.contains("45"), "{page}");
    }
    let account = request(address, "GET", "/conta", &patron, "");
    assert!(account.contains("href=\"/conta/cartao\""), "{account}");
    drop(server);

    // Six digits are no EAN-13: the number shows without a code.
    let ean = OptionName::declared("ean13").unwrap();
    choose_value(
        data.path(),
        ChoiceKey::VirtualCardCode,
        ChoiceValue::Option(ean),
    );
    let (_server, address) = start(data.path());
    let patron = signed_in(address, "000001");
    let card = request(address, "GET", "/conta/cartao", &patron, "");
    assert!(!card.contains("card-code"), "{card}");
    assert!(
        card.contains("Show the number at the desk") && card.contains("000001"),
        "{card}"
    );
}
