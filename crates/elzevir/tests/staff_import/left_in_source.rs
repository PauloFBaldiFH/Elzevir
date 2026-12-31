// SPDX-License-Identifier: GPL-3.0-or-later
//! What stays only in the original record, in the review and in the result
//! (docs/specs/catalog/marc-coverage.md, items 5 to 12).

use super::*;

/// A thesis with a price that is not read, and a disc: the second has a local field.
const SOURCE: &str = concat!(
    "=LDR  00000nam a2200000 a 4500\n=245  10$aTítulo Reservado\n=538  \\\\$aRequisito fictício\n",
    "=853  20$8Numeração\n\n",
    "=LDR  00000njm a2200000 a 4500\n=245  10$aDisco Reservado\n",
    "=538  \\\\$aOutro requisito\n=700  12$aPessoa Reservada$tCanção\n=901  \\\\$aLocal\n",
);

#[test]
fn the_review_and_the_result_say_what_stays_only_in_the_original() {
    let data = tempfile::tempdir().unwrap();
    account(data.path());
    let (_server, address) = start(data.path());
    let ana = sign_in(address, "ana");
    let headers = format!("Cookie: {ana}\r\nAccept-Language: pt-BR,pt;q=0.9\r\n");
    let get = |url: &str| request(address, "GET", url, &headers, "");
    let home = get(IMPORT);
    let token = csrf(&home);
    let created = upload(address, &ana, token, SOURCE, false);
    let url = header(&created, "location");
    let one = format!("csrf={token}&revision=1");
    // The review is the answer to the form itself, in the language of the browser.
    let review = request(
        address,
        "POST",
        &format!("{url}/prever"),
        &format!("{headers}Content-Type: application/x-www-form-urlencoded\r\n"),
        &one,
    );
    assert_status(&review, 200);
    let section = part(&review, "O que vai ficar só no registro original");
    for said in [
        ">538</td><th scope=\"row\">Requisitos do sistema</th><td>2</td>",
        ">700</td><th scope=\"row\">Outra pessoa, só a parte $t</th><td>1</td>",
        ">853</td><th scope=\"row\">Numeração prevista</th><td>1</td>",
        ">901</td><th scope=\"row\">Campo sem nome oficial</th><td>1</td>",
    ] {
        assert!(section.contains(said), "{said}: {section}");
    }
    assert!(!section.contains("Reservad"), "{section}");

    let confirmed = form(address, &format!("{url}/confirmar"), &ana, &one);
    assert_status(&confirmed, 303);
    let result = header(&confirmed, "location");
    let page = get(result);
    let section = part(&page, "O que ficou só no registro original");
    assert!(
        section.contains(">Requisitos do sistema</th><td>2</td>"),
        "{section}"
    );
    assert!(!section.contains("Reservad"), "{section}");

    let download = get(&format!("{result}?download=true"));
    let report: serde_json::Value =
        serde_json::from_str(download.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(
        report["left"]["fields"][0],
        serde_json::json!({
            "tag": "538", "status": "source_only", "after_first": false,
            "subfields": "", "records": 2,
        })
    );
    assert!(!download.contains("Reservad"), "{download}");
}

/// The section of the page under `heading`.
fn part<'a>(page: &'a str, heading: &str) -> &'a str {
    let after = page.split_once(heading).map(|(_, after)| after);
    assert!(after.is_some(), "no {heading}: {page}");
    let after = after.unwrap_or_default();
    after.split_once("</section>").unwrap().0
}
