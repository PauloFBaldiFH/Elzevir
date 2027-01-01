// SPDX-License-Identifier: GPL-3.0-or-later
//! The agreements, platforms, and packages of electronic resources on the staff pages
//! (docs/specs/acquisitions/electronic-resources.md, sections 2 to 5; evolution roadmap
//! item W7-04). Every vendor and person is fictional.

use std::path::Path;
use std::time::{Duration, Instant};

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::invoices::{InvoiceCommand, InvoiceHeader, Invoices as _};
use elzevir_app::staff::{Permission, StaffId, hash_password};
use elzevir_app::vendors::{VendorCommand, VendorOutput, Vendors as _};
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::invoice::InvoiceDraft;
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::vendor::Vendor;
use elzevir_store::ElzevirStore;

use super::cash_pages::{Person, never, plain, says};
use super::{Server, assert_status, library, sign_in, start, value_of};
use crate::store_access::{open, submit};

mod access;
mod loose;

const HOME: &str = "/equipe/acervo-online";
const AGREEMENTS: &str = "/equipe/acervo-online/acordos";
const PLATFORMS: &str = "/equipe/acervo-online/plataformas";
const PACKAGES: &str = "/equipe/acervo-online/pacotes";

/// What an anonymous visitor reads at `path` once it has `said`: the search hears of what
/// changed after the answer (item 41).
fn once(all: &Person, path: &str, said: &str) -> String {
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let page = plain(&super::send(all.address, "GET", path, "", ""));
        if page.contains(said) {
            return page;
        }
        assert!(Instant::now() < deadline, "{said}: {page}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// `all` may do everything, `sees` sees packages only, and `lends` only lends.
fn served(data: &Path) -> (Server, [Person; 3]) {
    served_with(data, |_| ())
}

/// The same, with what `prepare` leaves in the library.
fn served_with(data: &Path, prepare: impl FnOnce(&ElzevirStore)) -> (Server, [Person; 3]) {
    library(data);
    let store = open(data);
    for (login, permissions) in [
        ("all", Permission::ALL.to_vec()),
        (
            "sees",
            vec![Permission::StaffInterface, Permission::OnlineCollectionView],
        ),
        (
            "lends",
            vec![Permission::StaffInterface, Permission::OperateDesk],
        ),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: permissions.into_iter().collect(),
            }),
        );
    }
    prepare(&store);
    store.shutdown().unwrap();
    let (server, address) = start(data);
    let people = ["all", "sees", "lends"].map(|login| Person {
        address,
        session: sign_in(address, login),
    });
    (server, people)
}

