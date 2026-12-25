// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use elzevir_app::capture_lookup::{CaptureLookup, IsbnEvidence, LocalCandidates, SourceCandidate};
use elzevir_app::capture_matches::{FinalIsbns, MatchSnapshot};
use elzevir_app::capture_selection::{Choice, FieldChoices};
use elzevir_app::drafts::{DraftSummary, SourceOutcome, SourceResult};
use elzevir_app::staff::StaffId;
use elzevir_domain::capture::CaptureFields;

fn build(ticket: ApprovalTicket) -> Result<Confirmation, PrepareError> {
    let isbn = "9780306406157";
    let fields = CaptureFields {
        work_title: Some("Fixture".into()),
        isbns: vec![isbn.into()],
        ..Default::default()
    };
    CaptureLookup {
        isbn: isbn.into(),
        local: LocalCandidates::default(),
        sources: vec![SourceResult {
            source: "North".into(),
            outcome: SourceOutcome::Found {
                kept: None,
                loosened: Vec::new(),
                total: 1,
                skipped: 0,
                missing: 0,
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
    .confirm_choices(
        ticket,
        FieldChoices {
            title: Choice::Edition,
            contributions: Choice::Omit,
            isbns: Choice::Photograph,
            ..FieldChoices::default()
        },
        None,
        MatchSnapshot {
            isbns: FinalIsbns::from_values([isbn]).unwrap(),
            candidates: vec![],
            truncated: false,
        },
        false,
    )
}

fn login(s: &Sessions) -> (String, String) {
    let id = s
        .start(StaffIdentity {
            id: StaffId(1),
            login: "fixture".into(),
            permissions: [Permission::StaffInterface, Permission::Cataloguing].into(),
        })
        .unwrap();
    let csrf = s.touch(&id).unwrap().csrf;
    (id, csrf)
}

#[test]
fn only_the_displayed_revision_in_the_same_session_can_dispatch_or_retry() {
    let s = Sessions::new(Duration::from_mins(30));
    let (id, csrf) = login(&s);
    let (other, other_csrf) = login(&s);
    let old = s.prepare_capture(&id, &csrf, [1; 16], None, build).unwrap();
    assert!(s.approve_capture(&other, &other_csrf, old).is_err());
    assert!(s.approve_capture(&id, &other_csrf, old).is_err());
    assert!(
        s.prepare_capture(&id, &csrf, [2; 16], Some(old), build)
            .is_err()
    );
    let unavailable = s.prepare_capture(&id, &csrf, [1; 16], Some(old), |_| {
        Err(elzevir_app::catalog::CatalogReadError("read failed".into()).into())
    });
    assert!(matches!(
        unavailable,
        Err(CaptureApprovalError::Unavailable)
    ));
    assert!(s.capture_preview(&id, &csrf, old).is_ok());
    let current = s
        .prepare_capture(&id, &csrf, [1; 16], Some(old), build)
        .unwrap();
    assert_eq!(current.review, old.review);
    assert_eq!(current.revision, old.revision + 1);
    assert!(s.approve_capture(&id, &csrf, old).is_err());
    let preview = s.capture_preview(&id, &csrf, current).unwrap();
    assert_eq!(preview.record().work_title, "Fixture");
    assert_eq!(preview.matches().isbns.keys(), ["9780306406157"]);
    let approved = s.approve_capture(&id, &csrf, current).unwrap();
    assert!(Arc::ptr_eq(
        &approved,
        &s.approve_capture(&id, &csrf, current).unwrap()
    ));
    assert!(s.discard_capture(&id, &csrf, current).is_err());
    assert!(
        s.prepare_capture(&id, &csrf, [1; 16], Some(current), build)
            .is_err()
    );
    s.finish_capture(&id, &csrf, current).unwrap();
    assert!(s.approve_capture(&id, &csrf, current).is_err());
}

#[test]
fn revocation_cancellation_and_expiration_remove_the_review() {
    let s = Sessions::new(Duration::from_mins(30));
    let (id, csrf) = login(&s);
    let prepare = || s.prepare_capture(&id, &csrf, [1; 16], None, build).unwrap();
    let key = prepare();
    s.discard_capture(&id, &csrf, key).unwrap();
    assert!(s.approve_capture(&id, &csrf, key).is_err());
    let key = prepare();
    s.follow(&[(StaffId(1), [Permission::StaffInterface].into())]);
    s.follow(&[(
        StaffId(1),
        [Permission::StaffInterface, Permission::Cataloguing].into(),
    )]);
    assert!(s.approve_capture(&id, &csrf, key).is_err());
    let key = prepare();
    s.lock()
        .get_mut(&id)
        .unwrap()
        .capture
        .as_mut()
        .unwrap()
        .deadline = Instant::now();
    assert!(s.approve_capture(&id, &csrf, key).is_err());
    let key = prepare();
    s.end(&id);
    assert!(s.approve_capture(&id, &csrf, key).is_err());
}

#[test]
fn a_slow_preparation_cannot_overwrite_a_newer_revision() {
    let s = Sessions::new(Duration::from_mins(30));
    let (id, csrf) = login(&s);
    let old = s.prepare_capture(&id, &csrf, [1; 16], None, build).unwrap();
    let mut winner = None;
    let stale = s.prepare_capture(&id, &csrf, [1; 16], Some(old), |ticket| {
        winner = Some(
            s.prepare_capture(&id, &csrf, [1; 16], Some(old), build)
                .unwrap(),
        );
        build(ticket)
    });
    assert!(matches!(stale, Err(CaptureApprovalError::Stale)));
    assert!(s.approve_capture(&id, &csrf, winner.unwrap()).is_ok());
}

#[test]
fn an_initial_preparation_does_not_survive_revocation_and_regrant() {
    let s = Sessions::new(Duration::from_mins(30));
    let (id, csrf) = login(&s);
    let result = s.prepare_capture(&id, &csrf, [1; 16], None, |ticket| {
        s.follow(&[(StaffId(1), [Permission::StaffInterface].into())]);
        s.follow(&[(
            StaffId(1),
            [Permission::StaffInterface, Permission::Cataloguing].into(),
        )]);
        build(ticket)
    });
    assert!(matches!(result, Err(CaptureApprovalError::Stale)));
}

#[tokio::test]
async fn only_the_current_staff_reading_can_start_a_lookup() {
    let s = Sessions::new(Duration::from_mins(30));
    let (id, csrf) = login(&s);
    let (other, token) = login(&s);
    let scope = [1; 16];
    let read = || s.read_capture(&id, &csrf, scope, || async { Ok(photo()) });
    let key = read().await.unwrap();
    assert!(read().await.is_err());
    assert!(s.capture_reading(&id, "forged", scope, key).is_err());
    assert!(s.capture_reading(&other, &token, scope, key).is_err());
    assert!(s.capture_reading(&id, &csrf, [2; 16], key).is_err());
    assert_eq!(*s.capture_reading(&id, &csrf, scope, key).unwrap(), photo());
    s.discard_reading(&id, &csrf, scope, key).unwrap();
    let next = read().await.unwrap();
    assert_ne!(next, key);
    assert!(s.discard_reading(&id, &csrf, scope, key).is_err());
    assert!(s.prepare_capture(&id, &csrf, scope, None, build).is_err());
    assert!(s.prepare_reading(&id, &csrf, scope, key, build).is_err());
    s.prepare_reading(&id, &csrf, scope, next, build).unwrap();
    assert!(s.capture_reading(&id, &csrf, scope, next).is_err());
    assert!(read().await.is_err());
}

fn photo() -> CaptureFields {
    CaptureFields {
        isbns: vec!["0-306-40615-2".into()],
        ..Default::default()
    }
}

#[tokio::test]
async fn a_late_transcription_cannot_survive_revocation_or_replace_a_newer_one() {
    let s = Sessions::new(Duration::from_mins(30));
    let (id, csrf) = login(&s);
    let scope = [1; 16];
    let mut called = false;
    let denied = s
        .read_capture(&id, "forged", scope, || async {
            called = true;
            Ok(photo())
        })
        .await;
    assert!(matches!(denied, Err(CaptureApprovalError::Denied)));
    assert!(!called);
    let stale = s
        .read_capture(&id, &csrf, scope, || async {
            s.follow(&[(StaffId(1), [Permission::StaffInterface].into())]);
            s.follow(&[(
                StaffId(1),
                [Permission::StaffInterface, Permission::Cataloguing].into(),
            )]);
            Ok(photo())
        })
        .await;
    assert!(matches!(stale, Err(CaptureApprovalError::Stale)));
    let mut winner = None;
    let stale = s
        .read_capture(&id, &csrf, scope, || async {
            winner = Some(
                s.read_capture(&id, &csrf, scope, || async { Ok(photo()) })
                    .await
                    .unwrap(),
            );
            Ok(photo())
        })
        .await;
    assert!(matches!(stale, Err(CaptureApprovalError::Stale)));
    let key = winner.unwrap();
    s.lock()
        .get_mut(&id)
        .unwrap()
        .reading
        .as_mut()
        .unwrap()
        .deadline = Instant::now();
    assert!(s.capture_reading(&id, &csrf, scope, key).is_err());
}

#[tokio::test]
async fn lookup_checks_ownership_before_and_after_catalog_io() {
    use elzevir_app::capture_lookup::{CaptureCatalog, LocalCandidates};
    use elzevir_app::catalog::CatalogReadError;

    struct Catalog<F>(F);
    impl<F: Fn() -> Result<LocalCandidates, CatalogReadError>> CaptureCatalog for Catalog<F> {
        fn isbn_candidates(&self, isbn: &str) -> Result<LocalCandidates, CatalogReadError> {
            assert_eq!(isbn, "9780306406157");
            (self.0)()
        }
    }

    let s = Sessions::new(Duration::from_mins(30));
    let (id, csrf) = login(&s);
    let scope = [1; 16];
    let key = s
        .read_capture(&id, &csrf, scope, || async { Ok(photo()) })
        .await
        .unwrap();
    let lookup =
        |catalog: &dyn CaptureCatalog| s.lookup_reading(&id, &csrf, scope, key, 0, (catalog, None));
    let failed = Catalog(|| Err(CatalogReadError("offline".into())));
    assert!(matches!(
        lookup(&failed),
        Err(CaptureApprovalError::Unavailable)
    ));
    let found = lookup(&Catalog(|| Ok(LocalCandidates::default()))).unwrap();
    assert_eq!(found.candidates().isbn, "9780306406157");
    let held = s
        .keep_page(&id, &csrf, scope, key, Arc::new(found))
        .unwrap();
    assert!(s.lookup_page(&id, &csrf, scope, held).is_ok());
    assert!(matches!(
        s.lookup_page(&id, &csrf, [2; 16], held),
        Err(CaptureApprovalError::Stale)
    ));
    let cancelled = Catalog(|| {
        s.discard_reading(&id, &csrf, scope, key).unwrap();
        Ok(LocalCandidates::default())
    });
    assert!(matches!(
        lookup(&cancelled),
        Err(CaptureApprovalError::Stale)
    ));
    assert!(matches!(
        s.lookup_page(&id, &csrf, scope, held),
        Err(CaptureApprovalError::Stale)
    ));
    assert!(matches!(
        lookup(&cancelled),
        Err(CaptureApprovalError::Stale)
    ));
}
