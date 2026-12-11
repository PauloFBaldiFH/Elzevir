// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use elzevir_app::capture_confirmation::{
    ApprovalTicket, CaptureWriter, Confirmation, CreatedFamily, DispatchError, PrepareError,
};
use elzevir_app::capture_lookup::{CaptureLookup, IsbnEvidence, LocalCandidates, SourceCandidate};
use elzevir_app::capture_matches::{CaptureMatches, FinalIsbns, MatchSnapshot};
use elzevir_app::capture_selection::{Choice, FieldChoices};
use elzevir_app::drafts::{DraftSummary, SourceOutcome, SourceResult};
use elzevir_domain::catalog::{InstanceId, WorkId};

use elzevir_domain::capture::CaptureFields;

struct Candidates;
impl CaptureMatches for Candidates {
    fn capture_matches(
        &self,
        keys: &FinalIsbns,
    ) -> Result<MatchSnapshot, elzevir_app::catalog::CatalogReadError> {
        assert_eq!(keys.keys(), &["9780306406157"]);
        Ok(MatchSnapshot {
            isbns: keys.clone(),
            candidates: vec![elzevir_app::capture_matches::ReviewedMatch {
                instance: InstanceId(5),
                work: WorkId(4),
                work_revision: 1,
                instance_revision: 1,
                title: "Duplicate".into(),
            }],
            truncated: false,
        })
    }
}

fn build(ticket: ApprovalTicket) -> Result<Confirmation, PrepareError> {
    let isbn = "9780306406157";
    let fields = CaptureFields {
        work_title: Some("<script>capture</script>".into()),
        isbns: vec![isbn.into()],
        ..Default::default()
    };
    CaptureLookup {
        isbn: isbn.into(),
        local: LocalCandidates::default(),
        sources: vec![SourceResult {
            source: "North".into(),
            outcome: SourceOutcome::Found {
                total: 1,
                skipped: 0,
                drafts: vec![SourceCandidate {
                    origin: "sru:North".into(),
                    summary: DraftSummary::default(),
                    description: Some(fields.clone()),
                    evidence: IsbnEvidence::Exact,
                }],
            },
        }],
    }
    .review_source(fields, 0, 0)
    .unwrap()
    .match_selection(
        FieldChoices {
            title: Choice::Edition,
            contributions: Choice::Omit,
            isbns: Choice::Photograph,
        },
        None,
        &Candidates,
    )?
    .confirm(ticket, true)
}

#[derive(Default)]
struct Writer(std::sync::Mutex<Vec<[u8; 32]>>);
impl CaptureWriter for Writer {
    fn dispatch(&self, actor: StaffId, c: &Confirmation) -> Result<CreatedFamily, DispatchError> {
        assert_eq!(actor, StaffId(1));
        let mut seen = self.0.lock().unwrap();
        seen.push(*c.fingerprint());
        if seen.len() == 1 {
            return Err(DispatchError::Unavailable);
        }
        Ok(CreatedFamily {
            work: WorkId(7),
            instance: InstanceId(8),
        })
    }
}

async fn login(app: &Router) -> (String, String) {
    let form = send(app, get("/equipe/login", None)).await;
    let cookie = set_cookie(&form, "elzevir_login_csrf").unwrap();
    let token = hidden_csrf(&body(form).await);
    let ok = send(
        app,
        post(
            "/equipe/login",
            &cookie,
            &format!("login=ana&password=s3cret&csrf={token}"),
        ),
    )
    .await;
    let session = set_cookie(&ok, "elzevir_session").unwrap();
    let bar = body(send(app, get("/equipe/barra", Some(&session))).await).await;
    (session, hidden_csrf(&bar))
}

#[tokio::test]
async fn capture_requires_the_displayed_revision_and_retries_the_same_command() {
    let writer = Arc::new(Writer::default());
    let s = state().with_capture_writer(Arc::clone(&writer) as _);
    let app = router(s.clone());
    let (cookie, csrf) = login(&app).await;
    let headers = get("/", Some(&cookie)).headers().clone();
    let prepare = || {
        s.prepare_capture_page(&headers, &csrf, [1; 16], None, build)
            .unwrap()
    };
    let path = prepare();
    let page = send(&app, get(&path, Some(&cookie))).await;
    assert_eq!(page.status(), StatusCode::OK);
    assert_eq!(page.headers()[header::CACHE_CONTROL], "private, no-store");
    let html = body(page).await;
    assert!(
        html.contains("Duplicate") && html.contains("sru:North") && html.contains("Photograph")
    );
    assert!(!html.contains("<script>capture</script>"));
    let (other, _) = login(&app).await;
    assert_eq!(
        send(&app, get(&path, Some(&other))).await.status(),
        StatusCode::CONFLICT
    );
    let approve = format!("{path}/aprovar");
    assert_eq!(
        send(&app, post(&approve, &cookie, "csrf=forged"))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(&app, post(&approve, &cookie, &format!("csrf={csrf}")))
            .await
            .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let form = format!("csrf={csrf}&distinct=yes");
    let uncertain = send(&app, post(&approve, &cookie, &form)).await;
    assert_eq!(uncertain.status(), StatusCode::SERVICE_UNAVAILABLE);
    let retry = body(uncertain).await;
    assert!(retry.contains("Retry confirmation"));
    assert!(!retry.contains("/descartar"));
    let result = send(&app, post(&approve, &cookie, &form)).await;
    assert_eq!(result.status(), StatusCode::SEE_OTHER);
    assert!(location(&result).starts_with("/equipe/acervo"));
    assert_eq!(
        send(&app, post(&approve, &cookie, &form)).await.status(),
        StatusCode::SEE_OTHER
    );
    let path2 = prepare();
    let cancel = format!("{path2}/descartar");
    assert_eq!(
        send(&app, post(&cancel, &cookie, &form)).await.status(),
        StatusCode::SEE_OTHER
    );
    assert_eq!(
        send(&app, get(&path2, Some(&cookie))).await.status(),
        StatusCode::CONFLICT
    );
    let seen = writer.0.lock().unwrap();
    assert_eq!(seen.len(), 3);
    assert!(seen.iter().all(|f| f == &seen[0]));
}

#[tokio::test]
async fn a_definitive_writer_refusal_closes_the_revision() {
    struct Stale;
    impl CaptureWriter for Stale {
        fn dispatch(&self, _: StaffId, _: &Confirmation) -> Result<CreatedFamily, DispatchError> {
            Err(DispatchError::Stale)
        }
    }
    let state = state().with_capture_writer(Arc::new(Stale));
    let app = router(state.clone());
    let (cookie, csrf) = login(&app).await;
    let path = state
        .prepare_capture_page(
            get("/", Some(&cookie)).headers(),
            &csrf,
            [1; 16],
            None,
            build,
        )
        .unwrap();
    assert_eq!(
        send(&app, get(&path, None)).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let approve = format!("{path}/aprovar");
    let rejected = send(
        &app,
        post(&approve, &cookie, &format!("csrf={csrf}&distinct=yes")),
    )
    .await;
    assert_eq!(rejected.status(), StatusCode::CONFLICT);
    assert_eq!(
        send(&app, get(&path, Some(&cookie))).await.status(),
        StatusCode::CONFLICT
    );
}
