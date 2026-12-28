// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing one property in many records through the server
//! (docs/specs/catalog/record-batches.md, items 26 to 33): what the page offers, the preview
//! that writes nothing, the change refused once a record moved, and the page of what was done.

use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, Instant};

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password, with_split_out};
use elzevir_domain::catalog::InstanceId;

use super::bin_pages::number;
use super::bin_period::choose;
use super::merge_pages::numbered;
use crate::{assert_status, library, open, request, sign_in, start, stock, submit};

const PAGE: &str = "/equipe/acervo/registros/lote";
const LIST: &str = "/equipe/acervo/registros/lotes";
const PREVIEW: &str = "/equipe/acervo/registros/lote/previa";

/// Correct the publisher "Garnier", which the fictitious records have.
const PUBLISHER: &str = r#""what":"instance.provisionActivity.agent","how":"replace","find":"Garnier","with":"Livraria Garnier","whole":true"#;

/// A cataloguer at the page, with the token its forms carry.
struct Cataloguer {
    address: SocketAddr,
    session: String,
    token: String,
}

impl Cataloguer {
    /// Signed in, with the page open on the records `which` names.
    fn at(address: SocketAddr, which: &str) -> Self {
        let session = sign_in(address, "cat");
        let url = format!("{PAGE}?{which}&what=instance.extent");
        let page = request(address, "GET", &url, &session, "");
        let token = between(&page, "data-csrf=\"", "\"").to_owned();
        Self {
            address,
            session,
            token,
        }
    }

    fn get(&self, path: &str) -> String {
        request(self.address, "GET", path, &self.session, "")
    }

    fn post(&self, path: &str, body: &str) -> String {
        let headers = format!(
            "{}Content-Type: application/json\r\nX-Elzevir-Csrf: {}\r\n",
            self.session, self.token
        );
        request(self.address, "POST", path, &headers, body)
    }

    /// What `asked` would do to the records `which` names.
    fn preview(&self, which: &str, asked: &str) -> String {
        self.post(PREVIEW, &format!("{{\"which\":\"{which}\",{asked}}}"))
    }

    /// The button of `preview`: the change with the records it counted.
    fn confirm(&self, which: &str, asked: &str, preview: &str) -> String {
        let seen = between(preview, "data-seen=\"", "\"").replace("&#34;", "\"");
        let body = format!("{{\"which\":\"{which}\",{asked},\"seen\":{seen}}}");
        self.post(PAGE, &body)
    }

    /// The page of the batch that `done` made.
    fn result(&self, done: &str) -> String {
        assert_status(done, 200);
        self.get(between(done, "\"url\":\"", "\""))
    }
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let after = text.split_once(start).unwrap().1;
    after.split_once(end).unwrap().0
}

fn says(page: &str, texts: &[&str]) {
    for said in texts {
        assert!(page.contains(said), "{said}: {page}");
    }
}

/// Two records of the publisher "Garnier": their Instances, and the heads that name them.
fn two(data: &Path) -> ([i64; 2], String) {
    library(data);
    stock(data);
    let InstanceId(one) = numbered(data, "0002", &["978-85-7326-000-7"]);
    let InstanceId(other) = numbered(data, "0003", &["978-85-7326-001-4"]);
    let heads = [one, other].map(|instance| {
        let sql = format!("SELECT work_id FROM instances WHERE id = {instance}");
        format!("head=w{}", number(data, &sql))
    });
    ([one, other], heads.join("&"))
}

fn version(data: &Path, instance: i64) -> i64 {
    let sql = format!("SELECT row_version FROM instances WHERE id = {instance}");
    number(data, &sql)
}

