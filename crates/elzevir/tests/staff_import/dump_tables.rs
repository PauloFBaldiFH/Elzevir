// SPDX-License-Identifier: GPL-3.0-or-later
//! The tables of a dump on the staff screen (ADR 0047, delivery 6a.2; spec
//! `universal-import-v4.md`, "Tables of a dump as members (6a)"). Every row
//! is fictional.
use super::*;

#[path = "../isis_base/mod.rs"]
mod isis_base;

const DUMP: &str = "-- MySQL dump 10.13
CREATE TABLE `leitores` (`id` int NOT NULL, `nome` text, `senha` text);
INSERT INTO `leitores` VALUES (1,'Lima Ficticia','hash-da-senha');
CREATE TABLE `obras` (`id` int NOT NULL, `titulo` text, `visto` datetime);
INSERT INTO `obras` VALUES (1,'Dom Casmurro, romance',NOW()),(2,'Iracema',NOW());
";

fn cli(data: &Path, step: &str, rest: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", step, "--data-dir"])
        .arg(data)
        .args(["--operator", "2"])
        .args(rest)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// Stages `files` as one set of bia's and gives its batch.
fn stage(data: &Path, files: &[(&str, impl AsRef<[u8]>)]) -> String {
    let paths: Vec<_> = files
        .iter()
        .map(|(name, text)| {
            let path = data.join(name);
            std::fs::write(&path, text).unwrap();
            path.to_str().unwrap().to_owned()
        })
        .collect();
    let mut args = vec!["--origin", "test-library"];
    args.extend(paths.iter().map(String::as_str));
    let staged = cli(data, "stage-set", &args);
    staged.split_whitespace().nth(1).unwrap().to_owned()
}

fn get(address: SocketAddr, cookie: &str, url: &str) -> String {
    request(address, "GET", url, &format!("Cookie: {cookie}\r\n"), "")
}

#[test]
fn staff_choose_tables_and_columns_of_a_dump_and_then_delete_the_dump() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let dump = stage(
        dir.path(),
        &[("sistema.sql", DUMP), ("notas.csv", "a,b\n1,2\n")],
    );
    let (_server, address) = start(dir.path());
    let bia = sign_in(address, "bia");
    let t = elzevir_web_templates::I18n::english().unwrap();

    // The set offers its file that may be a dump, and not the table beside it.
    let set = format!("{IMPORT}/{dump}");
    let page = get(address, &bia, &set);
    let route = format!("{set}/tabelas");
    assert!(page.contains(&format!("<form method=\"get\" action=\"{route}\">")));
    assert!(page.contains("<option value=\"1\">1 · sistema.sql</option></select>"));
    let token = csrf(&page);

    let listing = get(address, &bia, &format!("{route}?member=1"));
    assert_status(&listing, 200);
    assert_eq!(header(&listing, "cache-control"), "no-store");
    assert!(listing.contains("Tables in the dump: 2"));
    assert!(listing.contains("name=\"table\" value=\"obras\"> obras"));
    assert!(listing.contains("name=\"leave:leitores\" value=\"senha\"> senha"));
    for value in ["Casmurro", "Lima", "hash-da-senha"] {
        assert!(!listing.contains(value), "{value}");
    }

    let post = |rest: &str| {
        let body = format!("csrf={token}&revision=1&member=1{rest}");
        form(address, &route, &bia, &body)
    };
    let nothing = post("&leave%3Aobras=visto");
    assert_status(&nothing, 422);
    assert!(nothing.contains(&t.get("import-dump-choose")));
    assert!(nothing.contains("name=\"leave:obras\" value=\"visto\" checked>"));

    // A refusal names the place and gives the choices back.
    let refused = post("&table=obras&table=leitores&leave%3Aleitores=senha");
    assert_status(&refused, 422);
    assert!(refused.contains(&t.get("import-dump-refused")));
    assert!(refused.contains("table obras, column visto, row 1"));
    assert!(refused.contains("data-warn-unsaved=\"typed\""));
    assert!(refused.contains("value=\"obras\" checked>"));
    assert!(refused.contains("value=\"senha\" checked>"));
    assert!(!refused.contains("Casmurro") && !refused.contains("hash-da-senha"));

    let made = post("&table=obras&leave%3Aobras=visto&leave%3Aleitores=senha");
    assert_status(&made, 303);
    let place = header(&made, "location");
    let (new, query) = place.split_once('?').unwrap();
    assert_eq!(query, format!("dump={dump}"));
    let page = get(address, &bia, place);
    assert_status(&page, 200);
    assert!(page.contains("sistema.sql › obras"));
    assert!(!page.contains("leitores</td>"));
    // Its own tables are no dump, so only the removal is offered.
    assert!(!page.contains(&format!("action=\"{new}/tabelas\"")));
    assert!(page.contains(&t.get("import-dump-kept")));
    assert!(page.contains("<li>sistema.sql</li><li>notas.csv</li>"));

    // The command line writes the same bytes for the same choice.
    let same = cli(
        dir.path(),
        "table-set",
        &[
            &dump,
            "1",
            "--member",
            "1",
            "obras",
            "--leave-out",
            "obras.visto",
        ],
    );
    let (_, manifest) = same.split_once('\n').unwrap();
    let manifest: serde_json::Value = serde_json::from_str(manifest.trim()).unwrap();
    assert!(page.contains(manifest["members"][0]["sha256"].as_str().unwrap()));

    let erase = |dump: &str, revision: u64| {
        let body = format!("csrf={token}&dump={dump}&revision={revision}");
        form(address, &format!("{new}/tabelas/apagar-dump"), &bia, &body)
    };
    // Only the dump these tables came from can go this way.
    let other = stage(
        dir.path(),
        &[("outro.sql", "CREATE TABLE `x` (`a` int);\n")],
    );
    assert_status(&erase(&other, 1), 404);
    assert_status(&get(address, &bia, &format!("{IMPORT}/{other}")), 200);
    let offered = get(address, &bia, &format!("{new}?dump={other}"));
    assert!(!offered.contains(&t.get("import-dump-kept")));
    assert_status(&erase(&dump, 9), 409);
    let erased = erase(&dump, 1);
    assert_status(&erased, 303);
    assert_eq!(header(&erased, "location"), new);
    assert_status(&get(address, &bia, &set), 404);
    let page = get(address, &bia, new);
    assert_status(&page, 200);
    assert!(!page.contains(&t.get("import-dump-kept")));
}

