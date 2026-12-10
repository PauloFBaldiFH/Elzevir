// SPDX-License-Identifier: GPL-3.0-or-later
//! Private, digest-bound authority selection in a `MariaDB` snapshot.
use elzevir_app::import::authority;
use serde_json::json;

const XML: &str = r#"<record xmlns="http://www.loc.gov/MARC21/slim"><leader>00000nz  a2200000n  4500</leader><controlfield tag="001">01</controlfield><controlfield tag="003">agency</controlfield><datafield tag="100" ind1="1" ind2=" "><subfield code="a">O'Brien</subfield></datafield></record>"#;

fn plan(sql: &str) -> Result<authority::Plan, String> {
    let recipe = json!({"version":1,"source_sha256":authority::digest(sql.as_bytes()),"reader":"mariadb_marcxml","mariadb":{"table":"refs","column":"payload"}});
    authority::Plan::parse(recipe.to_string().as_bytes())
}

fn read(sql: &str) -> Result<authority::Document, String> {
    authority::document(sql.as_bytes().to_vec(), plan(sql)?)
}

#[test]
fn review_resolves_each_named_layout_and_retains_only_the_original_xml() {
    let xml = XML.replace('\'', "''");
    let sql = format!(
        "CREATE TABLE refs (id int,payload text);
        INSERT INTO operators (payload) VALUES ('private-value');
        INSERT INTO refs (payload,id) VALUES ('{xml}',1);
        INSERT INTO refs VALUES (2,'{}');",
        xml.replace(">01<", ">02<")
    );
    let doc = read(&sql).unwrap();
    assert!(doc.plan().is_mixed_source());
    assert_eq!(doc.prepared().units.len(), 2);
    assert_eq!(
        doc.prepared().units.first().unwrap().original,
        XML.as_bytes()
    );
    assert!(!doc.original().windows(13).any(|s| s == b"private-value"));
    assert!(
        read("CREATE TABLE refs (payload text);")
            .unwrap()
            .prepared()
            .units
            .is_empty()
    );
}

#[test]
fn ambiguous_incomplete_or_unsupported_sources_have_no_projection() {
    let xml = XML.replace('\'', "''");
    let insert = format!("INSERT INTO refs (payload) VALUES ('{xml}');");
    for sql in [
        format!("{insert} INSERT INTO hidden VALUES ("),
        format!("{insert} /*!40101 DELETE FROM refs */;"),
        format!("{insert} DROP TABLE refs;"),
        format!("{insert} INSERT INTO refs (other) VALUES ('hidden');"),
        format!("{insert} /*!40101 SET SQL_MODE=@OLD_SQL_MODE */; {insert}"),
        format!("{insert} INSERT INTO Refs (payload) VALUES ('{xml}');"),
        format!("{insert} DROP TABLE Refs;"),
        format!("{insert} INSERT INTO db.refs (payload) VALUES ('{xml}');"),
        format!("INSERT INTO refs (payload) VALUES (_latin1 '{xml}');"),
        "CREATE TABLE refs (other text);".into(),
        "INSERT INTO refs VALUES ('hidden');".into(),
        "INSERT INTO refs (payload) VALUES (NOW());".into(),
        "INSERT INTO refs (payload) VALUES (NULL);".into(),
        "INSERT INTO refs (payload) VALUES ('');".into(),
    ] {
        assert!(read(&sql).is_err());
    }
}

#[test]
fn the_whole_source_is_bound_and_each_selected_cell_must_be_one_authority() {
    let xml = XML.replace('\'', "''");
    let prefix = format!("INSERT INTO refs (payload) VALUES (_utf8mb4 '{xml}');");
    let sql = format!("{prefix} INSERT INTO others (x) VALUES ('p');");
    assert!(authority::document_from_reader(sql.as_bytes(), plan(&sql).unwrap()).is_ok());
    let changed = format!("{prefix} INSERT INTO others (x) VALUES ('q');");
    assert!(authority::document_from_reader(changed.as_bytes(), plan(&sql).unwrap()).is_err());
    for value in [xml.replace("00000nz", "00000na"), format!("{xml}{xml}")] {
        assert!(read(&format!("INSERT INTO refs (payload) VALUES ('{value}');")).is_err());
    }
}
