// SPDX-License-Identifier: GPL-3.0-or-later
//! The "Bin" screen through the server (docs/specs/catalog/record-bin.md, section 6): what
//! it lists, who may restore, a whole deletion and one block of it, and what the answer
//! says.

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::block_deletion::{BlockDeletion, EmptiedAbove};
use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::item_deletion::ItemDeletion;
use elzevir_app::staff::{Permission, hash_password, with_split_out};
use elzevir_domain::catalog::ItemId;
use elzevir_domain::statement::{EntityKind, EntityRef};

use super::first_item;
use crate::{assert_status, csrf, library, open, request, sign_in, start, stock, submit};

pub(super) const BIN: &str = "/equipe/acervo/lixeira";

/// A library with one record, and who may delete everything (`tudo`) or only Items (`ite`).
pub(super) fn stocked(data: &Path) {
    library(data);
    stock(data);
    let store = open(data);
    for (login, permissions) in [
        (
            "tudo",
            vec![Permission::DeleteRecords, Permission::DeleteItems],
        ),
        ("ite", vec![Permission::DeleteItems]),
    ] {
        let mut permissions: std::collections::BTreeSet<Permission> =
            permissions.into_iter().collect();
        permissions.insert(Permission::StaffInterface);
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: with_split_out(permissions),
            }),
        );
    }
    store.shutdown().unwrap();
}

/// Deletes the only Instance with the Items it has and its Work. Returns its number.
pub(super) fn delete_record(data: &Path) -> i64 {
    let store = open(data);
    let id: i64 = store
        .readers()
        .read(|c| c.query_row("SELECT id FROM instances", [], |row| row.get(0)))
        .unwrap();
    let block = EntityRef {
        entity: EntityKind::Instance,
        id,
    };
    let preview = store.deletion_preview(block).unwrap().unwrap();
    let items: i64 = store
        .readers()
        .read(|c| c.query_row("SELECT count(*) FROM items", [], |row| row.get(0)))
        .unwrap();
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::DeleteBlock(BlockDeletion {
            block,
            read: preview.read,
            with_items: items > 0,
            emptied: Some(EmptiedAbove::Work),
        })),
    );
    store.shutdown().unwrap();
    id
}

pub(super) fn number(data: &Path, sql: &str) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

/// Posts the form of a deletion's page with these fields.
pub(super) fn restore(address: SocketAddr, session: &str, page: &str, fields: &str) -> String {
    let shown = request(address, "GET", page, session, "");
    let token = csrf(&shown);
    request(
        address,
        "POST",
        page,
        &format!("{session}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={token}&{fields}"),
    )
}

#[test]
fn a_whole_deletion_is_found_opened_and_restored_once() {
    let data = tempfile::tempdir().unwrap();
    stocked(data.path());
    let instance = delete_record(data.path());
    let deletion = number(data.path(), "SELECT audit_seq FROM deleted_instances");
    let items = number(data.path(), "SELECT count(*) FROM deleted_items");
    let page = format!("{BIN}/{deletion}");
    let (server, address) = start(data.path());

    // Who may not delete does not see the bin, and is told what it takes.
    let cir = sign_in(address, "cir");
    let html = format!("{cir}Accept: text/html\r\n");
    let refused = request(address, "GET", BIN, &html, "");
    assert_status(&refused, 403);
    assert!(
        refused.contains("Delete Instances, Works and Hubs, and restore what was deleted"),
        "{refused}"
    );

    let all = sign_in(address, "tudo");
    let list = request(address, "GET", BIN, &all, "");
    assert_status(&list, 200);
    for said in [
        "1 deletion, the newest first",
        "Dom Casmurro",
        &format!("href=\"{page}\""),
        "1 Work, 1 Instance, 1 Item<",
    ] {
        assert!(list.contains(said), "{said}: {list}");
    }
    let found = request(address, "GET", &format!("{BIN}?q=0001"), &all, "");
    assert!(found.contains("1 deletion"), "{found}");
    let nothing = request(
        address,
        "GET",
        &format!("{BIN}?q=quincas&de=2020-01-01"),
        &all,
        "",
    );
    assert!(
        nothing.contains("Nothing in the bin for this search"),
        "{nothing}"
    );
    assert!(nothing.contains("value=\"2020-01-01\""), "{nothing}");

    // Who may delete only Items sees the record there and cannot bring it back.
    let ite = sign_in(address, "ite");
    let kept = request(address, "GET", &page, &ite, "");
    assert_status(&kept, 200);
    assert!(
        kept.contains("needs the permission “Delete Instances, Works and Hubs"),
        "{kept}"
    );
    assert!(!kept.contains("name=\"what\""), "{kept}");
    let forced = request(
        address,
        "POST",
        &page,
        &format!("{ite}Content-Type: application/x-www-form-urlencoded\r\n"),
        "csrf=wrong&what=all",
    );
    assert_status(&forced, 403);

    let opened = request(address, "GET", &page, &all, "");
    for said in [
        "Restore everything",
        &format!("value=\"instance.{instance}\""),
        "Item 0001",
        "Biblioteca Central",
        &format!("form=\"bin-instance.{instance}\" checked"),
    ] {
        assert!(opened.contains(said), "{said}: {opened}");
    }
    let restored = restore(address, &all, &page, "what=all");
    assert_status(&restored, 200);
    for said in [
        "<h1>Restored</h1>",
        "Dom Casmurro",
        "/equipe/acervo?",
        &format!("{items} Item"),
    ] {
        assert!(restored.contains(said), "{said}: {restored}");
    }
    assert!(!restored.contains("What could not return"), "{restored}");
    assert!(!restored.contains("still in the bin"), "{restored}");

    // The same page, left open somewhere else.
    let again = request(address, "GET", &page, &all, "");
    assert_status(&again, 404);
    assert!(
        again.contains("Nothing of this deletion is in the bin"),
        "{again}"
    );
    drop(server);
    assert_eq!(number(data.path(), "SELECT id FROM instances"), instance);
    assert_eq!(number(data.path(), "SELECT count(*) FROM items"), items);
}

