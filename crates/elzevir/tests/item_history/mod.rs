// SPDX-License-Identifier: GPL-3.0-or-later
//! An Item's History (docs/specs/catalog/history.md, section 6; evolution roadmap item
//! W1-15): every recorded command that touched the Item, a patron named only to staff
//! who may see patrons and only when the patron keeps a reading history, and a deleted
//! Item's History still read.

use std::path::Path;

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::commands::WriteCommand;
use elzevir_app::item_deletion::ItemDeletion;
use elzevir_app::item_status::{ItemStatusChange, StatusKind};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest};
use elzevir_app::record_bin::{Restore, RestoredItems};
use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_domain::patron::PatronId;
use elzevir_domain::statement::{EntityKind, EntityRef};

use super::{assert_status, library, open, request, sign_in, start, stock, submit};

mod authority_unmerge_pages;
mod bin_described;
mod bin_pages;
mod bin_past;
mod bin_period;
mod duplicate_pages;
mod merge_pages;
mod merged_addresses;
mod past_import_pages;
mod record_batch_pages;
mod undo_pages;
mod withdrawn;

fn at(time: &str) -> jiff::Zoned {
    format!("{time}[America/Sao_Paulo]").parse().unwrap()
}

/// The number of Item 0001.
fn first_item(data: &Path) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row("SELECT id FROM items WHERE barcode = '0001'", [], |row| {
            row.get(0)
        })
        .unwrap()
}

/// Ana borrows and returns Item 0001, which is then marked damaged. Returns its id.
fn lent_and_damaged(data: &Path, ana: i64) -> i64 {
    let item = first_item(data);
    let store = open(data);
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
            patron: PatronId(ana),
            barcode: "0001".to_owned(),
            desk: BranchId(1),
            on_site: false,
            confirmed: false,
            exception: None,
            keep_loan_period: false,
            later_in_list: false,
            chosen_due: None,
            automatic_renewal: false,
            at: at("2026-03-02T10:00:00"),
        })),
    );
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
            barcode: "0001".to_owned(),
            desk: BranchId(1),
            at: at("2026-03-05T10:00:00"),
            returned: None,
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        })),
    );
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetItemStatus(ItemStatusChange {
            desk: None,
            item: ItemId(item),
            kind: StatusKind::Damaged,
            from: 0,
            to: 1,
            at: at("2026-03-06T10:00:00"),
            price: None,
        })),
    );
    store.shutdown().unwrap();
    item
}

#[test]
fn the_item_history_names_a_patron_only_where_the_screen_may() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let item = lent_and_damaged(data.path(), ana);
    let history = format!("/equipe/circulacao/exemplar/{item}/historico");
    let read = |data: &Path, login: &str| {
        let (server, address) = start(data);
        let session = sign_in(address, login);
        let page = request(address, "GET", &history, &session, "");
        drop(server);
        page
    };
    let keeps_history = |kept: bool| {
        let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
        db.execute("UPDATE patrons SET reading_history = ?1", [kept])
            .unwrap();
    };
    // While Ana keeps a reading history, staff who may see patrons read her name.
    keeps_history(true);
    let named = read(data.path(), "cir");
    assert!(named.contains("Lent to Silva, Ana"), "{named}");
    // The cataloguer sees the Item and not the patron: the line has no name.
    let catalogued = read(data.path(), "cat");
    assert_status(&catalogued, 200);
    assert!(catalogued.contains("Lent to a patron"), "{catalogued}");
    assert!(!catalogued.contains("Silva, Ana"), "{catalogued}");
    // Once she keeps none, no one sees her name, whether or not the daily run has taken it
    // off the log already (lgpd.md, item 37).
    keeps_history(false);
    let unnamed = read(data.path(), "cir");
    assert_status(&unnamed, 200);
    assert!(
        unnamed.contains("4 entries, page 1 of 1, newest first."),
        "{unnamed}"
    );
    for said in [
        "Dom Casmurro · 0001",
        "Item added",
        "Lent to a patron",
        "Returned",
        "Damaged: None → Damaged (1)",
        "/equipe/circulacao/exemplar?codigo=0001",
    ] {
        assert!(unnamed.contains(said), "{said}: {unnamed}");
    }
    assert!(!unnamed.contains("Silva, Ana"), "{unnamed}");
    // The patrons-only account may not see the Item.
    assert_status(&read(data.path(), "lei"), 403);
}

