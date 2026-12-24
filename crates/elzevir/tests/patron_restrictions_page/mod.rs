// SPDX-License-Identifier: GPL-3.0-or-later
//! The page where the staff restrict a patron and lift what they placed, and the register of
//! types (docs/specs/circulation/suspension.md, items 14 to 24; evolution roadmap item
//! W2-11).

use std::net::SocketAddr;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};

use super::{
    CirculationCommand, RuleChange, RuleScopeKey, assert_status, csrf, late_return, library,
    patron_sign_in, request, sign_in, start, start_with_password, stock,
};
use crate::store_access::{open, submit};

const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";
const TYPES: &str = "/equipe/circulacao/restricoes";

fn get(address: SocketAddr, path: &str, who: &str) -> String {
    request(address, "GET", path, who, "")
}

fn post(address: SocketAddr, path: &str, who: &str, body: &str) -> String {
    request(address, "POST", path, &format!("{who}{FORM}"), body)
}

/// The number of the only restriction of the staff on the page.
fn placed(page: &str) -> String {
    page.split_once("<li id=\"restriction-")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned()
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one patron crosses the types, the restriction and its lifting"
)]
fn a_patron_is_restricted_with_a_type_a_reason_and_an_end_and_released_with_a_reason() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page_path = format!("{record}/restricoes");

    // The register of types, on its own page.
    let types = get(address, TYPES, &cir);
    assert_status(&types, 200);
    assert!(types.contains("There are no types yet."), "{types}");
    let token = csrf(&types).to_owned();
    let added = post(address, TYPES, &cir, &format!("csrf={token}&name=Conduta"));
    assert_status(&added, 200);
    assert!(
        added.contains("Restriction types saved.") && added.contains("1 type"),
        "{added}"
    );
    let twice = post(address, TYPES, &cir, &format!("csrf={token}&name=conduta"));
    assert_status(&twice, 422);
    assert!(
        twice.contains("Another restriction type has this name."),
        "{twice}"
    );

    // The record leads to the page, which starts empty and at the reason.
    let before = get(address, &record, &cir);
    assert!(
        before.contains(&format!("href=\"{page_path}\">Restrict this patron")),
        "{before}"
    );
    let empty = get(address, &page_path, &cir);
    assert_status(&empty, 200);
    assert!(
        empty.contains("No restriction holds today.")
            && empty.contains("Silva")
            && empty.contains("data-warn-unsaved>")
            && empty.contains("required autofocus></textarea>")
            && empty.contains(">Conduta</option>"),
        "{empty}"
    );

    // Refused without a reason: what was typed stays, and the form still warns before it is
    // lost.
    let place = format!("{page_path}/nova");
    let refused = post(
        address,
        &place,
        &cir,
        &format!("csrf={token}&kind=1&reason=+&until=2999-12-31&patron_text=Fale+conosco"),
    );
    assert_status(&refused, 422);
    assert!(
        refused.contains("Write the reason")
            && refused.contains("value=\"2999-12-31\"")
            && refused.contains(">Fale conosco</textarea>")
            && refused.contains("value=\"1\" selected")
            && refused.contains("data-warn-unsaved=\"typed\""),
        "{refused}"
    );
    let ended = post(
        address,
        &place,
        &cir,
        &format!("csrf={token}&reason=Danificou&until=2000-01-01"),
    );
    assert_status(&ended, 422);
    assert!(ended.contains("That day has already come"), "{ended}");
    for body in ["kind=x", "until=31/12/2999"] {
        let odd = post(
            address,
            &place,
            &cir,
            &format!("csrf={token}&reason=Danificou&{body}"),
        );
        assert_status(&odd, 400);
    }
    assert!(get(address, &page_path, &cir).contains("No restriction holds today."));

    // Placed: the page opens again at its address, so a reload sends nothing.
    let done = post(
        address,
        &place,
        &cir,
        &format!(
            "csrf={token}&kind=1&reason=Danificou+um+livro&until=2999-12-31&patron_text=Fale+conosco"
        ),
    );
    assert_status(&done, 303);
    assert!(
        done.contains(&format!("location: {page_path}?feito=restrita")),
        "{done}"
    );
    let listed = get(address, &format!("{page_path}?feito=restrita"), &cir);
    assert!(
        listed.contains("Patron restricted.")
            && listed.contains("Type: Conduta. Reason: Danificou um livro")
            && listed.contains("Placed by cir on "),
        "{listed}"
    );
    let number = placed(&listed);

    // The Situation says why, and leads to the restriction to lift it.
    let situation = get(address, &record, &cir);
    assert!(
        situation.contains("Restricted by the staff until ")
            && situation.contains("Type: Conduta. Reason: Danificou um livro")
            && situation.contains(&format!("href=\"{page_path}#restriction-{number}\">Lift")),
        "{situation}"
    );

    // Lifted only with a reason.
    let lift = format!("{page_path}/{number}/retirar");
    let silent = post(address, &lift, &cir, &format!("csrf={token}&reason="));
    assert_status(&silent, 422);
    assert!(silent.contains("Write the reason"), "{silent}");
    let answer = post(
        address,
        &lift,
        &cir,
        &format!("csrf={token}&reason=Pagou+o+livro"),
    );
    assert_status(&answer, 303);
    let after = get(address, &format!("{page_path}?feito=retirada"), &cir);
    assert!(
        after.contains("Restriction lifted.") && after.contains("No restriction holds today."),
        "{after}"
    );
    let again = post(
        address,
        &lift,
        &cir,
        &format!("csrf={token}&reason=Pagou+o+livro"),
    );
    assert_status(&again, 422);
    assert!(
        again.contains("That restriction is no longer there"),
        "{again}"
    );
    let history = get(address, &format!("{record}/historico"), &cir);
    assert!(
        history.contains("Danificou um livro") && history.contains("Pagou o livro"),
        "{history}"
    );
}