#[test]
fn an_instance_comes_back_with_the_chosen_items_and_the_rest_waits() {
    let data = tempfile::tempdir().unwrap();
    stocked(data.path());
    let item = first_item(data.path());
    let instance = delete_record(data.path());
    let deletion = number(data.path(), "SELECT audit_seq FROM deleted_instances");
    let items = number(data.path(), "SELECT count(*) FROM deleted_items");
    let page = format!("{BIN}/{deletion}");
    let (server, address) = start(data.path());
    let all = sign_in(address, "tudo");

    // No Item is chosen: the record comes back alone, and its Items wait.
    let alone = restore(address, &all, &page, &format!("what=instance.{instance}"));
    assert_status(&alone, 200);
    assert!(alone.contains("See what is still in the bin"), "{alone}");
    assert!(!alone.contains("Items are back"), "{alone}");
    let left = request(address, "GET", &page, &all, "");
    assert!(left.contains(&format!("value=\"item.{item}\"")), "{left}");
    // The deletion is one of Items only now: who may delete Items restores it.
    let ite = sign_in(address, "ite");
    let one = restore(address, &ite, &page, &format!("what=item.{item}"));
    assert_status(&one, 200);
    assert!(one.contains("1 Item is back."), "{one}");
    // A form sent twice changes nothing and says so.
    if items > 1 {
        let twice = restore(address, &ite, &page, &format!("what=item.{item}"));
        assert_status(&twice, 409);
        assert!(twice.contains("is no longer in the bin"), "{twice}");
    }
    drop(server);
    assert_eq!(number(data.path(), "SELECT count(*) FROM items"), 1);
}

#[test]
fn what_no_longer_fits_is_said_in_words() {
    let data = tempfile::tempdir().unwrap();
    stocked(data.path());
    let item = first_item(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::DeleteItems(
            ItemDeletion::new(vec![ItemId(item)]).unwrap(),
        )),
    );
    store.shutdown().unwrap();
    // Another Item has the barcode now.
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id)
             SELECT 900, instance_id, '0001', home_branch, holding_branch, policy_id
             FROM deleted_items;",
        )
        .unwrap();
    let deletion = number(data.path(), "SELECT audit_seq FROM deleted_items");
    let page = format!("{BIN}/{deletion}");
    let (server, address) = start(data.path());
    let ite = sign_in(address, "ite");
    let restored = restore(address, &ite, &page, "what=all");
    drop(server);
    assert_status(&restored, 200);
    for said in [
        "What could not return as it was".to_owned(),
        format!("Item {item} returned without the barcode 0001, which Item 900 has now."),
        "1 Item is back.".to_owned(),
        "Dom Casmurro".to_owned(),
    ] {
        assert!(restored.contains(&said), "{said}: {restored}");
    }
}

/// Gives `login` this permission beside those it has.
fn grant(data: &Path, login: &str, permission: Permission) {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO staff_permissions (staff_id, permission)
             SELECT id, ?2 FROM staff_accounts WHERE login = ?1",
            [login, permission.as_str()],
        )
        .unwrap();
}