#[test]
fn the_online_collection_is_kept_and_leaves_with_its_module() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, sees, lends]) = served(data.path());
    for page in [HOME, AGREEMENTS, PLATFORMS, PACKAGES] {
        assert_status(&all.get(page), 404);
    }
    assert_status(&all.switch_module("electronic_resources", true), 303);
    says(
        &all.get(HOME),
        &["No agreement has a date close by.", "Agreements (0)"],
    );
    let token = all.token();

    // A period that ends before it starts is explained, and what was typed stays.
    let new = format!("{AGREEMENTS}/novo");
    let typed = |end: &str| {
        format!(
            "csrf={token}&acao=salvar&nome=Base+Fict%C3%ADcia&estado=active&intencao=unsaid\
             &periodo-1-inicio=2020-01-01&periodo-1-fim={end}"
        )
    };
    let refused = all.post(&new, &typed("2019-01-01"));
    says(
        &refused,
        &[
            "Period 1 ends before it starts.",
            "value=\"Base Fictícia\"",
            "value=\"2019-01-01\"",
        ],
    );
    // Without JavaScript another line comes from the server.
    let longer = all.post(
        &new,
        &format!("csrf={token}&acao=mais-periodo&nome=Base&periodo-1-inicio=2020-01-01"),
    );
    says(&longer, &["name=\"periodo-2-inicio\"", "value=\"Base\""]);

    let page = all.done(&new, &typed("2020-12-31"));
    says(
        &page,
        &["The agreement was created.", "value=\"2020-12-31\""],
    );
    says(
        &all.get(HOME),
        &["Base Fictícia", "is still active", "Agreements (1)"],
    );
    says(&all.get(AGREEMENTS), &["Base Fictícia", "Active"]);

    let page = all.done(
        &format!("{PLATFORMS}/nova"),
        &format!(
            "csrf={token}&acao=salvar&nome=Plataforma+Fict%C3%ADcia\
             &endereco=https%3A%2F%2Fplataforma.example&em_uso=1"
        ),
    );
    says(&page, &["The platform was created."]);
    let page = all.done(
        &format!("{PACKAGES}/novo"),
        &format!(
            "csrf={token}&acao=salvar&nome=Peri%C3%B3dicos&plataforma=1&conteudo=journals\
             &escolha=whole&publico=todos&acordo-1=1&em_uso=1"
        ),
    );
    says(&page, &["The package was created."]);
    says(
        &all.get(&format!("{AGREEMENTS}/1/historico")),
        &["Base Fictícia", "all"],
    );
    let agreement = all.get(&format!("{AGREEMENTS}/1"));
    let refused = all.post(
        &format!("{AGREEMENTS}/1"),
        &format!(
            "csrf={token}&acao=apagar&versao={}",
            value_of(&agreement, "versao")
        ),
    );
    says(&refused, &["package"]);

    // Who only sees packages is not told what they were agreed under.
    let package = sees.get(&format!("{PACKAGES}/1"));
    says(&package, &["Periódicos", "Plataforma Fictícia"]);
    never(&package, &["Base Fictícia", "value=\"salvar\""]);
    never(&sees.get(HOME), &["Base Fictícia"]);
    for page in [AGREEMENTS, &format!("{AGREEMENTS}/1")] {
        assert_status(&sees.get(page), 403);
    }
    assert_status(&sees.post(&format!("{PACKAGES}/novo"), "csrf=x"), 403);
    assert_status(&lends.get(HOME), 403);

    assert_status(&all.switch_module("electronic_resources", false), 303);
    assert_status(&all.get(&format!("{PACKAGES}/1")), 404);
    drop(server);
}

/// Sends a file of titles, and gives the first answer.
fn send_file(person: &Person, path: &str, token: &str, file: &str) -> String {
    const MARK: &str = "marca-do-teste";
    let body = format!(
        "--{MARK}\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{token}\r\n\
         --{MARK}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"janeiro.txt\"\r\n\
         Content-Type: text/plain\r\n\r\n{file}\r\n--{MARK}--\r\n"
    );
    let headers = format!(
        "{}Content-Type: multipart/form-data; boundary={MARK}\r\n",
        person.session
    );
    plain(&super::send(person.address, "POST", path, &headers, &body))
}

