// SPDX-License-Identifier: GPL-3.0-or-later
//! Junction evidence independent of labels, row order and system profiles.
use elzevir_app::import::inspection::{self, Reader};
use serde_json::{Value, json};

const LINKS: &str = "x,y\nC,Q\nA,P\nA,Q\nB,R\nB,P\n";
const BOOK: &str = "=LDR  00000nam a2200000 a 4500\n=245  10$aPrivateBook";
const AUTH: &str = r"=LDR  00000nz  a2200000n  4500
=100  1\$aPrivateName
=400  1\$aPrivateVariant";

fn table(ids: &str, record: &str) -> String {
    let mut text = String::from("a,b\n");
    for id in ids.chars() {
        text.push(id);
        text.push_str(",\"");
        text.push_str(record);
        text.push(' ');
        text.push(id);
        text.push_str("\"\n");
    }
    text
}

fn inspect(members: &[&str], selected: usize) -> Result<Value, String> {
    let reader = Reader::parse("roles-csv")?;
    let report = inspection::read_set(selected, members.len(), reader, |n| {
        members
            .get(n - 1)
            .map(|s| s.as_bytes())
            .ok_or_else(|| "private".to_owned())
    })?;
    serde_json::to_value(report).map_err(|e| e.to_string())
}

#[test]
fn a_join_between_descriptions_and_authorities_does_not_establish_a_role() {
    let catalog = table("ACB", BOOK);
    let authorities = table("PRQ", AUTH);
    let report = inspect(&[&authorities, LINKS, &catalog], 2).unwrap();
    assert_eq!(report["reader"], "roles");
    assert_eq!(report["version"], 2);
    assert_eq!(report["complete"], true);
    assert_eq!(
        report["members"][0]["records"]["classification"],
        "authorities"
    );
    assert_eq!(report["members"][2]["records"]["classification"], "catalog");
    let link = &report["junctions"][0];
    assert_eq!(link["assessment"], "catalog_authority");
    assert_eq!(link["distinct"], 5);
    assert_eq!(link["rows"], json!([3, 2, 4]));
    assert_eq!(link["issues"], json!([]));
    assert!(!report.to_string().contains("Private"));
    assert_eq!(
        inspect(&[&catalog, LINKS, &authorities], 2).unwrap()["junctions"][0]["assessment"],
        "catalog_authority"
    );
}

#[test]
fn branching_is_measured_on_distinct_pairs_and_late_repeats_are_visible() {
    let left = "a\nA\nB\nC";
    let right = "b\nP\nQ\nR";
    let bare = inspect(&[LINKS, left, right], 1).unwrap();
    assert_eq!(bare["junctions"][0]["assessment"], "structural");
    let repeat = format!("{LINKS}A,Q\n");
    let report = inspect(&[&repeat, left, right], 1).unwrap();
    let link = &report["junctions"][0];
    assert_eq!(link["assessment"], "ambiguous");
    assert_eq!(link["first_repeat"], 7);
    assert_eq!(link["repeated"], 1);
    assert_eq!(link["issues"], json!(["repeated"]));
    let report = inspect(&["x,y\nA,P\nB,Q\nC,R\nA,P", left, right], 1).unwrap();
    assert_eq!(
        report["junctions"][0]["issues"],
        json!(["repeated", "no_branching"])
    );
}

#[test]
fn competing_references_and_orphans_are_not_repaired_by_record_classes() {
    let books = table("ABC", BOOK);
    let auth = table("PQR", AUTH);
    for (j, other) in [
        (LINKS, "x\nQ\nR\nP"),
        ("x,y\nA,P\nB,Q\nC,R\nA,missing", "x\nfoo"),
    ] {
        let report = inspect(&[j, &books, &auth, other], 1).unwrap();
        assert_eq!(report["junctions"], json!([]));
        assert!(!report["pairs"].as_array().unwrap().is_empty());
    }
    let alt = "x,y,z\nC,Q,X\nA,P,X\nA,Q,Y\nB,R,Y\nB,P,Z";
    let report = inspect(&[alt, &books, &auth, "q\nX\nY\nZ"], 1).unwrap();
    let options = report["junctions"].as_array().unwrap();
    assert_eq!(options.len(), 3);
    for j in options {
        assert_eq!(j["assessment"], "ambiguous");
        assert_eq!(j["issues"], json!(["alternatives"]));
    }
}

