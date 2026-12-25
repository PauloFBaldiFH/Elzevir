// SPDX-License-Identifier: GPL-3.0-or-later
//! The documents of a basket and of an invoice, through the running server
//! (docs/specs/acquisitions/purchase-documents.md; evolution roadmap item W4-14).

use super::*;
use elzevir_app::invoices::{InvoiceCommand, InvoiceHeader, InvoiceId, InvoiceOutput, Invoices};
use elzevir_domain::acquisitions::invoice::InvoiceDraft;

mod fields;

const PDF: &[u8] = b"%PDF-1.7\n<script>fictional()</script>\n\xe2\x28\xa1\0end";

/// Sends `bytes` named `name` to `page`, and answers with the whole response.
fn attach(
    address: SocketAddr,
    session: &str,
    page: &str,
    token: &str,
    (name, bytes): (&str, &[u8]),
    description: &str,
) -> String {
    const BOUNDARY: &str = "elzevir-test-boundary";
    let mut form = Vec::new();
    write!(
        form,
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{token}\r\n\
         --{BOUNDARY}\r\nContent-Disposition: form-data; name=\"descricao\"\r\n\r\n{description}\r\n\
         --{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\
         Content-Type: text/html\r\n\r\n"
    )
    .unwrap();
    form.extend_from_slice(bytes);
    write!(form, "\r\n--{BOUNDARY}--\r\n").unwrap();
    let headers = format!(
        "{session}Content-Type: multipart/form-data; boundary={BOUNDARY}\r\nContent-Length: {}\r\n",
        form.len()
    );
    String::from_utf8(raw(address, "POST", page, &headers, &form)).unwrap()
}

/// A request whose answer may be any bytes.
fn raw(address: SocketAddr, method: &str, path: &str, headers: &str, form: &[u8]) -> Vec<u8> {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.0\r\nHost: localhost\r\n{headers}\r\n"
    )
    .unwrap();
    stream.write_all(form).unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    answer
}

/// The head and the bytes of a download.
fn download(address: SocketAddr, session: &str, path: &str) -> (String, Vec<u8>) {
    let answer = raw(address, "GET", path, session, b"");
    let end = answer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap();
    let (head, bytes) = answer.split_at(end);
    (
        String::from_utf8(head.to_vec()).unwrap().to_lowercase(),
        bytes.iter().skip(4).copied().collect(),
    )
}

/// The address of the first document on `page`.
fn first(page: &str, list: &str) -> String {
    let (_, rest) = page.split_once(&format!("href=\"{list}/")).unwrap();
    format!("{list}/{}", rest.split_once('"').unwrap().0)
}

/// Two invoices of the buyer's vendor and the accounts the steps need, before the server
/// starts.
fn invoices(data: &Path) -> (InvoiceId, InvoiceId) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let clerk = account(&store, "notas", Permission::Invoices);
    account(&store, "apaga", Permission::DeleteInvoices);
    account(&store, "junta", Permission::MergeInvoices);
    let vendor = store
        .baskets(elzevir_app::vendors::VendorId(1))
        .map(|_| elzevir_app::vendors::VendorId(1))
        .unwrap();
    let add = |number: &str| {
        let saved = store
            .change_invoices(
                clerk,
                InvoiceCommand::Add {
                    vendor,
                    header: InvoiceHeader {
                        invoice: InvoiceDraft {
                            number: number.to_owned(),
                            ..InvoiceDraft::default()
                        },
                        shipping_fund: None,
                    },
                },
            )
            .unwrap();
        let InvoiceOutput::Saved { id, .. } = saved else {
            panic!("expected an invoice, got {saved:?}")
        };
        id
    };
    let made = (add("NF-1"), add("NF-2"));
    store.shutdown().unwrap();
    made
}

