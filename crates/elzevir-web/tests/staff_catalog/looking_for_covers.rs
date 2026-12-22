// SPDX-License-Identifier: GPL-3.0-or-later
//! "Look for covers" (docs/specs/catalog/covers.md, item 33): the candidates found by
//! title and contributor, the page's own picture policy, and the choice kept as the main
//! cover.

use std::collections::BTreeMap;
use std::sync::Mutex;

use elzevir_app::cover_lookup::search::choices::{
    ChoiceKey, ChoiceRecord, ChoiceSource, CoverChoice, CoverFinder,
};
use elzevir_app::cover_lookup::{CoverLink, FoundCover, RunStop};
use elzevir_app::covers::{
    ArchiveIdentifier, CoverCommand, CoverError, CoverFile, CoverId, CoverLibrary, CoverOutput,
    CoverRefusal, CoverSize, CoverSource, CoverSummary, CoverTally, ShownCover, prepare,
};
use elzevir_app::opac_rules::Hiding;

use super::*;

/// A PNG of 2 × 3 pixels.
const PNG: [u8; 73] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 3, 8, 2, 0,
    0, 0, 54, 136, 73, 214, 0, 0, 0, 16, 73, 68, 65, 84, 120, 156, 99, 56, 17, 160, 1, 68, 12, 40,
    20, 0, 82, 149, 7, 129, 50, 118, 204, 0, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

/// Instance 10 is "Dom Casmurro" by Machado de Assis, Ática, 2019; Instance 11 is full;
/// Instance 12 has a title the finder cannot reach. What was added is kept.
#[derive(Default)]
struct Library {
    added: Mutex<Vec<(InstanceId, CoverSource, bool)>>,
}

impl CoverLibrary for Library {
    fn covers(&self, _: InstanceId) -> Result<Vec<CoverSummary>, CoverError> {
        Ok(Vec::new())
    }

    fn link(&self, _: InstanceId) -> Result<Option<CoverLink>, CoverError> {
        Ok(None)
    }

    fn choice_record(&self, instance: InstanceId) -> Result<Option<ChoiceRecord>, CoverError> {
        let title = match instance.0 {
            10 | 11 => "Dom Casmurro",
            12 => "Offline",
            _ => return Ok(None),
        };
        Ok(Some(ChoiceRecord {
            instance,
            title: title.to_owned(),
            author: Some("Assis, Machado de, 1839-1908".to_owned()),
            publisher: Some("Ática".to_owned()),
            date: Some("2019".to_owned()),
        }))
    }

    fn main_covers(
        &self,
        _: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, ShownCover>, CoverError> {
        Ok(BTreeMap::new())
    }

    fn tally(&self) -> Result<CoverTally, CoverError> {
        Ok(CoverTally::default())
    }

    fn file(
        &self,
        _: CoverId,
        _: CoverSize,
    ) -> Result<Option<(CoverFile, Option<Hiding>)>, CoverError> {
        Ok(None)
    }

    fn change(&self, _: StaffId, command: CoverCommand) -> Result<CoverOutput, CoverError> {
        let CoverCommand::Add {
            instance,
            source,
            first,
            ..
        } = command
        else {
            return Err(CoverError::Unavailable("unexpected".to_owned()));
        };
        if instance.0 == 11 {
            return Err(CoverError::Refused(CoverRefusal::Full));
        }
        self.added.lock().unwrap().push((instance, source, first));
        Ok(CoverOutput::Added(CoverId(1)))
    }
}

/// Two candidates, the Archive's closer to the key; `ol:66` is gone from its source and
/// the Archive refuses its pictures.
struct Finder;

impl CoverFinder for Finder {
    fn find(&self, key: &ChoiceKey) -> Result<Vec<CoverChoice>, RunStop> {
        let offline = ChoiceKey::new(
            "Offline",
            Some("Assis, Machado de, 1839-1908"),
            Some("Ática"),
            Some("2019"),
        );
        if Some(key) == offline.as_ref() {
            return Err(RunStop::Unreachable);
        }
        Ok(vec![
            CoverChoice {
                source: ChoiceSource::InternetArchive {
                    identifier: ArchiveIdentifier::parse("domcasmurro00assi").unwrap(),
                },
                title: "Dom Casmurro".to_owned(),
                publisher: Some("São Paulo : Ática".to_owned()),
                year: Some("2019".to_owned()),
            },
            CoverChoice {
                source: ChoiceSource::OpenLibrary { cover_number: 55 },
                title: "Dom Casmurro <i>".to_owned(),
                publisher: None,
                year: Some("1998".to_owned()),
            },
        ])
    }