#[test]
fn the_desk_alone_reads_why_and_neither_restricts_nor_lifts() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "bal".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [Permission::StaffInterface, Permission::OperateDesk].into(),
        }),
    );
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let bal = sign_in(address, "bal");
    let lei = sign_in(address, "lei");
    let record = format!("/equipe/leitores/{ana}");
    let page_path = format!("{record}/restricoes");
    let token = csrf(&get(address, &page_path, &cir)).to_owned();
    // An end left empty holds until lifted.
    let done = post(
        address,
        &format!("{page_path}/nova"),
        &cir,
        &format!("csrf={token}&reason=Conduta+na+sala"),
    );
    assert_status(&done, 303);
    let number = placed(&get(address, &page_path, &cir));

    let page = get(address, &record, &bal);
    assert_status(&page, 200);
    assert!(
        page.contains("Reason: Conduta na sala") && page.contains("Placed by cir on "),
        "{page}"
    );
    assert!(!page.contains(&format!("href=\"{page_path}\"")), "{page}");
    // The page names the permission that is missing; a form made by hand changes nothing.
    let closed = get(address, &page_path, &format!("{bal}Accept: text/html\r\n"));
    assert_status(&closed, 403);
    assert!(closed.contains("Manage restrictions"), "{closed}");
    assert_status(&get(address, &page_path, &lei), 403);
    assert_status(&get(address, TYPES, &bal), 403);
    let own = csrf(&page).to_owned();
    for path in [
        format!("{page_path}/nova"),
        format!("{page_path}/{number}/retirar"),
        TYPES.to_owned(),
    ] {
        let forced = post(
            address,
            &path,
            &bal,
            &format!("csrf={own}&reason=Nada&name=Nada"),
        );
        assert_status(&forced, 403);
        let untrue = post(address, &path, &cir, "csrf=forged&reason=Nada&name=Nada");
        assert_status(&untrue, 403);
    }
    assert_eq!(placed(&get(address, &page_path, &cir)), number);
    // Nobody's record.
    assert_status(&get(address, "/equipe/leitores/9999/restricoes", &cir), 404);
    let unknown = post(
        address,
        "/equipe/leitores/9999/restricoes/nova",
        &cir,
        &format!("csrf={token}&reason=Nada"),
    );
    assert_status(&unknown, 404);
}

#[test]
fn a_late_return_explains_its_suspension_at_the_desk_and_to_the_patron() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("finedays".to_owned(), Some("300".to_owned()))],
        })),
    );
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "bal".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [Permission::StaffInterface, Permission::OperateDesk].into(),
        }),
    );
    store.shutdown().unwrap();
    // Due on 9 November and back on the 19th: ten days late, 300 days each.
    late_return(data.path(), ana);
    let (_server, address) = start_with_password(data.path(), ana);
    let calculation = ": 10 days late, 300 days of suspension for each.";
    let returned = "Since 2026-11-19. An item due on 2026-11-09 came back on 2026-11-19, \
                    10 days late.";
    let rule = "The circulation rule “Suspension in days”, 300, set for any · any · any, \
                decided it.";

    // Who may not lift it reads why too, in the Situation.
    let record = format!("/equipe/leitores/{ana}");
    for who in ["cir", "bal"] {
        let page = get(address, &record, &sign_in(address, who));
        assert_status(&page, 200);
        assert!(page.contains(returned) && page.contains(rule), "{page}");
    }
    let page = get(
        address,
        &format!("{record}/restricoes"),
        &sign_in(address, "cir"),
    );
    for part in [calculation, returned, rule] {
        assert!(page.contains(part), "{part}: {page}");
    }

    let own = get(address, "/conta", &patron_sign_in(address));
    assert!(
        own.contains("Your borrowing is suspended until ")
            && own.contains(
                "Since 2026-11-19. You returned on 2026-11-19 an item due on 2026-11-09, 10 \
                 days late. Each day late suspends for 300 days."
            ),
        "{own}"
    );
    // The patron reads no name of a rule, and no title of what came back late.
    assert!(!own.contains("Suspension in days"), "{own}");
}