#[test]
fn a_document_is_attached_saved_and_deleted() {
    let data = tempfile::tempdir().unwrap();
    let (basket, _) = library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let page = format!("/equipe/aquisicao/cestas/{}", basket.0);
    let list = format!("{page}/documentos");
    assert!(get(address, &buyer, &page).contains(&format!("<a href=\"{list}\">Documents</a>")));
    let empty = get(address, &buyer, &list);
    assert_status(&empty, 200);
    assert!(empty.contains("No document yet."), "{empty}");
    let token = csrf(body(&empty));

    let sent = attach(
        address,
        &buyer,
        &list,
        &token,
        (r"C:\\papers\\empenho &amp; nota.pdf", PDF),
        "Empenho <1>",
    );
    assert_eq!(location(&sent), format!("{list}?anexado=1"), "{sent}");
    let shown = get(address, &buyer, &format!("{list}?anexado=1"));
    assert!(shown.contains("Document attached."), "{shown}");
    assert!(shown.contains("Empenho &#60;1&#62;"), "{shown}");
    assert!(shown.contains(", compras</td>"), "who attached it: {shown}");
    assert!(get(address, &buyer, &page).contains("Documents (1)"));

    // It comes back byte for byte, to be saved and never run.
    let file = first(&shown, &list);
    let (head, bytes) = download(address, &buyer, &file);
    assert_eq!(bytes, PDF);
    for said in [
        "content-type: application/octet-stream",
        "content-disposition: attachment; filename*=utf-8''empenho",
        "x-content-type-options: nosniff",
        "content-security-policy: sandbox; default-src 'none'",
        "cache-control: no-store",
    ] {
        assert!(head.contains(said), "{said} in {head}");
    }

    // The History of the basket says it, without the file's name.
    let history = get(address, &buyer, &format!("{page}/historico"));
    assert!(history.contains("Document attached"), "{history}");
    assert!(!history.contains("empenho &"), "{history}");
    let log: String = rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT group_concat(command) FROM audit_log WHERE kind LIKE 'acquisitions.%document'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!log.contains("Empenho"), "{log}");

    // A basket with a document is not deleted; without it, the page offers to go on.
    let gone = post(
        address,
        &buyer,
        &format!("{file}/apagar"),
        &[("csrf", &token)],
    );
    assert_eq!(location(&gone), format!("{list}?apagado=1"), "{gone}");
    assert_eq!(
        download(address, &buyer, &file).0.lines().next(),
        Some("http/1.0 404 not found")
    );
    let again = post(
        address,
        &buyer,
        &format!("{file}/apagar"),
        &[("csrf", &token)],
    );
    assert_status(&again, 422);
    assert!(
        again.contains("This document is no longer here."),
        "{again}"
    );
}

#[test]
fn a_file_that_does_not_fit_is_refused_with_what_to_do() {
    let data = tempfile::tempdir().unwrap();
    let (basket, _) = library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let list = format!("/equipe/aquisicao/cestas/{}/documentos", basket.0);
    let token = csrf(body(&get(address, &buyer, &list)));
    let refused = |file: (&str, &[u8]), description: &str, said: &str| {
        let page = attach(address, &buyer, &list, &token, file, description);
        assert_status(&page, 422);
        assert!(page.contains(said), "{said} in {page}");
        page
    };
    let kept = refused(
        ("page.html", b"<html>"),
        "Ata",
        "This type of file is not accepted.",
    );
    assert!(
        kept.contains("value=\"Ata\""),
        "what was typed stays: {kept}"
    );
    refused(("nota.pdf", b"<html>"), "", "is not what its name says");
    refused(("nota.pdf", b""), "", "the file is empty");
    refused(("", b""), "", "the file is empty");
    refused(("nota.pdf", PDF), &"x".repeat(256), "up to 255 characters");
    let mut large = PDF.to_vec();
    large.resize(20 * 1024 * 1024 + 1, 0);
    refused(("nota.pdf", &large), "", "The file is over 20 MB.");
    // The very limit fits.
    large.truncate(20 * 1024 * 1024);
    assert_status(
        &attach(address, &buyer, &list, &token, ("nota.pdf", &large), ""),
        303,
    );
    refused(
        ("outra.pdf", &large),
        "",
        "This very file is already on the list.",
    );
    assert_status(
        &attach(address, &buyer, &list, "wrong", ("nota.pdf", PDF), ""),
        403,
    );

    // A file changed on the disk is not handed over as if it were the one attached.
    let file = first(&get(address, &buyer, &list), &list);
    let objects = data.path().join("repository/objects/sha256");
    let mut place = objects;
    while place.is_dir() {
        place = std::fs::read_dir(&place)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
    }
    std::fs::write(&place, b"other").unwrap();
    let damaged = get(address, &buyer, &file);
    assert_status(&damaged, 422);
    assert!(damaged.contains("missing or damaged"), "{damaged}");
}

