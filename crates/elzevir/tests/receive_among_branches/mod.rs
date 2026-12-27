// SPDX-License-Identifier: GPL-3.0-or-later
//! The receipt of a line shared out among branches makes Items in each of them
//! (docs/specs/acquisitions/receiving.md, item 17a).

use super::*;

#[test]
fn the_receipt_of_a_shared_line_makes_items_in_each_branch() {
    let data = tempfile::tempdir().unwrap();
    let vendor = library(data.path());
    received_line(data.path(), vendor);
    let base = || rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    base()
        .execute_batch(
            "INSERT OR IGNORE INTO branches (id, name)
                 VALUES (1, 'Central'), (2, 'Anexo'), (3, 'Zona Sul');
             INSERT OR IGNORE INTO circulation_policies (id, name) VALUES (1, 'Empréstimo');
             INSERT INTO order_line_branches (line_id, branch_id, copies)
                 VALUES (1, 1, 1), (1, 3, 1);
             UPDATE baskets SET items_made = 'receiving' WHERE id = 1;",
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let form_path = format!("{LIST}/1/receber/1");
    let receiver = sign_in(address, "recebe");
    let form = get(address, &receiver, &form_path);
    assert_status(&form, 200);
    let shown = body(&form);
    assert!(
        shown.contains("Say which branches the copies that arrived are for"),
        "{shown}"
    );
    let token = csrf(shown);
    let send = |zona_sul: &str| {
        let fields = [
            ("csrf", token.as_str()),
            ("versao_linha", "2"),
            ("versao_nota", "1"),
            ("exemplares", "2"),
            ("dia", "2027-01-09"),
            ("fundo", "1"),
            ("preco", "10"),
            ("imposto", "0"),
            ("reposicao", "20"),
            ("item_policy", "1"),
            ("item_barcode", "R100"),
            ("branch_copies_1", "1"),
            ("branch_copies_2", ""),
            ("branch_copies_3", zona_sul),
        ];
        post(address, &receiver, &form_path, &fields)
    };
    let refused = send("2");
    assert_status(&refused, 422);
    assert!(
        body(&refused).contains("The branches got more copies than there are"),
        "{refused}"
    );
    let done = send("1");
    assert_status(&done, 303);
    let items: Vec<(String, i64)> = base()
        .prepare(
            "SELECT i.barcode, i.home_branch
             FROM items i JOIN order_line_items o ON o.item_id = i.id ORDER BY i.barcode",
        )
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(items, [("R100".to_owned(), 1), ("R101".to_owned(), 3)]);
}