#[test]
fn dump_tables_keep_the_permission_revision_and_class_of_their_set() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let dump = stage(
        dir.path(),
        &[("sistema.sql", DUMP), ("texto.txt", "nada\n")],
    );
    let (_server, address) = start(dir.path());
    let bia = sign_in(address, "bia");
    let ana = sign_in(address, "ana");
    let t = elzevir_web_templates::I18n::english().unwrap();
    let route = format!("{IMPORT}/{dump}/tabelas");
    let page = get(address, &bia, &format!("{IMPORT}/{dump}"));
    let token = csrf(&page);

    let home = get(address, &ana, IMPORT);
    let choice = |token: &str, revision: u64, rest: &str| {
        format!("csrf={token}&revision={revision}&member=1&table=leitores{rest}")
    };
    assert_status(&get(address, &ana, &format!("{route}?member=1")), 404);
    let other = form(address, &route, &ana, &choice(csrf(&home), 1, ""));
    assert_status(&other, 403);
    assert_status(&form(address, &route, &bia, &choice("x", 1, "")), 403);
    assert_status(&form(address, &route, &bia, &choice(token, 2, "")), 409);
    let unknown = form(address, &route, &bia, &choice(token, 1, "&table=nada"));
    assert_status(&unknown, 422);
    assert!(unknown.contains("the dump has no table nada"));
    let many: Vec<_> = (0..64).map(|n| format!("&table=t{n}")).collect();
    let many = form(address, &route, &bia, &choice(token, 1, &many.concat()));
    assert_status(&many, 422);
    assert!(many.contains(&t.get("import-dump-too-many")));

    // A file no reader takes says so, with the way back to its set.
    let unread = get(address, &bia, &format!("{route}?member=2"));
    assert_status(&unread, 422);
    assert!(unread.contains(&t.get("import-dump-unread")));
    assert!(unread.contains(&format!("href=\"{IMPORT}/{dump}\"")));

    // Tables of a dump captured for patrons stay in a set for patrons.
    let patrons = "/equipe/importar/leitores";
    let body = format!(
        "--B\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{token}\r\n--B\r\nContent-Disposition: form-data; name=\"origin\"\r\n\r\ntest-library\r\n--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"sistema.sql\"\r\n\r\n{DUMP}\r\n--B--\r\n"
    );
    let headers = format!("Cookie: {bia}\r\nContent-Type: multipart/form-data; boundary=B\r\n");
    let staged = request(address, "POST", patrons, &headers, &body);
    assert_status(&staged, 303);
    let set = header(&staged, "location");
    let id = set.strip_prefix(&format!("{patrons}/")).unwrap();
    let route = format!("{IMPORT}/{id}/tabelas");
    assert!(get(address, &bia, set).contains(&route));
    let listing = get(address, &bia, &format!("{route}?member=1"));
    assert!(listing.contains(&format!("href=\"{set}\"")));
    let made = form(
        address,
        &route,
        &bia,
        &choice(token, 1, "&leave%3Aleitores=senha"),
    );
    assert_status(&made, 303);
    let place = header(&made, "location");
    assert!(place.starts_with(&format!("{patrons}/")), "{place}");
    let page = get(address, &bia, place);
    assert_status(&page, 200);
    assert!(page.contains("leitores.csv"));
    let new = place.split('?').next().unwrap();
    let id = new.strip_prefix(&format!("{patrons}/")).unwrap();
    assert!(page.contains(&format!("{IMPORT}/{id}/tabelas/apagar-dump")));
}