#[test]
fn a_property_changes_in_many_records_only_as_the_preview_said() {
    let data = tempfile::tempdir().unwrap();
    let ([one, other], which) = two(data.path());
    let (server, address) = start(data.path());
    let cat = Cataloguer::at(address, &which);

    says(
        &cat.get(&format!("{PAGE}?{which}")),
        &[
            "<strong>2 Works</strong>, <strong>2 Instances</strong>",
            "value=\"instance.provisionActivity.agent\"",
            "value=\"work.subject\"",
            "value=\"instance.shown\"",
        ],
    );
    let what = format!("{PAGE}?{which}&what=instance.provisionActivity.agent&how=replace");
    says(&cat.get(&what), &["data-text=\"find\""]);

    // The preview says what would change, and writes nothing.
    let (first, second) = (version(data.path(), one), version(data.path(), other));
    let preview = cat.preview(&which, PUBLISHER);
    assert_status(&preview, 200);
    says(
        &preview,
        &[
            "2 records will change",
            "Change 2 records",
            "<td>Garnier</td><td>Livraria Garnier</td>",
        ],
    );
    assert_eq!(version(data.path(), one), first);

    // One of the two changes meanwhile: the button writes nothing and the count comes again.
    let only = which.split_once('&').unwrap().1;
    let extent = r#""what":"instance.extent","how":"add","values":[{"Extent":"256 p."}]"#;
    let done = cat.confirm(only, extent, &cat.preview(only, extent));
    says(&cat.result(&done), &["1 record changed"]);
    let refused = cat.confirm(&which, PUBLISHER, &preview);
    assert_status(&refused, 409);
    says(&refused, &["Nothing was changed", "Change 2 records"]);
    assert_eq!(version(data.path(), one), first);

    // Confirmed on the new count, both change, and the page of the batch says so.
    let done = cat.confirm(&which, PUBLISHER, &refused);
    says(
        &cat.result(&done),
        &["2 records changed", "By cat, on", "“Livraria Garnier”"],
    );
    assert_eq!(version(data.path(), one), first + 1);
    assert_eq!(version(data.path(), other), second + 2);
    let history = cat.get(&format!("/equipe/acervo/instancia/{one}/historico"));
    says(&history, &["Changed in batch 2"]);

    // Asked again, nothing is left to change, and there is no button.
    let again = cat.preview(&which, PUBLISHER);
    says(&again, &["No record will change", "2 are already right"]);
    assert!(!again.contains("record-batch-do"), "{again}");

    // A record with another value is left out, and the page of the batch names it.
    let other_extent = r#""what":"instance.extent","how":"add","values":[{"Extent":"300 p."}]"#;
    let preview = cat.preview(&which, other_extent);
    says(&preview, &["Change 1 record<", "1 is left out"]);
    let done = cat.confirm(&which, other_extent, &preview);
    says(
        &cat.result(&done),
        &["1 record changed", "It already had another value"],
    );
    drop(server);
    open(data.path()).shutdown().unwrap();
}

