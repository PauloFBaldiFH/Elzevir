// SPDX-License-Identifier: GPL-3.0-or-later
//! Manual decisions over a complete private source.
use elzevir_app::import::inspection::{Request, Scope};
use serde_json::{Value, json};

const FILE: &str = "Titre,opaque,opaque\nPrivate,9780306406157,0001\nTwo,9780140328721,0002\nThree,9780321496942,0003\n";
const TARGETS: [&str; 3] = ["Work.title", "Instance.catalog.isbn", "preserve"];

fn review(input: &str, plan: Option<&Value>, manifest: &str) -> Result<Value, String> {
    let bytes = plan.map(Value::to_string);
    let request = Request::parse("columns-csv", bytes.as_deref().map(str::as_bytes))?;
    let scope = Scope {
        batch: "current",
        revision: 2,
        manifest_sha256: manifest,
        origin: "private",
    };
    let report = request.read_set(1, 2, scope, |_| Ok(input.as_bytes()))?;
    serde_json::to_value(report).map_err(|e| e.to_string())
}

#[test]
fn opaque_evidence_needs_a_decision_for_every_position_before_checking_native_rows() {
    let first = review(FILE, None, "all").unwrap();
    assert_eq!(first["columns"][1]["assessment"], "likely");
    let mut plan = first["fields"]["plan"].clone();
    assert_eq!(plan["targets"], json!(["pending", "pending", "pending"]));
    plan["targets"] = json!(TARGETS);
    let result = review(FILE, Some(&plan), "all").unwrap();
    let fields = &result["fields"];
    assert_eq!(fields["status"], "checked");
    assert_eq!(fields["valid"], 3);
    assert_eq!(fields["preserved_cells"], 3);
    for value in ["Titre", "opaque", "Private", "9780306406157", "0001"] {
        assert!(!result.to_string().contains(value));
    }
    assert!(review(FILE, Some(&plan), "changed-peer").is_err());
}

#[test]
fn native_checks_continue_past_invalid_rows_and_never_echo_the_cells() {
    let data = format!("{FILE},9780306406157,x\nBad,9780306406150,y\n,,\n<private>,,z\nLast,,\n");
    let mut plan = review(&data, None, "source").unwrap()["fields"]["plan"].clone();
    plan["targets"] = json!(TARGETS);
    let result = review(&data, Some(&plan), "source").unwrap();
    let fields = &result["fields"];
    assert_eq!(fields["status"], "refused");
    assert_eq!(fields["valid"], 4);
    assert_eq!(fields["invalid"], 3);
    assert_eq!(fields["first_invalid"], 5);
    assert_eq!(fields["blank"], 1);
    assert_eq!(fields["preserved_cells"], 6);
    assert!(!result.to_string().contains("private"));
    assert!(review(&format!("{data}\"private"), Some(&plan), "source").is_err());
}

#[test]
fn pending_is_distinct_from_preserving_and_neither_can_create_an_empty_description() {
    let mut plan = review(FILE, None, "source").unwrap()["fields"]["plan"].clone();
    plan["targets"] = json!(["Work.title", "pending", "preserve"]);
    let partial = review(FILE, Some(&plan), "source").unwrap();
    assert_eq!(partial["fields"]["status"], "pending");
    assert_eq!(partial["fields"]["valid"], 0);
    for targets in [
        json!(["Work.title", "Work.title", "preserve"]),
        json!(["Work.title", "private", "preserve"]),
        json!(["Work.title", "Item.catalog.barcode", "preserve"]),
        json!(["Work.title", "Work.contribution", "preserve"]),
        json!(["Work.title", "ignore", "preserve"]),
        json!(["Work.title", "preserve"]),
    ] {
        plan["targets"] = targets;
        assert!(
            !review(FILE, Some(&plan), "source")
                .unwrap_err()
                .contains("private")
        );
    }
    plan["targets"] = json!(["preserve", "preserve", "preserve"]);
    assert_eq!(
        review(FILE, Some(&plan), "source").unwrap()["fields"]["status"],
        "missing_title"
    );
}

#[test]
fn the_tail_and_the_whole_isbn_matter_even_when_the_first_page_is_valid() {
    let input = format!(
        "a,b,c\n{}Last,9780306406157 private,end\n",
        "Title,9780306406157,\n".repeat(300)
    );
    let mut plan = review(&input, None, "all").unwrap()["fields"]["plan"].clone();
    plan["targets"] = json!(TARGETS);
    let result = review(&input, Some(&plan), "all").unwrap();
    assert_eq!(result["fields"]["first_invalid"], 302);
    assert_eq!(result["fields"]["valid"], 300);
    assert_eq!(result["fields"]["status"], "refused");
    plan["unknown"] = json!("private");
    assert!(review(&input, Some(&plan), "all").is_err());
    assert!(Request::parse("columns-csv", Some(&vec![b' '; 65537])).is_err());
}

