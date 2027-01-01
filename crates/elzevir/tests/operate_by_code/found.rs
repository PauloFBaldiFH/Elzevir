// SPDX-License-Identifier: GPL-3.0-or-later
//! What a check-in finds, said in one line that ends with the next step
//! (docs/specs/circulation/check-in.md, items 28 to 32; evolution roadmap item W2-15), with
//! one Item for each situation.

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::item_status::{ItemStatusChange, StatusKind};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::catalog::ItemId;
use elzevir_domain::circulation_rules::RuleScopeKey;

use super::super::store_access::{open, submit};
use super::super::{assert_status, csrf, library, request, sign_in, start, stock};
use super::strip::{body, one_line, reading};

/// Items by number, all of the central branch unless said otherwise. 10: lent and on time.
/// 11: overdue. 12: of the annex. 13: lost and charged while lent. 14: another patron holds
/// it. 15: damaged. 16: withdrawn. 17: not lent. 18: overdue, lost and held at once.
/// 19: waiting on the hold shelf. 20: held, for an account that sets nothing aside.
/// 21: waiting on the hold shelf for a patron who asked to cancel.
fn seed(data: &Path, ana: i64) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(&format!(
        "WITH RECURSIVE seq(n) AS (VALUES(10) UNION ALL SELECT n+1 FROM seq WHERE n<21)
         INSERT INTO items(id,barcode,instance_id,home_branch,holding_branch,policy_id,
                           replacement_price_cents,damaged,withdrawn)
         SELECT n, 'C'||n, instance_id, CASE WHEN n=12 THEN 2 ELSE 1 END, 1, policy_id, 4000,
                n=15, n=16
         FROM seq, items WHERE id=1;
         INSERT INTO loans(id,item_id,patron_id,branch_id,issued_at,due,on_site)
         SELECT id, id, {ana}, 1, '2026-03-02T10:00:00-03:00[America/Sao_Paulo]',
                CASE WHEN id IN (11,18) THEN '2026-03-09T23:59:00-03:00[America/Sao_Paulo]'
                     ELSE '2126-03-09T23:59:00-03:00[America/Sao_Paulo]' END, 0
         FROM items WHERE id BETWEEN 10 AND 18 AND id <> 17;
         INSERT INTO patrons (cardnumber, surname, branch_id, category_id, enrolled, expires)
         SELECT '000456', 'Souza', branch_id, category_id, enrolled, expires FROM patrons WHERE id={ana};
         INSERT INTO holds(patron_id,instance_id,item_id,item_level,pickup_id,priority,
                           placed_on,created_at,found,waiting_since)
         SELECT (SELECT id FROM patrons WHERE surname='Souza'), instance_id, id, 1, 1,
                CASE WHEN id IN (19,21) THEN 0 ELSE 1 END, '2026-03-03',
                '2026-03-03T10:00:00-03:00[America/Sao_Paulo]',
                CASE WHEN id IN (19,21) THEN 'W' END, CASE WHEN id IN (19,21) THEN '2026-03-04' END
         FROM items WHERE id IN (14,18,19,20,21);
         INSERT INTO hold_cancellation_requests(hold_id, requested_at)
         SELECT id, '2026-03-05T10:00:00-03:00[America/Sao_Paulo]' FROM holds WHERE item_id=21;"
    ))
    .unwrap();
    drop(db);
    let store = open(data);
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: [("fine", "0.01"), ("chargeperiod", "1"), ("finedays", "1")]
                .iter()
                .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
                .collect(),
        })),
    );
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetItemStatus(ItemStatusChange {
            desk: None,
            item: ItemId(13),
            kind: StatusKind::Lost,
            from: 0,
            to: 1,
            at: "2026-03-06T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
            price: None,
        })),
    );
    // Operates the desk and nothing more: the back office sets Items aside.
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "so".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [Permission::StaffInterface, Permission::OperateDesk].into(),
        }),
    );
    store.shutdown().unwrap();
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "UPDATE items SET lost = 1 WHERE id = 18;
             UPDATE circulation_settings SET tell_debt_at_checkin = 1;",
        )
        .unwrap();
}

/// Signs in, moves the session to the central branch and gives the session and its token.
fn at_central(address: SocketAddr, login: &str) -> (String, String) {
    let session = sign_in(address, login);
    let bar = request(address, "GET", "/equipe/barra?escopo=", &session, "");
    let token = csrf(&bar).to_owned();
    let moved = request(
        address,
        "POST",
        "/equipe/unidade",
        &format!("{session}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={token}&unidade=1&volta=/equipe"),
    );
    assert_status(&moved, 303);
    (session, token)
}