#[test]
fn a_list_of_titles_is_checked_used_and_tied_on_the_pages() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, sees, _]) = served(data.path());
    assert_status(&all.switch_module("electronic_resources", true), 303);
    let token = all.token();
    let page = all.done(
        &format!("{PACKAGES}/novo"),
        &format!("csrf={token}&acao=salvar&nome=Pacote&conteudo=journals&escolha=whole&publico=todos&em_uso=1"),
    );
    says(&page, &["List of titles: 0 titles"]);
    let titles = format!("{PACKAGES}/1/titulos");
    let file = format!("{titles}/arquivo");
    says(&all.get(&titles), &["has no list yet", "Send a file"]);

    // What is no list is explained, and nothing is kept.
    let refused = send_file(&all, &file, &token, "titulo;issn\r\nA;1");
    assert_status(&refused, 422);
    says(&refused, &["publication_title"]);
    assert_status(&send_file(&all, &file, "outra", "x"), 403);
    assert_status(&send_file(&sees, &file, &token, "x"), 403);

    let head =
        "publication_title\tonline_identifier\tdate_first_issue_online\tembargo_info\ttitle_url";
    let rows = "Revista Alfa\t2345-6789\t1998\tP1Y\thttps://a.example/<b>\r\n\
                Revista Beta\t\t31/12/2000\t\t";
    let answer = send_file(&all, &file, &token, &format!("{head}\r\n{rows}"));
    assert_status(&answer, 303);
    let page = all.get(&file);
    says(
        &page,
        &[
            "The file was read.",
            "2 new titles",
            "Revista Alfa",
            "since 1998; except the last year",
            "Line 3: the date of the first issue",
            "Use this list",
        ],
    );
    says(&all.get(&titles), &["waits for you to check it"]);
    let page = all.done(&format!("{file}/1"), &format!("csrf={token}&acao=usar"));
    says(
        &page,
        &["The list is in use", "Revista Alfa", "Revista Beta"],
    );

    // One title less of two asks for the confirmation.
    let answer = send_file(
        &all,
        &file,
        &token,
        &format!("{head}\r\nRevista Alfa\t2345-6789\t1999\t\t"),
    );
    assert_status(&answer, 303);
    says(
        &all.get(&file),
        &["I confirm that 1 of the 2 titles", "it was since 1998"],
    );
    let refused = all.post(&format!("{file}/2"), &format!("csrf={token}&acao=usar"));
    assert_status(&refused, 422);
    says(&refused, &["1 of the 2 titles would leave"]);
    all.done(
        &format!("{file}/2"),
        &format!("csrf={token}&acao=usar&muitos=1"),
    );
    says(
        &all.get(&format!("{titles}?estado=left")),
        &["Revista Beta"],
    );

    let title = "/equipe/acervo-online/titulos/1";
    says(
        &sees.get(title),
        &["Revista Alfa", "No record with this number"],
    );
    never(&sees.get(title), &["value=\"ligar\""]);
    let refused = all.post(title, &format!("csrf={token}&acao=ligar&registro=77"));
    assert_status(&refused, 422);
    says(&refused, &["no record with that number", "value=\"77\""]);
    let page = all.done(title, &format!("csrf={token}&acao=sem-registro"));
    says(&page, &["The staff said it has no record"]);
    let page = all.done(&titles, &format!("csrf={token}"));
    says(&page, &["0 titles were linked"]);
    says(
        &all.get(&format!("{PACKAGES}/1/historico")),
        &["janeiro.txt", "marked as having no record"],
    );
    drop(server);
}

#[test]
fn an_agreement_keeps_its_documents() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, sees, _]) = served(data.path());
    assert_status(&all.switch_module("electronic_resources", true), 303);
    let token = all.token();
    all.done(
        &format!("{AGREEMENTS}/novo"),
        &format!("csrf={token}&acao=salvar&nome=Base&estado=active&intencao=unsaid"),
    );
    let one = format!("{AGREEMENTS}/1");
    let list = format!("{one}/documentos");
    says(&all.get(&one), &[&list, "Documents"]);
    says(
        &all.get(&list),
        &["Documents of the agreement", "No document yet."],
    );
    // Who sees the packages alone reaches neither the list nor a document.
    assert_status(&sees.get(&list), 403);
    assert_status(&send_file(&sees, &list, &token, "x"), 403);
    assert_status(&all.get(&format!("{AGREEMENTS}/9/documentos")), 404);

    assert_status(&send_file(&all, &list, &token, "Licence, fictional"), 303);
    let file = format!("{list}/1");
    says(&all.get(&list), &["janeiro.txt", &file]);
    says(&all.get(&one), &["Documents (1)"]);
    let saved = all.get(&file);
    says(&saved, &["Licence, fictional", "attachment;", "no-store"]);
    assert_status(&sees.get(&file), 403);
    // A document of an agreement is not one of a basket.
    assert_status(&all.get("/equipe/aquisicao/cestas/1/documentos/1"), 404);

    let agreement = all.get(&one);
    let delete = format!(
        "csrf={token}&acao=apagar&versao={}",
        value_of(&agreement, "versao")
    );
    let refused = all.post(&one, &delete);
    assert_status(&refused, 422);
    says(&refused, &["The agreement has 1 document."]);
    let gone = all.post(&format!("{file}/apagar"), &format!("csrf={token}"));
    assert_status(&gone, 303);
    let history = all.get(&format!("{one}/historico"));
    never(&history, &["janeiro.txt"]);
    assert_status(&all.post(&one, &delete), 303);

    assert_status(&all.switch_module("electronic_resources", false), 303);
    assert_status(&all.get(&list), 404);
    drop(server);
}