/// The branch each line of a History names, newest first; empty for a line without one.
fn desks(page: &str) -> Vec<&str> {
    page.split(r#"<span class="history-who">"#)
        .skip(1)
        .map(|line| {
            line.split_once(r#"<span class="history-what">"#)
                .and_then(|(who, _)| who.split_once(r#"<span class="history-desk">· "#))
                .and_then(|(_, desk)| desk.split_once("</span>"))
                .map_or("", |(desk, _)| desk)
        })
        .collect()
}

/// A line names the branch its command was given at, and only when the log says it: not the
/// Item's branch nor the patron's (history.md, section 5, item 8).
#[test]
fn a_line_names_the_branch_only_when_the_log_says_it() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let item = lent_and_damaged(data.path(), ana);
    {
        // The Item came back at the second branch, and Ana keeps her reading history.
        let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
        db.execute_batch(
            "UPDATE patrons SET reading_history = 1;
             UPDATE audit_log SET command = replace(command, '\"desk\":1', '\"desk\":2')
             WHERE kind = 'circ.checkin';",
        )
        .unwrap();
    }
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let of = |path: String| {
        let page = request(address, "GET", &path, &cir, "");
        assert_status(&page, 200);
        page
    };
    // Marked damaged, returned, lent, added.
    let page = of(format!("/equipe/circulacao/exemplar/{item}/historico"));
    assert_eq!(
        desks(&page),
        ["", "Anexo", "Biblioteca Central", ""],
        "{page}"
    );
    // The patron's own: opened just now, returned, lent, enrolled.
    let page = of(format!("/equipe/leitores/{ana}/historico"));
    assert_eq!(
        desks(&page),
        ["", "Anexo", "Biblioteca Central", ""],
        "{page}"
    );
    drop(server);
}

#[test]
fn a_deleted_item_keeps_its_history_and_an_unknown_kind_is_another_change() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    {
        let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
        db.execute(
            "INSERT INTO audit_log (kind, command, actor, at)
             VALUES ('circ.from_a_later_version', '{}', NULL, '2026-02-01T10:00:00Z')",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO audit_entities (entity_kind, entity_id, audit_seq)
             VALUES (4, 999999, last_insert_rowid())",
            [],
        )
        .unwrap();
    }
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let page = request(
        address,
        "GET",
        "/equipe/circulacao/exemplar/999999/historico",
        &cir,
        "",
    );
    drop(server);
    assert_status(&page, 200);
    assert!(
        page.contains("Item number 999999, which no longer exists"),
        "{page}"
    );
    assert!(page.contains("Other change"), "{page}");
    assert!(page.contains("no staff account"), "{page}");
}

#[test]
fn an_item_deleted_and_restored_says_so_in_its_history() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    stock(data.path());
    let item = first_item(data.path());
    let read = || {
        let (server, address) = start(data.path());
        let cat = sign_in(address, "cat");
        let page = request(
            address,
            "GET",
            &format!("/equipe/circulacao/exemplar/{item}/historico"),
            &cat,
            "",
        );
        drop(server);
        assert_status(&page, 200);
        page
    };
    let apply = |command: CatalogCommand| {
        let store = open(data.path());
        submit(&store, WriteCommand::Catalog(command));
        store.shutdown().unwrap();
    };
    apply(CatalogCommand::DeleteItems(
        ItemDeletion::new(vec![ItemId(item)]).unwrap(),
    ));
    let deleted = read();
    assert!(deleted.contains("Item deleted"), "{deleted}");
    apply(CatalogCommand::Restore(Restore {
        entity: EntityRef {
            entity: EntityKind::Item,
            id: item,
        },
        items: RestoredItems::default(),
    }));
    let restored = read();
    for said in [
        "Dom Casmurro · 0001",
        "Restored from the bin",
        "Item deleted",
        "Item added",
    ] {
        assert!(restored.contains(said), "{said}: {restored}");
    }
}