/// The step that ends the line.
fn next(line: &str) -> &str {
    line.split_once("Next step:</span> <strong>")
        .and_then(|(_, rest)| rest.split_once("</strong>"))
        .map_or("", |(step, _)| step)
}

const SHELF: &str = "Put it back on the shelf at Biblioteca Central.";
const HOLD: &str = "It fills a hold to pick up at Biblioteca Central.";

/// The code, whether it was done, what the line says, and the step that ends it.
const CASES: [(&str, bool, &[&str], &str); 12] = [
    ("C10", true, &["Returned: C10."], SHELF),
    (
        "C11",
        true,
        &[
            "Returned: C11.",
            "It was overdue.",
            "Overdue fine: ",
            "suspended until",
            // check-in.md, item 33, with no name (item 31).
            "The patron who returned it owes ",
        ],
        SHELF,
    ),
    ("C12", true, &["Returned: C12."], "Send it to Anexo."),
    (
        "C13",
        true,
        &[
            "it is found now.",
            "The replacement charge was refunded: 40.00.",
        ],
        SHELF,
    ),
    (
        "C14",
        true,
        &["Returned: C14.", HOLD],
        "Set it aside for the hold.",
    ),
    (
        "C15",
        true,
        &["Returned: C15."],
        "Look at it before it goes back on the shelf; its status is “Damaged”.",
    ),
    (
        "C16",
        false,
        &[
            "This item is withdrawn, and the library chose to refuse its return. Next: set it aside, or take the withdrawn status off the item.",
        ],
        "Keep it at the desk; if it goes back to the collection, change its status first.",
    ),
    ("C17", true, &["C17 was not on loan."], SHELF),
    (
        "C18",
        true,
        &[
            "Returned: C18.",
            "It was overdue.",
            "it is found now.",
            HOLD,
        ],
        "Set it aside for the hold.",
    ),
    (
        "C19",
        true,
        &["It is already waiting here for its hold."],
        "Put it on the hold shelf.",
    ),
    (
        "C21",
        true,
        &["The hold that waited for this Item was cancelled, as its patron had asked."],
        SHELF,
    ),
    (
        "C99",
        false,
        &["No item has this barcode."],
        "Read it again. If the code is right, the item is not in the catalog yet.",
    ),
];