#[test]
fn a_usage_report_is_checked_used_and_read_on_the_pages() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, sees, _]) = served(data.path());
    assert_status(&all.switch_module("electronic_resources", true), 303);
    let token = all.token();
    all.done(
        &format!("{PLATFORMS}/nova"),
        &format!("csrf={token}&acao=salvar&nome=Portal&endereco=https://p.example&em_uso=1"),
    );
    let usage = format!("{PLATFORMS}/1/uso");
    let file = format!("{usage}/arquivo");
    says(&all.get(&format!("{PLATFORMS}/1")), &[&usage]);
    says(
        &all.get(&usage),
        &["has no usage yet", "Send a usage report"],
    );
    never(&sees.get(&usage), &["Send a usage report"]);
    assert_status(&sees.get(&file), 403);
    assert_status(&send_file(&sees, &file, &token, "x"), 403);

    let report = |id: &str, release: &str, rows: &str| {
        format!(
            "Report_ID,{id}\r\nRelease,{release}\r\nInstitution_Name,Biblioteca Exemplo\r\n\r\n\
             Title,Online_ISSN,Metric_Type,Jan-2025,Feb-2025\r\n{rows}"
        )
    };
    for (sent, said) in [
        ("a,b\r\nc,d".to_owned(), "is not a COUNTER report"),
        (report("TR_J1", "4", ""), "release 4"),
        (report("PR_P1", "5", ""), "PR_P1 is not by title"),
    ] {
        let refused = send_file(&all, &file, &token, &sent);
        assert_status(&refused, 422);
        says(&refused, &[said]);
    }
    says(&all.get(&usage), &["has no usage yet"]);

    let rows = "Revista <Alfa>,2345-6789,Unique_Item_Requests,3,4\r\n\
                Revista Beta,,Unique_Item_Requests,x,1";
    let sent = report("TR_J1", "5.1", rows);
    assert_status(&send_file(&all, &file, &token, &sent), 303);
    says(
        &all.get(&file),
        &[
            "The report was read.",
            "Journals, without open access (TR_J1)",
            "Biblioteca Exemplo",
            "in 01/2025 is not a number",
            "Use this report",
        ],
    );
    says(&all.get(&usage), &["waits for you to check it"]);
    let page = all.done(&format!("{file}/1"), &format!("csrf={token}&acao=usar"));
    says(
        &page,
        &[
            "The report is in use.",
            "Revista &#60;Alfa&#62;",
            "7 uses",
            "Of this year there is only",
        ],
    );
    let page = sees.get("/equipe/acervo-online/uso/1");
    says(
        &page,
        &[
            "Texts opened, once each session",
            "2345-6789",
            "<strong>7</strong>",
        ],
    );

    // The same report again says what it replaces, and can be put aside.
    assert_status(&send_file(&all, &file, &token, &sent), 303);
    says(&all.get(&file), &["Months already here"]);
    let page = all.done(
        &format!("{file}/2"),
        &format!("csrf={token}&acao=descartar"),
    );
    says(&page, &["The report was discarded.", "7 uses"]);
    let refused = all.post(&format!("{file}/1"), &format!("csrf={token}&acao=usar"));
    assert_status(&refused, 422);
    says(&refused, &["already in use"]);
    says(
        &all.get(&format!("{PLATFORMS}/1/historico")),
        &["Usage report sent", "janeiro.txt", "was discarded"],
    );
    assert_status(&all.switch_module("electronic_resources", false), 303);
    assert_status(&all.get(&usage), 404);
    drop(server);
}