#[test]
fn malformed_mixed_or_multiple_embedded_records_veto_an_association() {
    let auth = table("PQR", AUTH);
    for bad in ["<broken", AUTH] {
        let books = table("ABC", BOOK).replace(&format!("{BOOK} C"), bad);
        let report = inspect(&[LINKS, &books, &auth], 1).unwrap();
        assert_eq!(report["junctions"][0]["issues"], json!(["parent_records"]));
    }
    let books = table("ABC", BOOK);
    let doubled = books
        .replace("a,b\n", "a,b,c\n")
        .replace("\"\n", &format!("\",\"{BOOK}\"\n"));
    let report = inspect(&[LINKS, &doubled, &auth], 1).unwrap();
    assert_eq!(report["junctions"][0]["issues"], json!(["parent_records"]));
    let links = "x,y,z\nC,Q,<bad\nA,P,\nA,Q,\nB,R,\nB,P,";
    let report = inspect(&[links, &books, &auth], 1).unwrap();
    assert_eq!(
        report["junctions"][0]["issues"],
        json!(["junction_records"])
    );
}

#[test]
fn shared_keys_require_review_even_when_both_associations_are_complete() {
    let links = "a;b;c\nA;X;P\nA;X;Q\nA;Y;P\nB;X;P\nB;X;Q\nB;Y;Q";
    let left = "d;e\nX;B\nX;A\nY;B\nY;A";
    let right = "f;g\nA;P\nB;Q\nB;P\nA;Q";
    for (reader, sep) in [("roles-tsv", "\t"), ("roles-semicolon", ";")] {
        let data = [links, left, right].map(|s| s.replace(';', sep));
        let result = inspection::read_set(1, 3, Reader::parse(reader).unwrap(), |n| {
            data.get(n - 1)
                .map(String::as_bytes)
                .ok_or_else(String::new)
        })
        .unwrap();
        let report = serde_json::to_value(result).unwrap();
        assert_eq!(report["junctions"][0]["issues"], json!(["shared_column"]));
        assert_eq!(report["junctions"][0]["rows"], json!([3, 2, 2]));
    }
}

#[test]
fn all_combinations_count_towards_the_budget_and_bad_tails_invalidate_the_set() {
    let left = "a\nA\nB\nC";
    let right = "b\nP\nQ\nR";
    let wide = |n| {
        [
            ("x", "y"),
            ("C", "Q"),
            ("A", "P"),
            ("A", "Q"),
            ("B", "R"),
            ("B", "P"),
        ]
        .map(|(x, y)| [vec![x; n], vec![y; 16]].concat().join(","))
        .join("\n")
    };
    let report = inspect(&[&wide(16), left, right], 1).unwrap();
    assert_eq!(report["junctions"].as_array().unwrap().len(), 256);
    assert!(
        inspect(&[&wide(17), left, right], 1)
            .unwrap_err()
            .contains("budget")
    );
    let error = inspect(&[LINKS, left, right, "x\n\"private"], 1).unwrap_err();
    assert!(!error.contains("private"));
}

fn scope(origin: &str) -> inspection::Scope<'_> {
    inspection::Scope {
        batch: "batch",
        revision: 1,
        manifest_sha256: "set",
        origin,
    }
}

fn review(
    members: &[&str],
    selected: usize,
    origin: &str,
    plan: Option<&[u8]>,
) -> Result<Value, String> {
    let request = inspection::Request::parse("roles-csv", plan)?;
    let report = request.read_set(selected, members.len(), scope(origin), |n| {
        members
            .get(n - 1)
            .map(|s| s.as_bytes())
            .ok_or_else(String::new)
    })?;
    serde_json::to_value(report)
        .map_err(|e| e.to_string())?
        .get_mut("mapping")
        .map(Value::take)
        .ok_or_else(|| "missing mapping".into())
}

