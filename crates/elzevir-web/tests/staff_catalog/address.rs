// SPDX-License-Identifier: GPL-3.0-or-later
use elzevir_app::record_address::{AtAddress, RecordAddress};
use elzevir_app::source_search::NoAnswer;

use super::*;

/// The sources of the station, and what is at the addresses of one site.
struct Site;

impl DraftSource for Site {
    fn sources(&self) -> Vec<AskedServer> {
        Sources.sources()
    }

    fn search_one(&self, server: ServerId, query: &DraftQuery, page: u32) -> Option<SourceResult> {
        Sources.search_one(server, query, page)
    }

    fn record_at(&self, address: &RecordAddress) -> Option<AtAddress> {
        let (_, path) = address.as_str().split_once(".org/")?;
        Some(match path {
            "7" => {
                let record = bibframe_to_marc(&stored(10).record, None).into();
                AtAddress::Found(vec![Draft {
                    origin: address.origin(),
                    summary: DraftSummary::of(&record)?,
                    record,
                    original: None,
                }])
            }
            "inside" => AtAddress::NoResponse(NoAnswer::NotPublic),
            "gone" => AtAddress::Status(404),
            "shut" => AtAddress::Status(403),
            _ => AtAddress::NoRecord,
        })
    }
}

fn piece<'a>(html: &'a str, start: &str) -> &'a str {
    let (_, rest) = html.split_once(start).unwrap();
    rest.split_once('"').unwrap().0
}

/// docs/specs/catalog/copy-cataloging.md, items 34 to 34c.
#[tokio::test]
async fn the_record_at_an_address_joins_the_lines_of_the_search() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(editor).with_draft_sources(Arc::new(Site)));
    let ana = signed_in(&app).await;
    let read = async |address: &str, search: &str| {
        let address = address.replace(':', "%3A").replace('/', "%2F");
        let uri = format!("/equipe/acervo/fontes/endereco?address={address}&search={search}");
        send(&app, get(&uri, Some(&ana), None)).await
    };

    let first = read("https://catalog.example.org/7", "").await;
    assert_eq!(first.status(), StatusCode::OK);
    let first = body(first).await;
    let search = piece(&first, "data-search=\"").to_owned();
    assert!(first.contains("catalog.example.org"), "{first}");
    // It is a line as any other, and brings the record the same way.
    let key = piece(&first, "data-action=\"draft-approve\" data-draft=\"");
    let uri = format!("/equipe/acervo/nova?rascunho={key}");
    let form = body(send(&app, get(&uri, Some(&ana), None)).await).await;
    assert!(form.contains("Dom Casmurro"), "{form}");

    // A server of the search that has the same record joins it, and the address read again
    // takes its own place.
    let uri = format!("/equipe/acervo/fontes/0?isbn=9788535910667&search={search}");
    let joined = body(send(&app, get(&uri, Some(&ana), None)).await).await;
    assert!(joined.contains("2 records from 2 sources"), "{joined}");
    let again = body(read("https://catalog.example.org/7", &search).await).await;
    assert!(again.contains("2 records from 2 sources"), "{again}");

    for (path, said) in [
        ("inside", "only public ones are read here"),
        ("gone", "no record at this address"),
        ("shut", "(HTTP 403)"),
        ("page", "not a record of a book"),
    ] {
        let answer = read(&format!("https://catalog.example.org/{path}"), "").await;
        assert_eq!(answer.status(), StatusCode::OK, "{path}");
        let answer = body(answer).await;
        assert!(answer.contains(said), "{path}: {answer}");
        assert!(!answer.contains("draft-joined"), "{path}: {answer}");
    }
    for (address, said) in [
        ("catalog.example.org", "from “http” on"),
        (
            "https://ana:hush@catalog.example.org/7",
            "without the login",
        ),
    ] {
        let refused = read(address, "").await;
        assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let refused = body(refused).await;
        assert!(
            refused.contains(said) && !refused.contains("hush"),
            "{refused}"
        );
    }
    let anyone = get("/equipe/acervo/fontes/endereco?address=x", None, None);
    assert_eq!(send(&app, anyone).await.status(), StatusCode::UNAUTHORIZED);
}
