// SPDX-License-Identifier: GPL-3.0-or-later
//! The History of an authority and of a vendor (docs/specs/catalog/history.md, section 8;
//! evolution roadmap item W1-15): what each change changed, opened only by staff who may
//! open the entity, still read once the entity is gone, and paged.

use std::path::Path;

use elzevir_app::catalog::{AgentChange, AgentUpdate, CatalogCommand};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, hash_password, with_split_out};
use elzevir_app::vendors::{VendorCommand, VendorId, VendorOutput};
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::vendor::{Contact, Vendor};
use elzevir_domain::catalog::AgentId;

use super::{assert_status, library, open, request, sign_in, start, submit};

fn vendor(name: &str, active: bool) -> Vendor {
    Vendor {
        name: name.to_owned(),
        active,
        notes: String::new(),
        contacts: Vec::new(),
        purchasing: Purchasing::default(),
    }
}

/// An account that keeps vendors, a vendor added and then changed. Returns its id.
fn vendor_changed(data: &Path) -> i64 {
    let store = open(data);
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "ven".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: with_split_out([Permission::StaffInterface, Permission::Vendors].into()),
        }),
    );
    let WriteOutput::Vendors(VendorOutput::Saved { id, .. }) = submit(
        &store,
        WriteCommand::Vendors(VendorCommand::Add(vendor("Livraria", true))),
    ) else {
        panic!("no vendor");
    };
    let mut changed = vendor("Livraria Central", false);
    changed.contacts.push(Contact {
        name: "Rita".to_owned(),
        ..Contact::default()
    });
    submit(
        &store,
        WriteCommand::Vendors(VendorCommand::Edit {
            id,
            row_version: 1,
            vendor: changed,
        }),
    );
    store.shutdown().unwrap();
    id.0
}

#[test]
fn a_vendor_history_says_what_changed_and_stays_after_the_vendor_is_deleted() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let id = vendor_changed(data.path());
    let history = format!("/equipe/aquisicao/fornecedores/{id}/historico");
    let (server, address) = start(data.path());
    let ven = sign_in(address, "ven");
    let page = request(address, "GET", &history, &ven, "");
    assert_status(&page, 200);
    for said in [
        "Vendor Livraria Central",
        "2 entries, page 1 of 1, newest first.",
        "Vendor added",
        "Vendor changed:",
        "Name: Livraria → Livraria Central",
        "Active: yes → no",
        "Contacts changed",
        &format!("/equipe/aquisicao/fornecedores/{id}\""),
    ] {
        assert!(page.contains(said), "{said}: {page}");
    }
    assert!(!page.contains("Notes for staff"), "{page}");
    // The vendor's own page leads to it.
    let own = request(
        address,
        "GET",
        &format!("/equipe/aquisicao/fornecedores/{id}"),
        &ven,
        "",
    );
    assert!(own.contains(&format!("href=\"{history}\"")), "{own}");
    // A cataloguer may not open vendors: the refusal page names the permission.
    let cat = sign_in(address, "cat");
    let refused = request(
        address,
        "GET",
        &history,
        &format!("{cat}Accept: text/html\r\n"),
        "",
    );
    assert_status(&refused, 403);
    drop(server);
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Vendors(VendorCommand::Delete {
            id: VendorId(id),
            row_version: 2,
        }),
    );
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let ven = sign_in(address, "ven");
    let gone = request(address, "GET", &history, &ven, "");
    assert_status(&gone, 200);
    for said in [
        &format!("Vendor number {id}, deleted"),
        "3 entries",
        "Vendor deleted",
        "href=\"/equipe/aquisicao/fornecedores\"",
    ] {
        assert!(gone.contains(said), "{said}: {gone}");
    }
    drop(server);
}

#[test]
fn an_authority_history_names_each_heading_and_is_paged() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let agent: i64 = {
        let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
        db.execute(
            "INSERT INTO agents (kind, heading) VALUES (1, 'Assis, Machado')",
            [],
        )
        .unwrap();
        db.last_insert_rowid()
    };
    let store = open(data.path());
    // 51 edits: one more than a page.
    for (version, heading) in (1..=51).map(|n| (n, format!("Assis, Machado de, {n}"))) {
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::UpdateAgent(Box::new(AgentUpdate {
                agent: AgentId(agent),
                row_version: version,
                changes: vec![AgentChange::Heading(heading)],
            }))),
        );
    }
    store.shutdown().unwrap();
    let history = format!("/equipe/acervo/autoridade/{agent}/historico");
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let first = request(address, "GET", &history, &cat, "");
    assert_status(&first, 200);
    for said in [
        "Name authority Assis, Machado de, 51",
        "51 entries, page 1 of 2, newest first.",
        "Heading changed: Assis, Machado de, 50 → Assis, Machado de, 51",
        &format!("{history}?pagina=2"),
        "href=\"/equipe/acervo\"",
    ] {
        assert!(first.contains(said), "{said}: {first}");
    }
    // The oldest edit is on the second page, with no earlier edit to compare with.
    let second = request(address, "GET", &format!("{history}?pagina=2"), &cat, "");
    assert!(
        second.contains("Heading set to Assis, Machado de, 1"),
        "{second}"
    );
    // The authority's block leads to it.
    let block = request(
        address,
        "GET",
        &format!("/equipe/acervo/autoridade/{agent}/campos"),
        &cat,
        "",
    );
    assert!(block.contains(&format!("href=\"{history}\"")), "{block}");
    // A circulation account does not catalogue.
    assert_status(
        &request(address, "GET", &history, &sign_in(address, "cir"), ""),
        403,
    );
    drop(server);
}