#[test]
fn the_records_come_from_a_search_or_a_list_and_what_is_no_change_is_refused() {
    let data = tempfile::tempdir().unwrap();
    let ([one, _], which) = two(data.path());
    let (server, address) = start(data.path());
    let cat = Cataloguer::at(address, &which);

    // With no record, the page says how to choose them.
    says(&cat.get(PAGE), &["No record was chosen"]);
    let none = cat.preview("", PUBLISHER);
    assert_status(&none, 422);
    says(&none, &["No record was chosen"]);

    // Everything a search found, and only that: one of the two gets a word of its own, which
    // the index has a moment later.
    let first = which.split_once('&').unwrap().0;
    let done = cat.confirm(first, PUBLISHER, &cat.preview(first, PUBLISHER));
    says(&cat.result(&done), &["1 record changed"]);
    let url = format!("{PAGE}?q=livraria&busca=1");
    let one_found = "<strong>1 Work</strong>, <strong>1 Instance</strong>";
    let deadline = Instant::now() + Duration::from_secs(30);
    while !cat.get(&url).contains(one_found) {
        assert!(Instant::now() < deadline, "{}", cat.get(&url));
        std::thread::sleep(Duration::from_millis(50));
    }
    let found = cat.get("/equipe/acervo?q=livraria");
    says(&found, &["Change a property in all", "&#38;busca=1\""]);
    // The whole catalog is no choice of records.
    let all = cat.get("/equipe/acervo");
    assert!(!all.contains("Change a property in all"), "{all}");

    // A saved list, with the same offer.
    let heads = which.replace("head=", "\"").replace('&', "\",") + "\"";
    let list = format!("{{\"action\":\"create\",\"heads\":[{heads}],\"name\":\"Garnier\"}}");
    let list = cat.post("/equipe/acervo/listas", &list);
    assert_status(&list, 200);
    let list = format!(
        "list=s{}",
        between(&list, "\"list\":", ",").trim_end_matches('}')
    );
    let shown = cat.get(&format!("/equipe/acervo?{list}"));
    says(&shown, &["Change a property in all"]);
    let hide = r#""what":"instance.shown","how":"hide""#;
    let whole = format!("{list}&busca=1");
    let preview = cat.preview(&whole, hide);
    says(&preview, &["Change 2 records", "Hidden from the public"]);
    says(
        &cat.result(&cat.confirm(&whole, hide, &preview)),
        &["2 records changed"],
    );
    let hidden = format!("SELECT opac_hidden FROM instances WHERE id = {one}");
    assert_eq!(number(data.path(), &hidden), 1);

    for (asked, said) in [
        (
            r#""what":"instance.extent","how":"add""#,
            "Fill in the value first",
        ),
        (
            r#""what":"item.barcode","how":"add""#,
            "Choose the property",
        ),
        (
            r#""what":"instance.title","how":"set","values":[{"Title":"X"}]"#,
            "only the text",
        ),
        (
            r#""what":"instance.extent","how":"replace","find":"a","with":"a""#,
            "nothing would change",
        ),
    ] {
        let refused = cat.preview(&which, asked);
        assert_status(&refused, 422);
        says(&refused, &[said]);
    }
    assert_status(&cat.get(&format!("{PAGE}/999")), 404);

    // Without the permission or the token, nothing.
    let desk = sign_in(address, "cir");
    let html = format!("{desk}Accept: text/html\r\n");
    for path in [format!("{PAGE}?{which}"), format!("{PAGE}/1")] {
        assert_status(&request(address, "GET", &path, &html, ""), 403);
    }
    let forged = Cataloguer {
        token: "outro".to_owned(),
        ..cat
    };
    assert_status(&forged.preview(&which, hide), 403);
    drop(server);
    open(data.path()).shutdown().unwrap();
}

