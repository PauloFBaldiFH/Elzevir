// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's privacy policy and the patron's answer, on the OPAC and through the API
//! (docs/specs/opac/privacy-policy-consent.md; evolution item W2-26).

use elzevir_app::circulation_settings::OptionName;

use super::*;

const PAGE: &str = "/conta/politica";
const POLICY: &str = "https://example.org/privacy";
const REMINDER: &str = "You have not accepted the library&#39;s privacy policy yet.";
const LOANS: &str = "/api/v1/patron/loans";

/// Ana's library, which asks as `choice` says and has the address of its policy when
/// `addressed`, and the running server.
fn asking(data: &Path, choice: &'static str, addressed: bool) -> (Server, SocketAddr) {
    let ana = prepared(data, choice, addressed);
    start_with_password(data, ana)
}

/// [`asking`] before its server starts.
fn prepared(data: &Path, choice: &'static str, addressed: bool) -> i64 {
    let ana = library(data);
    let store = open(data);
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha {
            values: vec![(
                Choice(ChoiceKey::PolicyConsent),
                ChoiceValue::Option(OptionName(choice)),
            )],
        }),
    );
    store.shutdown().unwrap();
    if addressed {
        let config = data.join("elzevir.toml");
        let before = std::fs::read_to_string(&config).unwrap_or_default();
        let text = format!("{before}\n[privacy]\npolicy_url = \"{POLICY}\"\n");
        std::fs::write(config, text).unwrap();
    }
    ana
}

fn get(address: SocketAddr, who: &str, path: &str) -> String {
    request(address, "GET", path, who, "")
}

/// Sends the form of the page with `answer`, or without one when it is empty.
fn answer(address: SocketAddr, who: &str, answer: &str) -> String {
    let page = get(address, who, PAGE);
    assert_status(&page, 200);
    let headers = format!("{who}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!("csrf={}&resposta={answer}", csrf(&page));
    request(address, "POST", PAGE, &headers, &body)
}

fn leads_to(response: &str, path: &str) -> bool {
    response.starts_with("HTTP/1.0 303 ") && response.contains(&format!("location: {path}\r\n"))
}

/// Items 3 and 4: a library that does not ask, and one that asks without an address.
#[test]
fn nobody_is_asked_without_the_choice_or_without_an_address() {
    for (choice, addressed) in [("not_asked", true), ("Enforced", false)] {
        let data = tempfile::tempdir().unwrap();
        let (_server, address) = asking(data.path(), choice, addressed);
        let ana = patron_sign_in(address);
        let account = get(address, &ana, ACCOUNT);
        assert_status(&account, 200);
        assert!(!account.contains(PAGE), "{account}");
        assert!(leads_to(&get(address, &ana, PAGE), ACCOUNT));
        let token = api_token(address);
        assert_eq!(api(address, "GET", LOANS, LOANS, Some(&token), "").0, 200);
    }
}

/// Items 4 and 5: asked, the patron reads one line and uses everything.
#[test]
fn a_patron_who_is_only_asked_goes_on() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = asking(data.path(), "Permissive", true);
    let ana = patron_sign_in(address);
    let account = get(address, &ana, ACCOUNT);
    assert_status(&account, 200);
    assert!(
        account.contains(REMINDER) && account.contains(&format!("href=\"{PAGE}\"")),
        "{account}"
    );
    let privacy = get(address, &ana, "/conta/privacidade");
    assert!(privacy.contains(&format!("href=\"{PAGE}\"")), "{privacy}");

    let page = get(address, &ana, PAGE);
    assert_status(&page, 200);
    assert!(
        page.to_lowercase().contains("cache-control: no-store")
            && page.contains(&format!("href=\"{POLICY}\""))
            && page.contains("value=\"sim\" required> ")
            && page.contains("value=\"nao\" required> "),
        "{page}"
    );
    let nothing = answer(address, &ana, "");
    assert_status(&nothing, 422);
    assert!(
        nothing.contains("Choose one of the two answers.") && nothing.contains("role=\"alert\""),
        "{nothing}"
    );
    let forged = format!("{ana}Content-Type: application/x-www-form-urlencoded\r\n");
    let forged = request(address, "POST", PAGE, &forged, "csrf=forged&resposta=sim");
    assert_status(&forged, 403);

    // A refusal keeps the session, and the line stays.
    let refused = follow(address, &ana, &answer(address, &ana, "nao"));
    assert!(
        refused.contains("Your answer about the privacy policy was saved.")
            && refused.contains(REMINDER),
        "{refused}"
    );
    let accepted = follow(address, &ana, &answer(address, &ana, "sim"));
    assert!(!accepted.contains(REMINDER), "{accepted}");
    assert!(get(address, &ana, PAGE).contains("You accepted on "));

    // Item 11: the staff read both answers in the History.
    let cir = sign_in(address, "cir");
    let history = get(address, &cir, "/equipe/leitores/1/historico");
    assert!(
        history.contains("Privacy policy accepted by the patron")
            && history.contains("Privacy policy not accepted by the patron"),
        "{history}"
    );
}

