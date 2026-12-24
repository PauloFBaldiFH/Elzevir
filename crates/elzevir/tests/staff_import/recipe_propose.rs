// SPDX-License-Identifier: GPL-3.0-or-later
//! The catalog recipe proposed for a source set, and the operator's choice
//! among the references in doubt (ADR 0036, spec `import-recipe.md`,
//! "Choosing among alternatives").
use super::*;

/// Fictional tables: branch codes 1 to 4 also number the fines, so the
/// copies' branch column is in doubt between the two.
const BRANCHES: &str = "codigo,nome\n1,Norte\n2,Sul\n3,Leste\n4,Oeste\n";
const FINES: &str = "id,valor\n1,x9\n2,y9\n3,z9\n4,w9\n";
const COPIES: &str = "unidade,tombo\n1,T1\n2,T2\n2,T3\n3,T4\n4,T5\n1,T6\n4,T7\n";

fn source(data: &Path) -> String {
    let mut files = Vec::new();
    for (name, rows) in [
        ("unidades.csv", BRANCHES),
        ("multas.csv", FINES),
        ("exemplares.csv", COPIES),
    ] {
        let file = data.join(name);
        std::fs::write(&file, rows).unwrap();
        files.push(file);
    }
    let output = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", "stage-set", "--data-dir"])
        .arg(data)
        .args(["--operator", "2", "--origin", "test-library"])
        .args(&files)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout)
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .to_owned()
}

#[test]
fn staff_proposal_offers_references_in_doubt_and_writes_the_chosen_one() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let id = source(dir.path());
    let (_server, address) = start(dir.path());
    let bia = sign_in(address, "bia");
    let ana = sign_in(address, "ana");
    let url = format!("{IMPORT}/{id}");
    let route = format!("{url}/receita/propor");
    let page = request(address, "GET", &url, &format!("Cookie: {bia}\r\n"), "");
    assert!(page.contains(&format!("action=\"{route}\"")));
    let t = elzevir_web_templates::I18n::english().unwrap();
    assert!(page.contains(&t.get("import-propose")));
    let token = csrf(&page);

    // Permission, token and revision are checked before anything is read.
    let ana_home = request(address, "GET", IMPORT, &format!("Cookie: {ana}\r\n"), "");
    let args = |token: &str, extra: &str| format!("csrf={token}&revision=1{extra}");
    assert_status(
        &form(address, &route, &ana, &args(csrf(&ana_home), "")),
        403,
    );
    assert_status(&form(address, &route, &bia, &args("stale", "")), 403);
    assert_status(
        &form(address, &route, &bia, &format!("csrf={token}&revision=2")),
        409,
    );

    let proposal = form(address, &route, &bia, &args(token, ""));
    assert_status(&proposal, 200);
    assert_eq!(header(&proposal, "cache-control"), "no-store");
    assert!(proposal.contains(&t.get("import-propose-alternatives")));
    // The copies' branch column is offered with both tables, undecided.
    let field = "name=\"choose-3-1\"";
    assert!(proposal.contains(&format!("{field} value=\"\" checked")));
    assert!(proposal.contains(&format!("{field} value=\"1:1\"")));
    assert!(proposal.contains(&format!("{field} value=\"2:1\"")));
    assert!(proposal.contains("3 · exemplares.csv · unidade"));
    for value in ["Norte", "Leste", "x9", "T4"] {
        assert!(!proposal.contains(value), "{value}");
    }

    // The operator's choice is written and marked as chosen by a person.
    let chosen = form(
        address,
        &route,
        &bia,
        &args(token, "&subject=3&choose-3-1=1%3A1"),
    );
    assert_status(&chosen, 200);
    assert!(chosen.contains(&format!("{field} value=\"1:1\" checked")));
    assert!(chosen.contains(&t.get("import-propose-by-you")));
    assert!(chosen.contains("&#34;chosen&#34;: &#34;person&#34;"));
    assert!(chosen.contains("<option value=\"3\" selected>"));

    // An option that was not offered, or a malformed form, refuses it.
    assert_status(
        &form(address, &route, &bia, &args(token, "&choose-3-1=1%3A2")),
        422,
    );
    assert_status(
        &form(address, &route, &bia, &args(token, "&choose-3-1=x")),
        422,
    );
    assert_status(&form(address, &route, &bia, &args(token, "&other=1")), 422);

    // Nothing was stored: the set has no recipe to download.
    let download = request(
        address,
        "GET",
        &format!("{url}/receita"),
        &format!("Cookie: {bia}\r\n"),
        "",
    );
    assert_status(&download, 404);
}