#[test]
fn a_batch_is_found_in_the_list_and_undone_by_its_number() {
    let data = tempfile::tempdir().unwrap();
    let ([one, other], which) = two(data.path());
    let (server, address) = start(data.path());
    let cat = Cataloguer::at(address, &which);
    says(&cat.get(LIST), &["No batch yet"]);
    cat.confirm(&which, PUBLISHER, &cat.preview(&which, PUBLISHER));
    // One of the two is corrected by hand afterwards.
    let only = which.split_once('&').unwrap().1;
    let by_hand = PUBLISHER
        .replace("Garnier\",\"with", "Livraria Garnier\",\"with")
        .replace("\"with\":\"Livraria Garnier", "\"with\":\"B. L. Garnier");
    cat.confirm(only, &by_hand, &cat.preview(only, &by_hand));

    says(
        &cat.get(LIST),
        &[
            "2 batches",
            "2 of 2 records changed",
            "1 of 1 records changed",
        ],
    );
    let batch = format!("{PAGE}/1");
    says(&cat.get(&batch), &["Undo this batch…"]);
    let undoing = format!("{batch}/desfazer");
    let page = cat.get(&undoing);
    says(
        &page,
        &[
            "Undo batch 1",
            "1 record goes back",
            "Undo in 1 record<",
            "Someone changed it in the meantime",
        ],
    );
    let press = |token: &str| {
        let form = "Content-Type: application/x-www-form-urlencoded\r\n";
        let headers = format!("{}{form}", cat.session);
        let body = format!("csrf={token}");
        crate::send(address, "POST", &undoing, &headers, &body)
    };
    assert_status(&press("outro"), 403);
    let (first, second) = (version(data.path(), one), version(data.path(), other));
    let done = press(crate::csrf(&page));
    assert_status(&done, 303);
    assert!(done.contains(&format!("location: {batch}\r\n")), "{done}");
    assert_eq!(version(data.path(), one), first + 1);
    assert_eq!(version(data.path(), other), second);
    let page = cat.get(&batch);
    says(
        &page,
        &[
            "Undone by cat, on",
            "1 record went back",
            "Records that stayed",
        ],
    );
    assert!(!page.contains("Undo this batch"), "{page}");
    // Asked again, there is nothing: the page of the batch says it was undone.
    assert_status(&cat.get(&undoing), 303);
    assert_status(&press(&cat.token), 303);
    says(
        &cat.get(LIST),
        &["the newest first", "Undone; 2 of 2 records had changed"],
    );
    let history = cat.get(&format!("/equipe/acervo/instancia/{one}/historico"));
    says(&history, &["Undid batch 1", "Changed in batch 1"]);

    // The second batch goes back whole, and one with nothing that can go back has no button.
    let page = cat.get(&format!("{PAGE}/2/desfazer"));
    says(&page, &["Undo in 1 record<"]);
    let desk = format!("{}Accept: text/html\r\n", sign_in(address, "cir"));
    for path in [LIST, &undoing] {
        assert_status(&request(address, "GET", path, &desk, ""), 403);
    }
    assert_status(&cat.get(&format!("{PAGE}/999/desfazer")), 404);
    drop(server);
    open(data.path()).shutdown().unwrap();
}

#[test]
fn a_change_is_kept_as_a_template_and_used_with_other_records() {
    const TEMPLATES: &str = "/equipe/acervo/registros/modelos";
    let data = tempfile::tempdir().unwrap();
    let (_, which) = two(data.path());
    let (server, address) = start(data.path());
    let cat = Cataloguer::at(address, &which);
    let (first, second) = which.split_once('&').unwrap();
    says(&cat.get(TEMPLATES), &["No template yet"]);
    says(&cat.preview(first, PUBLISHER), &["Save as a template…"]);

    let save = |asked: &str, name: &str| {
        let body = format!("{{\"which\":\"{first}\",{asked},\"name\":\"{name}\"}}");
        cat.post(TEMPLATES, &body)
    };
    let saved = save(PUBLISHER, "Garnier");
    assert_status(&saved, 200);
    says(&saved, &["Template saved."]);
    // The name is of one: the refusal says what the other does, and offers to replace it.
    let other = PUBLISHER.replace("Livraria Garnier", "B. L. Garnier");
    let taken = save(&other, "GARNIER");
    assert_status(&taken, 409);
    says(
        &taken,
        &[
            "There is a template “Garnier” already.",
            "Livraria Garnier",
            "By cat, on",
            "data-template=\"1\" data-version=\"1\"",
        ],
    );
    assert_status(&save(PUBLISHER, " "), 422);

    // Used with the other record: the same preview, and nothing written before the button.
    let page = cat.get(&format!("{PAGE}?{second}"));
    says(
        &page,
        &["Use a template", "<option value=\"1\">Garnier</option>"],
    );
    let page = cat.get(&format!("{PAGE}?{second}&modelo=1"));
    says(&page, &["data-template=\"1\"", "Livraria Garnier"]);
    let using = "\"template\":1";
    let preview = cat.preview(second, using);
    says(&preview, &["1 record will change", "Livraria Garnier"]);
    assert!(!preview.contains("Save as a template"), "{preview}");
    let page = cat.result(&cat.confirm(second, using, &preview));
    says(&page, &["1 record changed"]);

    // Renamed and deleted from the list, never over what someone wrote since.
    let manage = |version: i64, action: &str| {
        let headers = format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            cat.session
        );
        let body = format!("csrf={}&versao={version}&{action}", cat.token);
        let path = format!("{TEMPLATES}/1");
        request(address, "POST", &path, &headers, &body)
    };
    assert_status(&manage(1, "acao=renomear&nome=Livraria"), 303);
    says(&cat.get(TEMPLATES), &["Livraria</th>", "1 template"]);
    let stale = manage(1, "acao=apagar");
    assert_status(&stale, 409);
    says(&stale, &["Someone changed this template", "Livraria</th>"]);
    assert_status(&manage(2, "acao=apagar"), 303);
    says(&cat.get(TEMPLATES), &["No template yet"]);
    let gone = cat.preview(second, using);
    assert_status(&gone, 422);
    says(&gone, &["This template is no longer there"]);

    let desk = sign_in(address, "cir");
    let html = format!("{desk}Accept: text/html\r\n");
    assert_status(&request(address, "GET", TEMPLATES, &html, ""), 403);
    drop(server);
    open(data.path()).shutdown().unwrap();
}