#[test]
fn staff_see_what_the_dump_declares_and_choose_where_its_values_differ() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    // The values of `tipo` are all among the works', and the dump declares
    // that it refers to the kinds, which do not have them.
    let rows =
        |from: u32| -> Vec<String> { (from..from + 40).map(|n| format!("({n},'t{n}')")).collect() };
    let copies: Vec<_> = (0..80)
        .map(|n| format!("({},{})", n + 900, 101 + n % 40))
        .collect();
    let sql = format!(
        "CREATE TABLE `obras` (`id` int, `titulo` text, PRIMARY KEY (`id`));
INSERT INTO `obras` VALUES {};
CREATE TABLE `tipos` (`id` int, `nome` text, PRIMARY KEY (`id`));
INSERT INTO `tipos` VALUES {};
CREATE TABLE `copias` (`tombo` int, `tipo` int, FOREIGN KEY (`tipo`) REFERENCES `tipos` (`id`));
INSERT INTO `copias` VALUES {};
",
        rows(101).join(","),
        rows(501).join(","),
        copies.join(",")
    );
    let dump = stage(dir.path(), &[("sistema.sql", &sql)]);
    let made = cli(
        dir.path(),
        "table-set",
        &[&dump, "1", "obras", "tipos", "copias"],
    );
    let id = made.split_whitespace().nth(1).unwrap();
    let (_server, address) = start(dir.path());
    let bia = sign_in(address, "bia");
    let t = elzevir_web_templates::I18n::english().unwrap();
    let url = format!("{IMPORT}/{id}");
    let page = get(address, &bia, &url);
    let route = format!("{url}/receita/propor");
    let body = format!("csrf={}&revision=1", csrf(&page));
    let proposal = form(address, &route, &bia, &body);
    assert_status(&proposal, 200);
    assert!(proposal.contains(&t.get("import-propose-primary")));
    assert!(proposal.contains("<li>2 · tipos.csv · id</li>"));
    assert!(proposal.contains(&t.get("import-propose-disagreements")));
    let field = "name=\"choose-3-2\"";
    assert!(proposal.contains(&format!(
        "{field} value=\"2:1\"> 2 · tipos.csv · id · {}",
        t.get("import-propose-declared")
    )));
    assert!(proposal.contains(&format!("{field} value=\"1:1\"> 1 · obras.csv · id")));
    let chosen = form(address, &route, &bia, &format!("{body}&choose-3-2=1%3A1"));
    assert_status(&chosen, 200);
    assert!(chosen.contains(&format!("{field} value=\"1:1\" checked")));
    assert!(chosen.contains(&t.get("import-propose-by-you")));
}

#[test]
fn staff_choose_how_the_text_of_a_base_of_isis_is_read() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let (mst, xrf) = isis_base::base(&[&[(18, b"Educa\x87\xc6o"), (4, b"^aT1"), (4, b"^aT2")]]);
    let files = [("ACERVO.MST", mst), ("ACERVO.XRF", xrf)];
    let base = stage(dir.path(), &files);
    let (_server, address) = start(dir.path());
    let bia = sign_in(address, "bia");
    let t = elzevir_web_templates::I18n::english().unwrap();

    // Only the file of the records is offered, not the one beside it.
    let set = format!("{IMPORT}/{base}");
    let page = get(address, &bia, &set);
    assert!(page.contains("<option value=\"1\">1 · ACERVO.MST</option></select>"));
    let token = csrf(&page);
    let route = format!("{set}/tabelas");
    let listing = get(address, &bia, &format!("{route}?member=1"));
    assert_status(&listing, 200);
    assert!(listing.contains("<label for=\"dump-text\">"));
    assert!(listing.contains("<option value=\"cp850\" selected>"));
    assert!(listing.contains(&t.get("import-isis-list")));
    assert!(listing.contains("name=\"table\" value=\"ACERVO.4\"> ACERVO.4"));
    assert!(!listing.contains("Educa"));

    let post = |rest: &str| {
        let body = format!("csrf={token}&revision=1&member=1{rest}");
        form(address, &route, &bia, &body)
    };
    // A refusal keeps the choice, and an unknown way to read is refused.
    let refused = post("&table=ACERVO&text=utf8");
    assert_status(&refused, 422);
    assert!(refused.contains("table ACERVO, column 18, row 1"));
    assert!(refused.contains("<option value=\"utf8\" selected>"));
    assert_status(&post("&table=ACERVO&text=ebcdic"), 400);
    let made = post("&table=ACERVO&text=windows1252");
    assert_status(&made, 303);
    let page = get(address, &bia, header(&made, "location"));
    assert!(page.contains("ACERVO.MST › ACERVO"));
    assert!(page.contains("<li>ACERVO.MST</li><li>ACERVO.XRF</li>"));
}
