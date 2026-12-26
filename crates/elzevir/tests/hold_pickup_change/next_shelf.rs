// SPDX-License-Identifier: GPL-3.0-or-later
//! The shelf beside an item, on the OPAC, and the library's choice of it
//! (docs/specs/opac/next-shelf.md; evolution item W4-11).

use super::*;

const CHOICES: &str = "/equipe/admin/visibilidade";

/// A record with one Item of this call number, at the branch of the stock.
fn shelve(data: &Path, title: &str, call_number: &str) {
    let store = open(data);
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: title.to_owned(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: Vec::new(),
            subjects: Vec::new(),
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: title.to_owned(),
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
            instance,
            item: ItemData {
                call_number: Some(call_number.to_owned()),
                ..ItemData::new("B2", "P1")
            },
        }))),
    );
    store.shutdown().unwrap();
}

/// The address of the shelf a record's page links to.
fn shelf_of(address: SocketAddr, record: i64) -> Option<String> {
    let page = request(address, "GET", &format!("/record/{record}"), "", "");
    assert_status(&page, 200);
    let shelf = format!("/record/{record}/shelf?item=");
    let (_, item) = page.split_once(&shelf)?;
    Some(format!("{shelf}{}", item.split('"').next().unwrap()))
}

/// Items 1 to 7 and the edge cases.
#[test]
fn a_call_number_leads_to_the_shelf_while_the_library_lets_it() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    // Record 1, whose Item has no call number.
    stock(data.path());
    shelve(data.path(), "Livro do meio", "500 B");
    shelve(data.path(), "Livro do fim", "900 C");
    shelve(data.path(), "Livro do começo", "100 A");
    with_every_permission(data.path());
    let (_server, address) = start_with_password(data.path(), ana);
    assert_eq!(shelf_of(address, 1), None);
    let path = shelf_of(address, 2).unwrap();
    let shelf = request(address, "GET", &path, "", "");
    assert_status(&shelf, 200);
    let at = |title: &str| {
        shelf
            .find(&format!("<strong>{title}</strong>"))
            .unwrap_or_else(|| panic!("no {title} in {shelf}"))
    };
    assert!(
        at("Livro do começo") < at("Livro do meio") && at("Livro do meio") < at("Livro do fim")
    );
    assert!(
        !shelf.contains("Dom Casmurro")
            && shelf.contains("aria-current=\"true\"")
            && shelf.contains("name=\"robots\" content=\"noindex\"")
            && shelf.contains("Anexo"),
        "{shelf}"
    );

    // An Item of another record, one that is not there, and no number.
    let (_, item) = path.split_once('=').unwrap();
    for wrong in [
        format!("/record/3/shelf?item={item}"),
        "/record/2/shelf?item=999".to_owned(),
        "/record/2/shelf?item=x".to_owned(),
    ] {
        assert_status(&request(address, "GET", &wrong, "", ""), 404);
    }

    // The staff turn it off: neither the link nor the page is there.
    let adm = sign_in(address, "adm");
    let form = request(address, "GET", CHOICES, &adm, "");
    assert!(form.contains("id=\"estante\""), "{form}");
    let (_, group) = form.split_once("id=\"estante\"").unwrap();
    let (_, version) = group.split_once("name=\"row_version\" value=\"").unwrap();
    let version = version.split('"').next().unwrap();
    let send = |acao: &str| {
        let body = format!(
            "csrf={}&row_version={version}&branch=sim&acao={acao}",
            csrf(&form)
        );
        let headers = format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n");
        request(
            address,
            "POST",
            &format!("{CHOICES}/estante"),
            &headers,
            &body,
        )
    };
    assert_status(&send("outra"), 400);
    assert_status(&send("salvar"), 303);
    assert_status(&send("salvar"), 422);
    assert_status(&request(address, "GET", &path, "", ""), 404);
    assert_eq!(shelf_of(address, 2), None);
}