#[test]
fn what_a_batch_keeps_goes_with_what_is_past_the_period_of_the_bin() {
    const PAST: &str = "/equipe/acervo/lixeira/fora-do-prazo";
    let data = tempfile::tempdir().unwrap();
    let (_, which) = two(data.path());
    let store = open(data.path());
    let permissions = [
        Permission::StaffInterface,
        Permission::CatalogPolicy,
        Permission::PurgeBin,
    ];
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "fim".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: with_split_out(permissions.into()),
        }),
    );
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let cat = Cataloguer::at(address, &which);
    cat.confirm(&which, PUBLISHER, &cat.preview(&which, PUBLISHER));
    let batch = format!("{PAGE}/1");
    assert!(!cat.get(&batch).contains("lasts as long as the bin"));
    let fim = sign_in(address, "fim");
    choose(address, &fim, "guarda=dias&dias=30&acao=salvar");
    says(
        &cat.get(&batch),
        &["What is kept to undo it lasts as long as the bin: 30 days."],
    );
    // Within the period there is nothing to empty.
    let past = |session: &str| request(address, "GET", PAST, session, "");
    assert!(!past(&fim).contains("name=\"ate\""));

    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch("UPDATE operation_batches SET started_at = started_at - 40 * 86400;")
        .unwrap();
    let bin = request(address, "GET", "/equipe/acervo/lixeira", &fim, "");
    says(
        &bin,
        &["1 change in many records or import is past it too.", PAST],
    );
    let shown = past(&fim);
    says(
        &shown,
        &[
            "1 change in many records or import is past the period too. Afterwards it can no longer be undone",
        ],
    );
    // Who may not open the list of batches gets no link to it.
    assert!(!shown.contains(LIST), "{shown}");
    let form = "Content-Type: application/x-www-form-urlencoded\r\n";
    let until = between(&shown, "name=\"ate\" value=\"", "\"");
    let body = format!("csrf={}&ate={until}", crate::csrf(&shown));
    let done = request(address, "POST", PAST, &format!("{fim}{form}"), &body);
    says(
        &done,
        &["1 change in many records or import can no longer be undone."],
    );
    assert!(!done.contains("name=\"ate\""), "{done}");

    let page = cat.get(&batch);
    says(
        &page,
        &[
            "2 records changed",
            "What was kept to undo it was deleted for good on",
        ],
    );
    assert!(!page.contains("Undo this batch"), "{page}");
    says(
        &cat.get(&format!("{batch}/desfazer")),
        &["No record of this batch can go back."],
    );
    drop(server);
    open(data.path()).shutdown().unwrap();
}