#[test]
fn deleting_for_good_is_asked_first_and_needs_its_permission() {
    let data = tempfile::tempdir().unwrap();
    stocked(data.path());
    delete_record(data.path());
    grant(data.path(), "ite", Permission::PurgeBin);
    let deletion = number(data.path(), "SELECT audit_seq FROM deleted_instances");
    let page = format!("{BIN}/{deletion}");
    let ask = format!("{page}/para-sempre");
    let (server, address) = start(data.path());

    // Deleting and restoring do not give it (record-bin.md, item 44).
    let all = sign_in(address, "tudo");
    let shown = request(address, "GET", &page, &all, "");
    assert!(!shown.contains("Delete for good"), "{shown}");
    let html = format!("{all}Accept: text/html\r\n");
    let refused = request(address, "GET", &ask, &html, "");
    assert_status(&refused, 403);
    assert!(
        refused.contains("Delete for good what is in the bin (cannot be undone)"),
        "{refused}"
    );

    let ite = sign_in(address, "ite");
    let shown = request(address, "GET", &page, &ite, "");
    assert!(shown.contains(&format!("href=\"{ask}\"")), "{shown}");
    let asked = request(address, "GET", &ask, &ite, "");
    assert_status(&asked, 200);
    for said in [
        "Dom Casmurro",
        "1 Work, 1 Instance, 1 Item",
        "Nobody will be able to bring this back",
        // The key that opened the page does not confirm it.
        &format!("href=\"{page}\" autofocus>Cancel"),
    ] {
        assert!(asked.contains(said), "{said}: {asked}");
    }
    let forged = request(
        address,
        "POST",
        &ask,
        &format!("{ite}Content-Type: application/x-www-form-urlencoded\r\n"),
        "csrf=wrong",
    );
    assert_status(&forged, 403);
    let gone = restore(address, &ite, &ask, "");
    assert_status(&gone, 200);
    for said in [
        "Deleted for good</h1>",
        "Gone from the bin: 1 Work, 1 Instance, 1 Item",
    ] {
        assert!(gone.contains(said), "{said}: {gone}");
    }
    for address_of in [&page, &ask] {
        let after = request(address, "GET", address_of, &ite, "");
        assert_status(&after, 404);
        assert!(
            after.contains("Nothing of this deletion is in the bin"),
            "{after}"
        );
    }
    let list = request(address, "GET", BIN, &ite, "");
    assert!(!list.contains("Dom Casmurro"), "{list}");
    drop(server);
    assert_eq!(
        number(
            data.path(),
            "SELECT count(*) FROM deleted_instances WHERE image IS NOT NULL OR marcxml <> ''"
        ),
        0
    );
}

#[test]
fn what_another_deletion_needs_is_named_with_the_way_to_it() {
    let data = tempfile::tempdir().unwrap();
    stocked(data.path());
    let item = first_item(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::DeleteItems(
            ItemDeletion::new(vec![ItemId(item)]).unwrap(),
        )),
    );
    store.shutdown().unwrap();
    delete_record(data.path());
    grant(data.path(), "tudo", Permission::PurgeBin);
    let of_item = number(data.path(), "SELECT audit_seq FROM deleted_items");
    let of_record = number(data.path(), "SELECT audit_seq FROM deleted_instances");
    let instance = number(data.path(), "SELECT id FROM deleted_instances");
    let ask = format!("{BIN}/{of_record}/para-sempre");
    let (server, address) = start(data.path());
    let all = sign_in(address, "tudo");
    let asked = request(address, "GET", &ask, &all, "");
    assert_status(&asked, 200);
    for said in [
        "1 block deleted another time could not come back without it".to_owned(),
        format!("“0001” (Item {item}) needs Instance {instance}."),
        format!("href=\"{BIN}/{of_item}\""),
    ] {
        assert!(asked.contains(&said), "{said}: {asked}");
    }
    assert!(
        !asked.contains("<button type=\"submit\" class=\"danger\""),
        "{asked}"
    );
    // A form left open from before is refused the same way, and nothing goes.
    let shown = request(address, "GET", &format!("{BIN}/{of_record}"), &all, "");
    let token = csrf(&shown);
    let sent = request(
        address,
        "POST",
        &ask,
        &format!("{all}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={token}"),
    );
    assert_status(&sent, 409);
    assert!(sent.contains("needs Instance"), "{sent}");
    drop(server);
    assert_eq!(
        number(
            data.path(),
            "SELECT count(*) FROM deleted_instances WHERE image IS NOT NULL"
        ),
        1
    );
}
