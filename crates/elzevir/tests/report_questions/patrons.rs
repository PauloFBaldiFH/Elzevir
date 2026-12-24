// SPDX-License-Identifier: GPL-3.0-or-later
//! The patrons in a report (docs/specs/operations/reports.md, "Patrons in a report"): who may
//! see them, and what the History keeps of who did.

use std::net::SocketAddr;

use serde_json::{Value, json};

use super::super::report_favorites::sharing_accounts;
use super::super::{assert_status, csrf, request, sign_in, start};
use super::editor::form;
use super::{STUDIO, keep, run, shelve};

/// The runs in the audit, in their order.
pub(super) fn logged(db: &rusqlite::Connection) -> Vec<String> {
    let sql = "SELECT command FROM audit_log WHERE kind = 'reports.run' ORDER BY seq";
    let mut statement = db.prepare(sql).unwrap();
    let lines = statement.query_map([], |row| row.get(0)).unwrap();
    lines.map(Result::unwrap).collect()
}

/// The blocks of the editor, run before they are saved.
fn unsaved(addr: SocketAddr, who: &str, definition: &Value) -> String {
    let token = csrf(&request(addr, "GET", STUDIO, who, "")).to_owned();
    let blocks = form(0, "", &definition.to_string());
    let path = format!("{STUDIO}/montar/rodar");
    let headers = format!("{who}Content-Type: application/x-www-form-urlencoded\r\n");
    request(
        addr,
        "POST",
        &path,
        &headers,
        &format!("{blocks}&csrf={token}"),
    )
}

#[test]
fn a_report_with_patrons_needs_the_permission_and_is_kept_in_the_history() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 1);
    db.execute_batch(
        "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (71, 'Adult', 12);
         INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                              enrolled, expires)
            VALUES (71, 'P71', 'Fictional', 'Ada', 72, 71, '2024-01-01', '2030-01-01');
         INSERT INTO loans (id, item_id, patron_id, branch_id, issued_at, due, on_site) VALUES
            (90, 7001, 71, 71, '2026-03-02T09:05:07-03:00[America/Sao_Paulo]',
             '2026-03-16T23:59:00-03:00[America/Sao_Paulo]', 0);
         INSERT INTO staff_permissions (staff_id, permission)
            SELECT id, 'operate_desk' FROM staff_accounts WHERE login IN ('sender', 'recipient');
         INSERT INTO report_branch_grants (staff_id, branch_id)
            SELECT id, 71 FROM staff_accounts WHERE login IN ('sender', 'recipient');
         INSERT INTO staff_permissions (staff_id, permission)
            SELECT id, 'staff_accounts' FROM staff_accounts WHERE login = 'other';",
    )
    .unwrap();
    let (_server, addr) = start(data.path());
    let (sender, recipient) = (sign_in(addr, "sender"), sign_in(addr, "recipient"));
    let with = json!({
        "version": 2, "entity": "loan",
        "show": {"rows": {"columns": [
            {"field": "item.barcode"}, {"field": "patron.name", "title": "Who"},
            {"field": "patron.card_number"}
        ]}}
    });
    assert_status(&keep(addr, &sender, "On loan", &with), 303);
    let own = format!("{STUDIO}/1/rodar");
    let history = request(addr, "GET", &format!("{STUDIO}/1/historico"), &sender, "");
    let headers = format!("{sender}Content-Type: application/x-www-form-urlencoded\r\n");
    let grant = format!("csrf={}&revision=1&login=recipient", csrf(&history));
    let share = format!("{STUDIO}/1/compartilhar");
    assert_status(&request(addr, "POST", &share, &headers, &grant), 303);
    let received = format!("{STUDIO}/recebido/1/1");

    // The page, the file, and the address of a shared report, all for who works at the desk.
    let logged = || logged(&db);
    let unsaved = |who: &String| unsaved(addr, who, &with);
    for (who, path, form) in [
        (&sender, &own, ""),
        (&sender, &own, "format=csv"),
        (&recipient, &received, ""),
    ] {
        let refused = run(addr, who, path, form);
        assert_status(&refused, 403);
        let why = "This report reads the field Name (surname, preferred or first name), which needs the \
                   permission “See patrons: find them and open their records”.";
        assert!(refused.contains(why), "{refused}");
        assert!(!refused.contains("Fictional") && !refused.contains("P71"));
    }
    let refused = unsaved(&sender);
    assert!(refused.contains("This report reads the field Name") && !refused.contains("P71"));
    assert!(logged().is_empty());

    db.execute(
        "INSERT INTO staff_permissions (staff_id, permission)
         SELECT id, 'see_patrons' FROM staff_accounts WHERE login IN ('sender', 'recipient')",
        [],
    )
    .unwrap();
    let line = "<td>C0001</td><td>Fictional, Ada</td><td>P71</td>";
    let page = run(addr, &sender, &own, "");
    assert_status(&page, 200);
    assert!(page.contains(line), "{page}");
    assert!(page.contains("cache-control: no-store"));
    assert!(run(addr, &sender, &own, "format=csv").contains("C0001,\"Fictional, Ada\",P71"));
    assert!(run(addr, &recipient, &received, "").contains(line));

    let shown = unsaved(&sender);
    assert_status(&shown, 200);
    assert!(shown.contains(line) && shown.contains("cache-control: no-store"));

    // One line for each opening, with what was read of the patrons and nothing of whom.
    let kept = logged();
    assert_eq!(kept.len(), 4);
    for line in &kept {
        assert!(
            line.contains(r#""patron_fields":["name","card_number"]"#),
            "{line}"
        );
        assert!(
            !line.contains("Fictional") && !line.contains("P71"),
            "{line}"
        );
    }
    let manager = sign_in(addr, "other");
    let trail = |login: &str| {
        let sql = "SELECT id FROM staff_accounts WHERE login = ?1";
        let id: i64 = db.query_row(sql, [login], |row| row.get(0)).unwrap();
        let path = format!("/equipe/admin/perfis/contas/{id}/historico");
        request(addr, "GET", &path, &manager, "")
    };
    let of_sender = trail("sender");
    let read = "with patron data: Name (surname, preferred or first name), Card number";
    for line in [
        "Opened report 1",
        "Downloaded report 1",
        "Opened a report not saved yet",
    ] {
        let line = format!("{line} {read}");
        assert_eq!(of_sender.matches(&line).count(), 1, "{line}: {of_sender}");
    }
    let shared = format!("Opened a report shared by a colleague {read}");
    assert!(trail("recipient").contains(&shared));
}