/// A vendor with an invoice of 1,200 that charges only its shipping cost.
fn vendor_and_invoice(store: &ElzevirStore) {
    // The account "all", the first after the three of the library.
    let staff = StaffId(4);
    let vendor = Vendor {
        name: "Editora Exemplo".to_owned(),
        active: true,
        notes: String::new(),
        contacts: Vec::new(),
        purchasing: Purchasing::new_vendor(),
    };
    let vendor = match store.change(staff, VendorCommand::Add(vendor)) {
        Ok(VendorOutput::Saved { id, .. }) => id,
        other => panic!("expected a vendor, got {other:?}"),
    };
    let header = InvoiceHeader {
        invoice: InvoiceDraft {
            number: "NF-e <7>".to_owned(),
            shipping: Some(Amount::from_millionths(1_200_000_000).unwrap()),
            ..InvoiceDraft::default()
        },
        shipping_fund: None,
    };
    let add = InvoiceCommand::Add { vendor, header };
    store.change_invoices(staff, add).unwrap();
}

#[test]
fn the_cost_of_each_use_is_read_on_the_page_of_the_package() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, sees, _]) = served_with(data.path(), vendor_and_invoice);
    assert_status(&all.switch_module("electronic_resources", true), 303);
    let token = all.token();
    all.done(
        &format!("{PLATFORMS}/nova"),
        &format!("csrf={token}&acao=salvar&nome=Portal&endereco=https://p.example&em_uso=1"),
    );
    let package = |vendor: &str| {
        format!(
            "csrf={token}&acao=salvar&nome=Pacote&plataforma=1&fornecedor={vendor}&\
             conteudo=journals&escolha=whole&em_uso=1&publico=todos"
        )
    };
    all.done(&format!("{PACKAGES}/novo"), &package(""));
    let cost = format!("{PACKAGES}/1/custo");
    says(&all.get(&format!("{PACKAGES}/1")), &[&cost]);
    never(&sees.get(&format!("{PACKAGES}/1")), &[&cost]);
    assert_status(&sees.get(&cost), 403);
    let page = all.get(&cost);
    says(
        &page,
        &[
            "which vendor it is bought from",
            "no usage report of the platform yet",
        ],
    );
    all.done(
        &format!("{PACKAGES}/1"),
        &format!("{}&versao=1", package("1")),
    );
    says(
        &all.get(&cost),
        &["NF-e &#60;7&#62;", "Say which invoice paid"],
    );

    let form = |fields: &str| format!("csrf={token}&acao=juntar&nota=1&{fields}");
    for (fields, said) in [
        ("valor=1300&de=01/2025&ate=12/2025", "only 1,200.00 is left"),
        ("valor=&de=05/2025&ate=01/2025", "comes before the first"),
        ("valor=&de=ontem&ate=01/2025", "First month it pays for"),
        ("valor=muito&de=01/2025&ate=12/2025", "Amount"),
    ] {
        let refused = all.post(&cost, &form(fields));
        assert_status(&refused, 422);
        says(&refused, &[said, "data-warn-unsaved=\"typed\""]);
    }
    assert_status(
        &sees.post(&cost, &form("valor=&de=01/2025&ate=12/2025")),
        403,
    );
    let page = all.done(&cost, &form("valor=&de=01/2025&ate=12/2025"));
    says(
        &page,
        &[
            "now counts in the cost",
            "1,200.00",
            "from 01/2025 to 12/2025",
        ],
    );

    let file = format!("{PLATFORMS}/1/uso/arquivo");
    let report = "Report_ID,TR_J1\r\nRelease,5.1\r\nInstitution_Name,Biblioteca Exemplo\r\n\r\n\
                  Title,Online_ISSN,Metric_Type,Jan-2025,Feb-2025\r\n\
                  Revista Alfa,2345-6789,Unique_Item_Requests,30,20";
    assert_status(&send_file(&all, &file, &token, report), 303);
    all.done(&format!("{file}/1"), &format!("csrf={token}&acao=usar"));
    says(
        &all.get(&cost),
        &[
            "2025 (2 months)",
            "200.00",
            "<td>50</td>",
            "<strong>4.00</strong>",
            "all the uses of the platform are counted",
        ],
    );
    says(
        &all.get(&format!("{PACKAGES}/1/historico")),
        &["pays for the package with all that was left"],
    );
    let page = all.done(
        &cost,
        &format!("csrf={token}&acao=tirar&pagamento=1&numero=NF-e%20%3C7%3E"),
    );
    says(
        &page,
        &["no longer counts", "No invoice pays for this package"],
    );
    drop(server);
}