    fn fetch(&self, source: &ChoiceSource) -> Result<Option<FoundCover>, RunStop> {
        match source {
            ChoiceSource::OpenLibrary { cover_number: 55 } => Ok(Some(FoundCover::Kept {
                cover: Box::new(prepare(&PNG).unwrap()),
                source: CoverSource::OpenLibrary { cover_number: 55 },
            })),
            ChoiceSource::OpenLibrary { .. } => Ok(None),
            ChoiceSource::InternetArchive { .. } => Err(RunStop::Refused),
        }
    }
}

fn looking(library: Arc<Library>, finder: bool) -> Router {
    let state = state(Arc::new(common::Editor::default())).with_covers(library as _);
    router(if finder {
        state.with_cover_finder(Arc::new(Finder))
    } else {
        state
    })
}

fn choose(instance: i64, session: &str, csrf: &str, choice: &str) -> Request<Body> {
    Request::post(format!(
        "/equipe/acervo/instancia/{instance}/capas/procurar"
    ))
    .header(header::COOKIE, session)
    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
    .body(Body::from(format!("csrf={csrf}&escolha={choice}")))
    .unwrap()
}

fn csrf_of(page: &str) -> String {
    page.split(r#"name="csrf" value=""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn the_covers_page_offers_the_look_only_when_a_search_source_is_on() {
    let without = looking(Arc::default(), false);
    let session = signed_in(&without).await;
    let page = body(
        send(
            &without,
            get("/equipe/acervo/instancia/10/capas", Some(&session), None),
        )
        .await,
    )
    .await;
    assert!(!page.contains("/capas/procurar"), "{page}");
    let look = send(
        &without,
        get(
            "/equipe/acervo/instancia/10/capas/procurar",
            Some(&session),
            None,
        ),
    )
    .await;
    assert_eq!(look.status(), StatusCode::NOT_FOUND);

    let app = looking(Arc::default(), true);
    let session = signed_in(&app).await;
    let page = body(
        send(
            &app,
            get("/equipe/acervo/instancia/10/capas", Some(&session), None),
        )
        .await,
    )
    .await;
    assert!(
        page.contains(r#"href="/equipe/acervo/instancia/10/capas/procurar""#),
        "{page}"
    );
}

#[tokio::test]
async fn the_candidates_show_in_the_finder_s_order_with_their_pictures_let_in() {
    let app = looking(Arc::default(), true);
    let uri = "/equipe/acervo/instancia/10/capas/procurar";
    assert_eq!(
        send(&app, get(uri, None, None)).await.status(),
        StatusCode::SEE_OTHER
    );
    let clerk = signed_in_as(&app, "bia").await;
    assert_eq!(
        send(&app, get(uri, Some(&clerk), None)).await.status(),
        StatusCode::FORBIDDEN
    );
    let session = signed_in(&app).await;
    let response = send(&app, get(uri, Some(&session), None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let policy = response.headers()[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(policy.contains("img-src 'self' https://covers.openlibrary.org https://archive.org https://*.us.archive.org"), "{policy}");
    let page = body(response).await;
    let archive = page.find(r#"value="ia:domcasmurro00assi""#).unwrap();
    let open_library = page.find(r#"value="ol:55""#).unwrap();
    assert!(archive < open_library, "{page}");
    assert!(page.contains(r#"src="https://archive.org/services/img/domcasmurro00assi""#));
    assert!(page.contains(r#"src="https://covers.openlibrary.org/b/id/55-M.jpg""#));
    assert!(page.contains("São Paulo : Ática, 2019"));
    assert!(
        page.contains("<strong>Dom Casmurro &#60;i&#62;</strong>"),
        "{page}"
    );
    assert!(page.contains(r#"referrerpolicy="no-referrer""#));

    // The other pages keep the server's own policy.
    let covers = send(
        &app,
        get("/equipe/acervo/instancia/10/capas", Some(&session), None),
    )
    .await;
    assert!(
        !covers.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("archive.org")
    );
}

#[tokio::test]
async fn an_unknown_instance_or_an_unreachable_source_is_said_plainly() {
    let app = looking(Arc::default(), true);
    let session = signed_in(&app).await;
    let missing = send(
        &app,
        get(
            "/equipe/acervo/instancia/99/capas/procurar",
            Some(&session),
            None,
        ),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let offline = send(
        &app,
        get(
            "/equipe/acervo/instancia/12/capas/procurar",
            Some(&session),
            None,
        ),
    )
    .await;
    assert_eq!(offline.status(), StatusCode::SERVICE_UNAVAILABLE);
    let page = body(offline).await;
    assert!(page.contains(r#"role="alert""#), "{page}");
    assert!(!page.contains("cover-choice"));
}

#[tokio::test]
async fn the_chosen_cover_is_kept_first_and_bad_choices_keep_nothing() {
    let library = Arc::new(Library::default());
    let app = looking(Arc::clone(&library), true);
    let session = signed_in(&app).await;
    let page = body(
        send(
            &app,
            get(
                "/equipe/acervo/instancia/10/capas/procurar",
                Some(&session),
                None,
            ),
        )
        .await,
    )
    .await;
    let csrf = csrf_of(&page);

    assert_eq!(
        send(&app, choose(10, &session, "wrong", "ol:55"))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    for forged in ["ol:-1", "ol:x", "ia:a%2Fb", "gb:1", "55"] {
        assert_eq!(
            send(&app, choose(10, &session, &csrf, forged))
                .await
                .status(),
            StatusCode::BAD_REQUEST,
            "{forged}"
        );
    }
    assert_eq!(
        send(&app, choose(10, &session, &csrf, "ol:66"))
            .await
            .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        send(&app, choose(10, &session, &csrf, "ia:domcasmurro00assi"))
            .await
            .status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(
        send(&app, choose(11, &session, &csrf, "ol:55"))
            .await
            .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert!(library.added.lock().unwrap().is_empty());

    let kept = send(&app, choose(10, &session, &csrf, "ol:55")).await;
    assert_eq!(kept.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        kept.headers()[header::LOCATION],
        "/equipe/acervo/instancia/10/capas?feito=adicionada"
    );
    assert_eq!(
        *library.added.lock().unwrap(),
        vec![(
            InstanceId(10),
            CoverSource::OpenLibrary { cover_number: 55 },
            true
        )]
    );
}