#[test]
fn native_serial_and_doi_choices_rehearse_every_row_without_widening_sheet_profiles() {
    let data = "title,u,v\nAlpha,0378-5955,10.1234/a\nBeta,2434561x,10.55555/B-2\n";
    let mut plan = review(data, None, "a").unwrap()["fields"]["plan"].clone();
    assert_eq!(plan["targets"], json!(["pending", "pending", "pending"]));
    plan["targets"] = json!([
        "Work.title",
        "Instance.catalog.issn",
        "Instance.catalog.doi"
    ]);
    let good = review(data, Some(&plan), "a").unwrap();
    assert_eq!(good["fields"]["status"], "checked");
    assert_eq!(good["fields"]["valid"], 2);
    let late = format!("{data}Bad,0378-5956,\nBad,,10.1234/a secret\nOk,2434 561X,10.1234/x\n");
    let result = review(&late, Some(&plan), "a").unwrap();
    assert_eq!(result["fields"]["status"], "refused");
    assert_eq!(result["fields"]["first_invalid"], 4);
    assert_eq!(result["fields"]["invalid"], 2);
    assert_eq!(result["fields"]["valid"], 3);
    assert!(!result.to_string().contains("secret"));
    for name in ["Instance.catalog.issn", "Instance.catalog.doi"] {
        assert!(
            !elzevir_app::import::sheet::mapping_targets()
                .iter()
                .any(|target| target == name)
        );
    }
}

#[test]
fn an_ismn_choice_takes_every_value_as_given_without_widening_sheet_profiles() {
    // A valid ISMN, its old form, a failing check digit and plain text:
    // the destination checks none of them (Paulo, 2026-12-18).
    let data = "title,ismn\nA,979-0-060-11561-5\nB,M-060-11561-5\nC,M-060-11561-4\nD,plate 12\n";
    let mut plan = review(data, None, "a").unwrap()["fields"]["plan"].clone();
    plan["targets"] = json!(["Work.title", "Instance.catalog.ismn"]);
    let result = review(data, Some(&plan), "a").unwrap();
    assert_eq!(result["fields"]["status"], "checked");
    assert_eq!(result["fields"]["valid"], 4);
    assert!(
        !elzevir_app::import::sheet::mapping_targets()
            .iter()
            .any(|target| target == "Instance.catalog.ismn")
    );
}

#[test]
fn an_ean_choice_takes_every_value_as_given_without_widening_sheet_profiles() {
    // A valid EAN-13, one with spaces, a failing check digit and plain text:
    // the destination checks none of them (Paulo, 2026-12-18).
    let data = "title,ean\nA,4006381333931\nB,4 006381 333931\nC,4006381333932\nD,no barcode\n";
    let mut plan = review(data, None, "a").unwrap()["fields"]["plan"].clone();
    plan["targets"] = json!(["Work.title", "Instance.catalog.ean"]);
    let result = review(data, Some(&plan), "a").unwrap();
    assert_eq!(result["fields"]["status"], "checked");
    assert_eq!(result["fields"]["valid"], 4);
    assert!(
        !elzevir_app::import::sheet::mapping_targets()
            .iter()
            .any(|target| target == "Instance.catalog.ean")
    );
}

#[test]
fn an_oclc_choice_takes_every_value_as_given_without_widening_sheet_profiles() {
    // A prefixed OCLC number, bare digits, a long spelling and plain text:
    // the destination checks none of them (Paulo, 2026-12-18).
    let data = "title,oclc\nA,(OCoLC)ocm00012345\nB,67890\nC,1234567890123\nD,see note\n";
    let mut plan = review(data, None, "a").unwrap()["fields"]["plan"].clone();
    plan["targets"] = json!(["Work.title", "Instance.catalog.oclc"]);
    let result = review(data, Some(&plan), "a").unwrap();
    assert_eq!(result["fields"]["status"], "checked");
    assert_eq!(result["fields"]["valid"], 4);
    assert!(
        !elzevir_app::import::sheet::mapping_targets()
            .iter()
            .any(|target| target == "Instance.catalog.oclc")
    );
}

#[test]
fn an_lccn_choice_takes_every_value_as_given_without_widening_sheet_profiles() {
    // A hyphenated LCCN, a modern one, one with a revision note and plain
    // text: the destination checks none of them (Paulo, 2026-12-18).
    let data = "title,lccn\nA,79-12345\nB,2001000002\nC,63-2345//r86\nD,see note\n";
    let mut plan = review(data, None, "a").unwrap()["fields"]["plan"].clone();
    plan["targets"] = json!(["Work.title", "Instance.catalog.lccn"]);
    let result = review(data, Some(&plan), "a").unwrap();
    assert_eq!(result["fields"]["status"], "checked");
    assert_eq!(result["fields"]["valid"], 4);
    assert!(
        !elzevir_app::import::sheet::mapping_targets()
            .iter()
            .any(|target| target == "Instance.catalog.lccn")
    );
}