/// Items 6 and 7: the account is closed until the patron accepts, except what is theirs by
/// right, and a refusal ends the session.
#[test]
fn a_required_policy_closes_the_account_until_accepted() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = asking(data.path(), "Enforced", true);
    let token = api_token(address);
    let me = Some(token.as_str());
    let ana = patron_sign_in(address);
    for closed in [ACCOUNT, "/conta/listas"] {
        assert!(leads_to(&get(address, &ana, closed), PAGE), "{closed}");
    }
    // Whoever has to choose another password does it before answering.
    assert_status(&get(address, &ana, "/conta/senha/trocar"), 200);
    let page = get(address, &ana, PAGE);
    assert!(page.contains("you are signed out"), "{page}");
    assert_status(&get(address, &ana, "/conta/privacidade"), 200);
    let (status, _, body) = api(address, "GET", LOANS, LOANS, me, "");
    assert_eq!(status, 403);
    assert_eq!(body.get("error"), Some(&"policy_not_accepted".into()));
    let own = "/api/v1/patron/account";
    assert_eq!(api(address, "GET", own, own, me, "").0, 200);

    let out = answer(address, &ana, "nao");
    assert_status(&out, 303);
    assert!(leads_to(&get(address, &ana, PAGE), "/conta/entrar"));

    let ana = patron_sign_in(address);
    assert!(get(address, &ana, PAGE).contains("that you do not accept."));
    let account = follow(address, &ana, &answer(address, &ana, "sim"));
    assert_status(&account, 200);
    assert_eq!(api(address, "GET", LOANS, LOANS, me, "").0, 200);
}

/// Items 14, 15 and 17: the page says what a refusal leads to, and the run of a server that
/// starts after the days are over closes the account, which the patron still reads.
#[test]
fn the_page_tells_the_days_and_the_run_closes_the_account() {
    let data = tempfile::tempdir().unwrap();
    let ana = prepared(data.path(), "Permissive", true);
    let database = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    database
        .execute(
            "UPDATE circulation_settings SET unsubscribe_reflection_days = 5",
            [],
        )
        .unwrap();
    let before = "If you do not accept and do not change your answer within 5 days, the library \
                  closes your account";
    {
        let (_server, address) = start_with_password(data.path(), ana);
        let session = patron_sign_in(address);
        let page = get(address, &session, PAGE);
        assert!(page.contains(before), "{page}");
        assert_status(&answer(address, &session, "nao"), 303);
        let page = get(address, &session, PAGE);
        assert!(
            page.contains("You can change your answer until ") && !page.contains(before),
            "{page}"
        );
    }
    database
        .execute("UPDATE patron_policy_answers SET answered_at = 0", [])
        .unwrap();
    let (_server, address) = start(data.path());
    let session = patron_sign_in(address);
    let closed = "The library closed your account because you did not accept the policy";
    let limit = Instant::now() + Duration::from_secs(30);
    let mut page = get(address, &session, PAGE);
    while !page.contains(closed) {
        assert!(Instant::now() < limit, "{page}");
        std::thread::sleep(Duration::from_millis(100));
        page = get(address, &session, PAGE);
    }
    let cir = sign_in(address, "cir");
    let history = get(address, &cir, "/equipe/leitores/1/historico");
    assert!(
        history.contains("Account closed, since the days to change their mind were over"),
        "{history}"
    );
}