#[test]
fn no_open_day_warns_at_the_desk_and_the_return_still_stands() {
    use elzevir_app::calendar::{CalendarAction, CalendarChange, HolidayText};
    use elzevir_domain::calendar::DatedEntry;
    use elzevir_domain::catalog::BranchId;
    use jiff::civil::date;

    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    seed(data.path(), ana);
    let store = open(data.path());
    let change = |action| {
        submit(
            &store,
            WriteCommand::Circulation(CirculationCommand::ChangeCalendar(CalendarChange {
                branch: BranchId(1),
                action,
            })),
        );
    };
    let text = HolidayText {
        title: "Test".to_owned(),
        description: None,
    };
    for weekday in 0..7 {
        change(CalendarAction::CloseWeekday {
            weekday,
            text: text.clone(),
        });
    }
    // C11 was due on the 9th. Keep one day of suspension due, with no day to serve it.
    change(CalendarAction::SetDates {
        first: date(2026, 3, 9),
        last: date(2026, 3, 10),
        entry: DatedEntry::Open,
        text,
    });
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let (cir, token) = at_central(address, "cir");
    let returned = reading(address, &cir, &token, "devolucao", "C11");
    assert_status(&returned, 200);
    let line = body(&returned);
    assert!(
        line.contains(r#"data-outcome="done""#) && line.contains("Returned: C11."),
        "{line}"
    );
    assert!(
        line.contains("No open day was found")
            && line.contains("Check the calendar for Biblioteca Central"),
        "{line}"
    );
    assert!(!line.contains("suspended until"), "{line}");
    assert_eq!(next(line), SHELF);
    drop(server);

    let store = open(data.path());
    let counts: (i64, i64) = store
        .readers()
        .read(|db| {
            db.query_row(
                "SELECT (SELECT count(*) FROM loans WHERE item_id=11),
                    (SELECT count(*) FROM patron_restrictions WHERE kind='SUSPENSION')",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .unwrap();
    assert_eq!(counts, (0, 0));
    store.shutdown().unwrap();
}

#[test]
fn each_situation_is_one_line_with_its_next_step() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    seed(data.path(), ana);
    let (server, address) = start(data.path());
    let (cir, token) = at_central(address, "cir");
    for (code, done, says, step) in CASES {
        let answer = reading(address, &cir, &token, "devolucao", code);
        assert_status(&answer, 200);
        let line = body(&answer);
        assert!(one_line(&answer), "{line}");
        let outcome = if done { "done" } else { "refused" };
        assert!(
            line.contains(&format!(r#"data-outcome="{outcome}""#)),
            "{line}"
        );
        for text in says {
            assert!(line.contains(text), "{code}: {text}: {line}");
        }
        assert_eq!(next(line), step, "{line}");
        // The Item is named by its title; who holds it is not named at all.
        assert_eq!(line.contains("Dom Casmurro"), code != "C99", "{line}");
        assert!(
            !line.contains("Souza") && !line.contains("000456"),
            "{line}"
        );
        let sets_aside = ["C14", "C18"].contains(&code);
        assert_eq!(line.contains("Set aside for the hold</button>"), sets_aside);
    }

    // Who does not set Items aside is told to keep it, with no button.
    let (so, token) = at_central(address, "so");
    let kept = reading(address, &so, &token, "devolucao", "C20");
    assert_eq!(
        next(body(&kept)),
        "Keep it apart for the hold, for whoever sets holds aside."
    );
    assert!(!kept.contains("</button>"), "{kept}");
    drop(server);
}

/// An Item that comes with parts is not returned until the desk says that they are all there
/// (check-in.md, item 34): the bar and the page give the button, and the button returns it.
#[test]
fn an_item_with_parts_waits_for_the_desk_to_look_at_them() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    seed(data.path(), ana);
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "UPDATE circulation_settings SET confirm_parts = 1;
             INSERT OR IGNORE INTO ontology_names(name) VALUES ('note'), ('Note'), ('noteType');
             INSERT INTO statements(id, subject_kind, subject_id, position, property, class, label)
             SELECT 9000, 4, i.id, 90, p.id, c.id, '2 discos'
             FROM items i, ontology_names p, ontology_names c
             WHERE i.barcode = 'C10' AND p.name = 'note' AND c.name = 'Note';
             INSERT INTO statements(parent, position, property, literal)
             SELECT 9000, 0, id, 'accompanying material' FROM ontology_names
             WHERE name = 'noteType';",
    )
    .unwrap();
    let (server, address) = start(data.path());
    let (cir, token) = at_central(address, "cir");
    let answer = reading(address, &cir, &token, "devolucao", "C10");
    let line = body(&answer);
    assert!(line.contains(r#"data-outcome="refused""#), "{line}");
    assert!(line.contains("This item comes with: 2 discos."), "{line}");
    assert!(
        line.contains("Every part is here: return it</button>"),
        "{line}"
    );
    let loans = || -> i64 {
        db.query_row("SELECT count(*) FROM loans WHERE item_id = 10", [], |row| {
            row.get(0)
        })
        .unwrap()
    };
    assert_eq!(loans(), 1);
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |fields: &str| {
        let sent = format!("csrf={token}&desk=1&barcode=C10{fields}");
        request(
            address,
            "POST",
            "/equipe/circulacao/devolucao",
            &form,
            &sent,
        )
    };
    assert_status(&post(""), 422);
    let done = post("&parts=yes");
    assert_status(&done, 200);
    assert!(done.contains("Returned: C10."), "{done}");
    assert!(done.contains("It comes with: 2 discos."), "{done}");
    assert_eq!(loans(), 0);
    drop(server);
}

#[test]
fn the_desk_draws_the_same_line_and_setting_aside_answers_with_one() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    seed(data.path(), ana);
    let (server, address) = start(data.path());
    let (cir, token) = at_central(address, "cir");
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |path: &str, fields: &str| {
        let sent = format!("csrf={token}&desk=1&{fields}");
        request(address, "POST", path, &form, &sent)
    };
    let desk = post("/equipe/circulacao/devolucao", "barcode=C14");
    assert_status(&desk, 200);
    let page = desk.split_once("<main").unwrap().1;
    assert_eq!(page.matches("desk-line").count(), 1, "{page}");
    assert_eq!(next(page), "Set it aside for the hold.");
    let hold = page
        .split_once(r#"name="hold" value=""#)
        .and_then(|(_, rest)| rest.split_once('"'))
        .unwrap()
        .0;
    let aside = post(
        "/equipe/circulacao/devolucao/reserva",
        &format!("hold={hold}&barcode=C14"),
    );
    assert_status(&aside, 200);
    let page = aside.split_once("<main").unwrap().1;
    assert!(
        page.contains("It is set aside for the hold.") && page.contains("Dom Casmurro"),
        "{page}"
    );
    assert!(
        next(page).starts_with("Put it on the hold shelf; it waits until "),
        "{page}"
    );
    assert!(!page.contains("Souza"), "{page}");
    // A refusal is still a refusal to the browser.
    let refused = post("/equipe/circulacao/devolucao", "barcode=C16");
    assert_status(&refused, 422);
    drop(server);
}
