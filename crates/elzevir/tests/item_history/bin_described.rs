// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of what was deleted before the bin kept images, through the server
//! (docs/specs/catalog/record-bin.md, section 10): it says what will not come back, sends
//! an Item without its record to the record, and restores.

use std::path::Path;

use super::bin_pages::{BIN, delete_record, number, restore, stocked};
use crate::{assert_status, request, sign_in, start};

/// Leaves of everything in the bin what was kept before images were.
fn forget_images(data: &Path) {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "UPDATE deleted_instances SET image = NULL, audit_seq = NULL;
             UPDATE deleted_items SET image = NULL, audit_seq = NULL;
             DELETE FROM deleted_works; DELETE FROM deleted_hubs;
             DELETE FROM deleted_instance_files;",
        )
        .unwrap();
}

#[test]
fn a_record_deleted_before_the_bin_is_opened_from_the_list_and_comes_back() {
    let data = tempfile::tempdir().unwrap();
    stocked(data.path());
    let instance = delete_record(data.path());
    forget_images(data.path());
    let item = number(data.path(), "SELECT id FROM deleted_items");
    let record = format!("{BIN}/descricao/instance.{instance}");
    let alone = format!("{BIN}/descricao/item.{item}");
    let (server, address) = start(data.path());

    let all = sign_in(address, "tudo");
    let list = request(address, "GET", BIN, &all, "");
    assert_status(&list, 200);
    assert!(list.contains(&format!("href=\"{record}\"")), "{list}");

    // An Item whose record is in the bin too waits for it, with the way there.
    let waits = request(address, "GET", &alone, &all, "");
    assert_status(&waits, 200);
    assert!(waits.contains(&format!("href=\"{record}\"")), "{waits}");
    assert!(!waits.contains("name=\"what\""), "{waits}");

    // Who may delete only Items sees the record and is told what restoring it takes.
    let items_only = sign_in(address, "ite");
    let page = request(address, "GET", &record, &items_only, "");
    assert_status(&page, 200);
    assert!(!page.contains("name=\"what\""), "{page}");
    let refused = restore(
        address,
        &items_only,
        &record,
        &format!("what=instance.{instance}"),
    );
    assert_status(&refused, 403);

    // The page says what was not kept, and offers the Item that went with the record.
    let page = request(address, "GET", &record, &all, "");
    assert_status(&page, 200);
    for said in [
        "Deleted before the bin kept everything",
        "Dom Casmurro",
        &format!("name=\"item\" value=\"{item}\" checked"),
        &format!("name=\"what\" value=\"instance.{instance}\""),
    ] {
        assert!(page.contains(said), "{said}: {page}");
    }

    // A form for another block is not this page's.
    let other = restore(address, &all, &record, &format!("what=item.{item}"));
    assert_status(&other, 400);

    let back = restore(
        address,
        &all,
        &record,
        &format!("what=instance.{instance}&item={item}"),
    );
    assert_status(&back, 200);
    assert!(back.contains("returned from its description"), "{back}");
    assert_eq!(number(data.path(), "SELECT id FROM instances"), instance);
    assert_eq!(number(data.path(), "SELECT id FROM items"), item);

    // Nothing is left of either in the bin.
    for page in [&record, &alone] {
        let gone = request(address, "GET", page, &all, "");
        assert_status(&gone, 404);
        // Sent from a page left open, the form is told the same.
        let late = restore(
            address,
            &all,
            page,
            page.rsplit_once('/')
                .map(|(_, block)| format!("what={block}"))
                .as_deref()
                .unwrap(),
        );
        assert_status(&late, 404);
        assert!(
            late.contains("It was already restored, or deleted for good."),
            "{late}"
        );
    }
    let unknown = request(
        address,
        "GET",
        &format!("{BIN}/descricao/qualquer"),
        &all,
        "",
    );
    assert_status(&unknown, 404);
    drop(server);
}