#[test]
fn a_junction_plan_survives_new_values_and_order_but_never_swaps_roles() {
    let books = table("ABC", BOOK);
    let auth = table("PQR", AUTH);
    let source = [LINKS, &books, &auth];
    let proposed = review(&source, 1, "PrivateOrigin", None).unwrap();
    assert_eq!(proposed["status"], "proposed");
    let plan = proposed["plan"].to_string();
    assert!(!plan.contains("Private"));
    let prior = Some(plan.as_bytes());
    let fresh = review(
        &[
            &table("zyx", AUTH),
            "x,y\nE,z\nF,x\nD,x\nD,y\nE,x\nF,y",
            &table("FED", BOOK),
        ],
        2,
        "PrivateOrigin",
        prior,
    )
    .unwrap();
    assert_eq!(fresh["status"], "compatible");
    assert_eq!(fresh["plan"], proposed["plan"]);
    let slot = usize::try_from(fresh["plan"]["junction_slot"].as_u64().unwrap()).unwrap();
    assert_eq!(fresh["members_by_slot"][slot - 1], 2);
    let switched = [LINKS, &table("ABC", AUTH), &table("PQR", BOOK)];
    for (members, origin, status) in [
        (source, "Other", "origin_changed"),
        (switched, "PrivateOrigin", "mapping_changed"),
        (
            ["y,x\nC,Q\nA,P\nA,Q\nB,R\nB,P", &books, &auth],
            "PrivateOrigin",
            "layout_changed",
        ),
        (
            [&format!("{LINKS}A,P\n"), &books, &auth],
            "PrivateOrigin",
            "no_candidate",
        ),
        (
            [&format!("{LINKS}A,S\n"), &books, &auth],
            "PrivateOrigin",
            "no_candidate",
        ),
    ] {
        let result = review(&members, 1, origin, prior).unwrap();
        assert_eq!(result["status"], status);
        assert!(result.get("plan").is_none());
        assert!(result.get("members_by_slot").is_none());
    }
}

#[test]
fn ambiguous_schemas_and_unstable_record_positions_withhold_a_plan() {
    let first = "id\nA\nB\nC";
    let second = "id\nP\nQ\nR";
    let books = table("ABC", BOOK)
        .replace("a,b\n", "a,b,c\n")
        .replace("\"\n", "\",\n");
    let moving = books.replace("C,\"", "C,,\"").replace(" C\",", " C\"");
    for input in [
        [LINKS, first, second],
        [&LINKS.replace("x,y", "x,x"), first, &table("PQR", AUTH)],
        [LINKS, &moving, second],
    ] {
        let result = review(&input, 1, "library", None).unwrap();
        assert_eq!(result, json!({"status":"ambiguous_layout"}));
    }
}

#[test]
fn only_valid_versioned_plans_can_be_submitted_to_roles_readers() {
    let source = [LINKS, "a\nA\nB\nC", "b\nP\nQ\nR"];
    let proposal = review(&source, 1, "library", None).unwrap();
    let plan = &proposal["plan"];
    let encoded = plan.to_string();
    assert!(inspection::Request::parse("keys-csv", Some(encoded.as_bytes())).is_err());
    assert_eq!(plan["version"], 2);
    let mut future = plan.clone();
    future["version"] = json!(3);
    // Reviewed under key discovery before version 3: a fresh review is due.
    let mut earlier = plan.clone();
    earlier["version"] = json!(1);
    let mut extra = plan.clone();
    extra["references"][0]["secret"] = json!("private");
    let mut invalid = plan.clone();
    invalid["references"][0]["foreign"] = json!([0]);
    for bad in [
        String::new(),
        format!("{encoded}{}", " ".repeat(16384)),
        future.to_string(),
        earlier.to_string(),
        extra.to_string(),
        invalid.to_string(),
    ] {
        let error = inspection::Request::parse("roles-csv", Some(bad.as_bytes()))
            .err()
            .unwrap();
        assert!(!error.contains("private"));
    }
    let result = inspection::Request::parse("roles-tsv", Some(encoded.as_bytes()))
        .unwrap()
        .read_set(1, 3, scope("library"), |n| {
            Ok(std::io::Cursor::new(source[n - 1].replace(',', "\t")))
        })
        .unwrap();
    assert_eq!(
        serde_json::to_value(result).unwrap()["mapping"],
        json!({"status":"delimiter_changed"})
    );
}
