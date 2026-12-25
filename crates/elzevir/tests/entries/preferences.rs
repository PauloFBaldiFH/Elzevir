// SPDX-License-Identifier: GPL-3.0-or-later
//! Each account's interface preferences (docs/specs/interface/account-preferences.md;
//! evolution roadmap item W4-08): the first screen, the lines of tables, the opening view,
//! and what the page refuses.

use std::net::SocketAddr;

use elzevir_app::staff::StaffDirectory;
use elzevir_app::staff_preferences::{Preferences, PreferencesSaved, StaffPreferences};

use super::super::{csrf, session_cookie};
use super::{open, request, sign_in, start, status, with_accounts};

const PAGE: &str = "/equipe/preferencias";
const DESK: &str = "/equipe/circulacao/devolucao";

/// The value of the hidden field with the form's revision.
fn revision(page: &str) -> &str {
    page.split_once(r#"name="revisao" value=""#)
        .and_then(|(_, rest)| rest.split_once('"'))
        .map_or("", |(revision, _)| revision)
}

fn submit(address: SocketAddr, cookie: &str, body: &str) -> String {
    let headers = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    request(address, "POST", PAGE, &headers, body)
}

/// Sends the page's form with `fields`.
fn save(address: SocketAddr, cookie: &str, fields: &str) -> String {
    let page = request(address, "GET", PAGE, cookie, "");
    let body = format!("csrf={}&revisao={}&{fields}", csrf(&page), revision(&page));
    submit(address, cookie, &body)
}

/// Signs in and gives the whole answer, which says where the account goes.
fn signing_in(address: SocketAddr, login: &str) -> String {
    let page = request(address, "GET", "/equipe/login", "", "");
    let headers = format!(
        "Cookie: {}\r\nContent-Type: application/x-www-form-urlencoded\r\n",
        session_cookie(&page, "elzevir_login_csrf")
    );
    let body = format!(
        "login={login}&password=synthetic-password&csrf={}",
        csrf(&page)
    );
    request(address, "POST", "/equipe/login", &headers, &body)
}

fn goes_to(answer: &str) -> &str {
    answer
        .lines()
        .find_map(|line| line.strip_prefix("location: "))
        .unwrap_or_default()
}

/// The view the catalog opens in.
fn catalog_view(address: SocketAddr, cookie: &str) -> &'static str {
    let page = request(address, "GET", "/equipe/acervo", cookie, "");
    if page.contains(r#"data-zoom="full""#) {
        "full"
    } else {
        assert!(page.contains(r#"data-zoom="compact""#), "{page}");
        "compact"
    }
}

#[test]
fn preferences_follow_the_account_and_touch_no_other() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    let (here, there) = (sign_in(address, "adm"), sign_in(address, "adm"));
    let new = sign_in(address, "new");
    let home = request(address, "GET", "/equipe", &here, "");
    assert!(home.contains(r#"<html lang="en">"#), "{home}");
    assert!(
        home.contains(r#"<a href="/equipe/preferencias">My preferences</a>"#),
        "{home}"
    );
    assert_eq!(catalog_view(address, &here), "compact");

    let fields = format!("tela={DESK}&linhas=compact&vista=full");
    let saved = save(address, &here, &fields);
    assert_eq!(status(&saved), "303", "{saved}");
    // The browser forgets the views it kept, so the new preference shows at once.
    for screen in ["patron", "patrons", "catalog"] {
        let forgotten = format!("elzevir_zoom_{screen}=; Path=/equipe; SameSite=Lax; Max-Age=0");
        assert!(saved.contains(&forgotten), "{saved}");
    }
    // The session open on another computer follows, and another account does not.
    for (cookie, root, view) in [
        (&here, r#"<html data-density="compact" lang="en">"#, "full"),
        (&there, r#"<html data-density="compact" lang="en">"#, "full"),
        (&new, r#"<html lang="en">"#, "compact"),
    ] {
        let home = request(address, "GET", "/equipe", cookie, "");
        assert!(home.contains(root), "{home}");
        assert_eq!(catalog_view(address, cookie), view);
    }
    // What `Alt+Z` chose last on a screen still wins there.
    let toggled = here.replace("Cookie: ", "Cookie: elzevir_zoom_catalog=compact; ");
    assert_eq!(catalog_view(address, &toggled), "compact");

    let answer = signing_in(address, "adm");
    assert_eq!(goes_to(&answer), DESK, "{answer}");
    assert!(answer.contains("elzevir_zoom_catalog=; "), "{answer}");
    let answer = signing_in(address, "new");
    assert_eq!(goes_to(&answer), "/equipe", "{answer}");
    assert!(!answer.contains("elzevir_zoom_"), "{answer}");
    // The home stays the home for who chose another first screen.
    let home = request(address, "GET", "/equipe", &here, "");
    assert_eq!(status(&home), "200", "{home}");
    assert!(!home.contains("home-instead"), "{home}");

    let page = request(address, "GET", "/equipe/preferencias?salvo=1", &there, "");
    assert!(page.contains("Your preferences were saved."), "{page}");
    assert!(
        page.contains(&format!(r#"<option value="{DESK}" selected>"#))
            && page.contains(r#"<option value="compact" selected>Compact: "#)
            && page.contains(r#"<option value="full" selected>"#),
        "{page}"
    );
    let answer = save(address, &there, "tela=/equipe/acervo&padrao=1");
    assert_eq!(status(&answer), "303", "{answer}");
    let home = request(address, "GET", "/equipe", &here, "");
    assert!(home.contains(r#"<html lang="en">"#), "{home}");
    assert_eq!(goes_to(&signing_in(address, "adm")), "/equipe");
    drop(server);
}

/// The choice gives no access: the home opens and says what is missing, and the choice
/// stays through a saving of the rest (items 8 and 9).
#[test]
fn a_first_screen_the_account_lost_gives_way_to_the_home() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let store = open(data.path());
    for (login, first) in [("new", DESK), ("cat", "/equipe/gone")] {
        let staff = store.by_login(login).unwrap().unwrap().id;
        store
            .save_preferences(PreferencesSaved {
                staff,
                replaces: 0,
                preferences: Preferences {
                    first_screen: Some(first.to_owned()),
                    ..Preferences::default()
                },
            })
            .unwrap();
    }
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    for (login, said) in [
        (
            "new",
            "Your first screen is “Return”, and your account no longer has the permission",
        ),
        ("cat", "The first screen you had chosen no longer exists"),
    ] {
        let answer = signing_in(address, login);
        assert_eq!(goes_to(&answer), "/equipe?inicial=1", "{answer}");
        let cookie = sign_in(address, login);
        let home = request(address, "GET", "/equipe?inicial=1", &cookie, "");
        assert!(home.contains(said), "{home}");
        // Said once, at the sign-in, and not at each opening of the home.
        let home = request(address, "GET", "/equipe", &cookie, "");
        assert!(!home.contains("home-instead"), "{home}");
    }
    let new = sign_in(address, "new");
    assert_eq!(status(&request(address, "GET", DESK, &new, "")), "403");
    let page = request(address, "GET", PAGE, &new, "");
    assert!(
        page.contains("Return (your account may not open it now)"),
        "{page}"
    );
    let answer = save(address, &new, &format!("tela={DESK}&linhas=roomy&vista="));
    assert_eq!(status(&answer), "303", "{answer}");
    assert_eq!(
        goes_to(&signing_in(address, "new")),
        "/equipe?inicial=1",
        "the stored choice stays"
    );
    // The address alone says nothing to who chose no first screen.
    let adm = sign_in(address, "adm");
    let home = request(address, "GET", "/equipe?inicial=1", &adm, "");
    assert!(!home.contains("home-instead"), "{home}");
    drop(server);
}

#[test]
fn a_form_that_cannot_hold_is_refused_and_keeps_what_was_chosen() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    let new = sign_in(address, "new");
    for (first, name) in [(DESK, "Return"), ("/equipe/nada", "/equipe/nada")] {
        let answer = save(
            address,
            &new,
            &format!("tela={first}&linhas=roomy&vista=full"),
        );
        assert_eq!(status(&answer), "422", "{answer}");
        assert!(
            answer.contains(&format!("“{name}” cannot be the first screen")),
            "{answer}"
        );
        assert!(
            answer.contains(r#"<option value="roomy" selected>"#)
                && answer.contains(r#"<option value="full" selected>"#),
            "{answer}"
        );
    }
    for (fields, code) in [("linhas=huge", "400"), ("vista=roomy", "400")] {
        assert_eq!(status(&save(address, &new, fields)), code, "{fields}");
    }
    assert_eq!(status(&submit(address, &new, "csrf=x&revisao=0")), "403");

    // Two windows: the later one is told, and saving again is a choice.
    let page = request(address, "GET", PAGE, &new, "");
    assert_eq!(revision(&page), "0", "nothing was saved: {page}");
    let send = |revision: &str, lines: &str| {
        let token = csrf(&page);
        submit(
            address,
            &new,
            &format!("csrf={token}&revisao={revision}&linhas={lines}"),
        )
    };
    assert_eq!(status(&send("0", "compact")), "303");
    let late = send("0", "roomy");
    assert_eq!(status(&late), "409", "{late}");
    assert!(
        late.contains("another window or on another computer"),
        "{late}"
    );
    assert!(
        late.contains(r#"<option value="roomy" selected>"#),
        "{late}"
    );
    assert_eq!(revision(&late), "1");
    assert_eq!(status(&send("1", "roomy")), "303");
    drop(server);
}

/// The routes the page offers as a first screen: every screen with an address of its own
/// that the account may open.
fn screens(page: &str) -> Vec<&str> {
    let list = page.split_once("name=\"tela\"").unwrap().1;
    let list = list.split_once("</select>").unwrap().0;
    list.split("<option value=\"")
        .skip(2)
        .filter_map(|rest| rest.split('"').next())
        .collect()
}

/// Each account reads the staff interface in its own language, whoever asked before it, and
/// what goes to a patron stays in the library's (items 27 to 30).
#[test]
fn each_account_reads_its_own_language() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    let (adm, new) = (sign_in(address, "adm"), sign_in(address, "new"));
    assert_eq!(status(&save(address, &adm, "lingua=xx")), "400");
    let saved = save(address, &adm, "lingua=pt-BR&som=every");
    assert_eq!(status(&saved), "303", "{saved}");

    let page = request(address, "GET", PAGE, &adm, "");
    assert!(page.contains("<h1>Minhas preferências</h1>"), "{page}");
    let sounds = r#"<script type="module" src="/static/elzevir-sound.js"></script></head>"#;
    let home = request(address, "GET", "/equipe", &adm, "");
    let root = r#"<html data-sound="every" lang="pt-BR">"#;
    assert!(home.contains(root) && home.contains(sounds), "{home}");
    let screens = screens(&page);
    assert!(screens.len() > 60, "{screens:?}");
    let other = request(address, "GET", PAGE, &new, "");
    assert!(other.contains("<h1>My preferences</h1>"), "{other}");
    // One account after the other, on every screen, in the same server.
    let again = sign_in(address, "adm");
    for screen in screens {
        for (session, language) in [(&adm, "pt-BR"), (&new, "en"), (&again, "pt-BR")] {
            let read = request(address, "GET", screen, session, "");
            let lang = format!(" lang=\"{language}\">");
            let root = read.split_once("<html").map_or("", |(_, rest)| rest);
            let root = root.split_inclusive('>').next().unwrap_or_default();
            // A list that opens elsewhere, and a screen without a page for this library.
            assert!(root.is_empty() || root.ends_with(&lang), "{screen}: {root}");
            let answered = matches!(status(&read), "200" | "303" | "403" | "404");
            assert!(answered, "{screen}: {read}");
        }
    }

    // Whoever is not signed in reads the library's, and so does the paper of a patron.
    let entrance = request(address, "GET", "/equipe/login", "", "");
    assert!(entrance.contains(r#"<html lang="en">"#), "{entrance}");
    let slip = request(address, "GET", "/equipe/leitores/1/recibo", &adm, "");
    assert_eq!(status(&slip), "200", "{slip}");
    assert!(slip.contains("Checkout slip"), "{slip}");
    drop(server);

    // Kept after a restart, and back to the library's.
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let home = request(address, "GET", "/equipe", &adm, "");
    assert!(home.contains(root), "{home}");
    assert_eq!(status(&save(address, &adm, "padrao=1")), "303");
    let home = request(address, "GET", "/equipe", &adm, "");
    assert!(home.contains(r#"<html lang="en">"#), "{home}");
    assert!(!home.contains("elzevir-sound.js"), "{home}");
    drop(server);
}

/// Saves the first choice of the library about its staff interface.
pub(super) fn choose(address: SocketAddr, cookie: &str, choice: &str, value: &str) {
    const CHOICES: &str = "/equipe/admin/escolhas";
    let page = request(address, "GET", CHOICES, cookie, "");
    let headers = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    let token = csrf(&page);
    let body = format!("csrf={token}&row_version=1&choice={choice}&action=save&value={value}");
    let chose = request(address, "POST", CHOICES, &headers, &body);
    assert_eq!(status(&chose), "303", "{chose}");
}

/// The library's choice of sounds holds for the accounts that chose nothing, from their next
/// page on, and what an account chose wins, silence included (item 31).
#[test]
fn the_library_chooses_the_sounds_its_accounts_start_with() {
    const NO_SOUND: &str = "As the library chose (no sound)";
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    let (adm, new) = (sign_in(address, "adm"), sign_in(address, "new"));
    let hears = |account: &str| {
        let home = request(address, "GET", "/equipe", account, "");
        let script = home.contains("elzevir-sound.js");
        assert_eq!(script, home.contains("<html data-sound="), "{home}");
        script
    };
    let page = request(address, "GET", PAGE, &new, "");
    assert!(page.contains(NO_SOUND), "{page}");
    assert!(!hears(&adm) && !hears(&new));

    choose(address, &adm, "staff.interface.desk_sounds", "yes");
    assert!(hears(&adm) && hears(&new));
    let page = request(address, "GET", PAGE, &new, "");
    assert!(
        page.contains("As the library chose (with sounds)"),
        "{page}"
    );

    assert_eq!(status(&save(address, &new, "som=silence")), "303");
    assert!(hears(&adm) && !hears(&new));
    let page = request(address, "GET", PAGE, &new, "");
    let silence = r#"<option value="silence" selected>No sound</option>"#;
    assert!(page.contains(silence), "{page}");
    drop(server);

    // Both choices are kept after a restart.
    let (server, address) = start(data.path());
    let (adm, new) = (sign_in(address, "adm"), sign_in(address, "new"));
    let after = |account: &str| {
        request(address, "GET", "/equipe", account, "").contains("elzevir-sound.js")
    };
    assert!(after(&adm) && !after(&new));
    drop(server);
}

/// The weeks of the calendar start where the account chose, or else the library, and each
/// weekday keeps the number its forms send (item 31).
#[test]
fn the_calendar_starts_its_weeks_where_the_account_reads_them() {
    /// The first heading of the grid, then the first weekday of the list and of the hours.
    fn starts(page: &str) -> [&str; 3] {
        [
            "<th scope=\"col\">",
            "<select name=\"weekday\">",
            "name=\"opens_",
        ]
        .map(|mark| {
            let rest = page.split_once(mark).unwrap().1;
            let rest = rest.strip_prefix("<option value=\"").unwrap_or(rest);
            rest.split(['<', '"']).next().unwrap()
        })
    }
    const CALENDAR: &str = "/equipe/admin/calendario";
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let calendar = || request(address, "GET", CALENDAR, &adm, "");
    assert_eq!(starts(&calendar()), ["Sunday", "0", "0"]);

    choose(address, &adm, "staff.interface.first_weekday", "1");
    assert_eq!(starts(&calendar()), ["Monday", "1", "1"]);
    let page = request(address, "GET", PAGE, &adm, "");
    assert!(page.contains("As the library chose (Monday)"), "{page}");

    assert_eq!(status(&save(address, &adm, "semana=7")), "400");
    assert_eq!(status(&save(address, &adm, "semana=6")), "303");
    assert_eq!(starts(&calendar()), ["Saturday", "6", "6"]);
    drop(server);
}

/// Works at `branch` from now on.
fn work_at(address: SocketAddr, cookie: &str, branch: u8) {
    let headers = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    let page = request(address, "GET", "/equipe", cookie, "");
    let body = format!("csrf={}&unidade={branch}&volta=/equipe", csrf(&page));
    let moved = request(address, "POST", "/equipe/unidade", &headers, &body);
    assert_eq!(status(&moved), "303", "{moved}");
}

/// The catalog narrows the Items to the branch of the session, by the library's choice or the
/// account's, leaves no title out, and shows the Item of a barcode that was read
/// (listing.md, item 23b).
#[test]
fn the_catalog_shows_the_items_of_ones_own_branch_and_counts_the_others() {
    const CATALOG: &str = "/equipe/acervo";
    const ONLY_MINE: &str = "Show only the items of my branch";
    const EVERY: &str = "Show the items of every branch";
    const ELSEWHERE: &str = "+1 in another branch";
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    let (adm, new) = (sign_in(address, "adm"), sign_in(address, "new"));
    let there = sign_in(address, "adm");
    // The one Item, 0001, is of branch 2.
    work_at(address, &adm, 1);
    work_at(address, &there, 2);
    work_at(address, &new, 1);
    let seen = |account: &str, asked: &str| {
        let page = request(address, "GET", &format!("{CATALOG}{asked}"), account, "");
        assert_eq!(status(&page), "200", "{page}");
        assert!(page.contains("Dom Casmurro"), "{asked}: {page}");
        let none = page.contains("None in your branch");
        assert_eq!(none, page.contains(ELSEWHERE), "{asked}: {page}");
        assert_eq!(none, !page.contains("#0001"), "{asked}: {page}");
        assert!(!page.contains("No copies"), "{asked}: {page}");
        !none
    };
    assert!(seen(&adm, "") && seen(&new, "?q=casmurro"));

    let switch = |account: &str, csrf: &str, fields: &str| {
        let headers = format!("{account}Content-Type: application/x-www-form-urlencoded\r\n");
        let to = "/equipe/preferencias/exemplares";
        request(
            address,
            "POST",
            to,
            &headers,
            &format!("csrf={csrf}&{fields}"),
        )
    };
    let page = request(address, "GET", "/equipe/acervo?q=casmurro", &adm, "");
    assert!(page.contains(ONLY_MINE) && !page.contains(EVERY), "{page}");
    assert!(
        page.contains(r#"name="volta" value="/equipe/acervo?q=casmurro""#),
        "{page}"
    );
    let token = csrf(&page).to_owned();
    assert_eq!(status(&switch(&adm, "x", "exemplares=meus")), "403");
    assert_eq!(status(&switch(&adm, &token, "exemplares=outros")), "400");
    let kept = switch(
        &adm,
        &token,
        "exemplares=meus&volta=/equipe/acervo?q%3Dcasmurro",
    );
    assert_eq!(status(&kept), "303", "{kept}");
    assert!(
        kept.contains("/equipe/acervo?q=casmurro#own-items"),
        "{kept}"
    );
    let away = switch(
        &adm,
        &token,
        "exemplares=meus&volta=https://elsewhere.example/",
    );
    assert!(!away.contains("elsewhere.example"), "{away}");

    // The listing, a search and the rows that come with the scroll; the other session of the
    // account sees its own branch, and the other account sees everything.
    assert!(!seen(&adm, "") && !seen(&adm, "?q=casmurro") && !seen(&adm, "?q=casmurro&from=0"));
    assert!(seen(&there, "") && seen(&new, ""));
    // A barcode that was read shows its Item, whatever its branch.
    assert!(seen(&adm, "?q=0001"));
    assert!(request(address, "GET", CATALOG, &adm, "").contains(EVERY));

    // The library's choice holds for who chose nothing, and the switch wins over it.
    choose(address, &adm, "staff.interface.own_branch_items", "yes");
    assert!(!seen(&new, ""));
    let page = request(address, "GET", PAGE, &new, "");
    assert!(
        page.contains("As the library chose (only of your branch)"),
        "{page}"
    );
    assert_eq!(
        status(&save(address, &new, "exemplares=todos&linhas=compact")),
        "303"
    );
    assert!(seen(&new, "") && !seen(&adm, ""));
    let page = request(address, "GET", CATALOG, &new, "");
    let kept = switch(&new, csrf(&page), "exemplares=meus");
    assert_eq!(status(&kept), "303", "{kept}");
    // The switch leaves the account's other preferences as they were.
    let page = request(address, "GET", PAGE, &new, "");
    assert!(
        page.contains(r#"<option value="compact" selected>"#),
        "{page}"
    );
    assert!(page.contains(r#"<option value="meus" selected>"#), "{page}");
    assert_eq!(status(&save(address, &new, "exemplares=outros")), "400");
    drop(server);
}