#[test]
fn no_address_opens_a_document_without_the_permission() {
    let data = tempfile::tempdir().unwrap();
    let (basket, _) = library(data.path());
    let (invoice, _) = invoices(data.path());
    let (_server, address) = start(data.path());
    let list = format!("/equipe/aquisicao/cestas/{}/documentos", basket.0);
    let papers = format!("/equipe/aquisicao/notas-fiscais/{}/documentos", invoice.0);
    let (buyer, clerk) = (sign_in(address, "compras"), sign_in(address, "notas"));
    let token = csrf(body(&get(address, &buyer, &list)));
    assert_status(
        &attach(address, &buyer, &list, &token, ("nota.pdf", PDF), ""),
        303,
    );
    let clerk_token = csrf(body(&get(address, &clerk, &papers)));
    assert_status(
        &attach(
            address,
            &clerk,
            &papers,
            &clerk_token,
            ("nota.pdf", PDF),
            "",
        ),
        303,
    );
    let of_basket = first(&get(address, &buyer, &list), &list);
    let of_invoice = first(&get(address, &clerk, &papers), &papers);
    let without_it = |session: &str, path: &str, status: &str| {
        let (head, bytes) = download(address, session, path);
        assert!(
            head.starts_with(&format!("http/1.0 {status}")),
            "{path}: {head}"
        );
        assert!(!bytes.windows(5).any(|window| window == b"%PDF-"), "{path}");
        head
    };

    // Nobody signed in: the sign-in page, and never the file.
    for path in [&of_basket, &of_invoice, &list, &papers] {
        assert!(without_it("", path, "303").contains("location: /equipe/login"));
    }
    // Signed in without a permission of the acquisitions.
    let cataloguer = sign_in(address, "cat");
    for path in [&of_basket, &of_invoice, &list, &papers] {
        without_it(&cataloguer, path, "403");
    }
    // The invoices' clerk does not see baskets.
    without_it(&clerk, &of_basket, "403");
    // A document answers only at its own basket or invoice.
    let (number, other) = (
        of_basket.rsplit_once('/').unwrap().1,
        of_invoice.rsplit_once('/').unwrap().1,
    );
    without_it(&buyer, &format!("{papers}/{number}"), "404");
    without_it(&buyer, &format!("{list}/{other}"), "404");

    // The portal knows nothing of it, neither by number nor by the name of its bytes.
    let hash: String = rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT lower(hex(object_hash)) FROM purchase_files LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    for session in ["", buyer.as_str()] {
        for path in [
            format!("/repository/{number}"),
            format!("/repository/1/files/{number}/versions/1"),
            format!("/repository/{hash}"),
            format!("/repository/{hash}/files/{hash}/versions/1"),
            format!("/repository/objects/sha256/{hash}"),
            format!("/api/v1/repository/{hash}"),
        ] {
            without_it(session, &path, "404");
        }
    }

    // A colleague who does not manage the basket reads and does not change.
    let colleague = sign_in(address, "colega");
    let seen = get(address, &colleague, &list);
    assert_status(&seen, 200);
    assert!(!seen.contains("Attach a document"), "{seen}");
    assert_eq!(download(address, &colleague, &of_basket).1, PDF);
    let own = csrf(body(&get(address, &colleague, "/equipe")));
    assert_status(
        &attach(address, &colleague, &list, &own, ("b.txt", b"b"), ""),
        403,
    );
    assert_status(
        &post(
            address,
            &colleague,
            &format!("{of_basket}/apagar"),
            &[("csrf", &own)],
        ),
        403,
    );
}

#[test]
fn an_invoice_keeps_its_documents_closed_merged_and_until_they_are_deleted() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (stays, goes) = invoices(data.path());
    let page = |id: InvoiceId| format!("/equipe/aquisicao/notas-fiscais/{}", id.0);
    let list = |id: InvoiceId| format!("{}/documentos", page(id));
    {
        let (_server, address) = start(data.path());
        let clerk = sign_in(address, "notas");
        let token = csrf(body(&get(address, &clerk, &list(goes))));
        assert_status(
            &post(
                address,
                &clerk,
                &format!("{}/fechar", page(goes)),
                &[("csrf", &token), ("row_version", "1")],
            ),
            303,
        );
        // The paper of a closed invoice often comes later.
        assert_status(
            &attach(
                address,
                &clerk,
                &list(goes),
                &token,
                ("nota.xml", b"<nfe/>"),
                "NF-e",
            ),
            303,
        );
    }
    let store = ElzevirStore::open(
        &data.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let staff = |login: &str| {
        rusqlite::Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .query_row(
                "SELECT id FROM staff_accounts WHERE login = ?1",
                [login],
                |row| row.get(0).map(StaffId),
            )
            .unwrap()
    };
    let version = |id: InvoiceId| store.invoice(id).unwrap().unwrap().row_version;
    let delete = |id: InvoiceId| {
        store.change_invoices(
            staff("apaga"),
            InvoiceCommand::Delete {
                id,
                row_version: version(id),
            },
        )
    };
    assert_eq!(
        delete(goes).unwrap_err().to_string(),
        "the invoice has 1 documents"
    );
    store
        .change_invoices(
            staff("notas"),
            InvoiceCommand::Close {
                id: stays,
                row_version: version(stays),
                today: jiff::civil::date(2027, 3, 10),
            },
        )
        .unwrap();
    store
        .change_invoices(
            staff("junta"),
            InvoiceCommand::Merge {
                id: stays,
                row_version: version(stays),
                header: InvoiceHeader {
                    invoice: InvoiceDraft {
                        number: "NF-1".to_owned(),
                        ..InvoiceDraft::default()
                    },
                    shipping_fund: None,
                },
                others: vec![(goes, version(goes))],
            },
        )
        .unwrap();
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    let clerk = sign_in(address, "notas");
    let moved = get(address, &clerk, &list(stays));
    assert!(
        moved.contains("nota.xml") && moved.contains("NF-e"),
        "{moved}"
    );
}
