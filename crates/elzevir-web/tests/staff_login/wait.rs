// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff sign-in counts refused passwords and answers with a growing wait
//! (docs/specs/operations/staff-profiles.md, items 21 to 26; evolution roadmap item W1-18).
//! The wait's growth and its end are proven on an injected clock in
//! `crates/elzevir-web/src/staff_sign_in.rs`; here the page answers through the router.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::http::{Response, StatusCode, header};
use elzevir_app::staff::{SignInJournal, SignInRefused, SignedIn, StaffDirectoryError, StaffId};
use elzevir_web::router;

use super::{body, get, hidden_csrf, post, send, set_cookie, state};

#[derive(Default)]
struct Journal(Mutex<Vec<SignInRefused>>, Mutex<Vec<SignedIn>>);

impl SignInJournal for Journal {
    fn refused(&self, refusal: SignInRefused) -> Result<(), StaffDirectoryError> {
        self.0.lock().unwrap().push(refusal);
        Ok(())
    }

    fn accepted(&self, signed_in: SignedIn) -> Result<(), StaffDirectoryError> {
        self.1.lock().unwrap().push(signed_in);
        Ok(())
    }
}

fn app_with_journal() -> (Router, Arc<Journal>) {
    let journal = Arc::new(Journal::default());
    let app = router(state().with_sign_in_journal(Arc::clone(&journal) as _));
    (app, journal)
}

/// Opens the sign-in form and posts `login` and `password` to it.
async fn try_sign_in(app: &Router, login: &str, password: &str) -> Response<Body> {
    let form = send(app, get("/equipe/login", None)).await;
    let cookie = set_cookie(&form, "elzevir_login_csrf").unwrap();
    let csrf = hidden_csrf(&body(form).await);
    send(
        app,
        post(
            "/equipe/login",
            &cookie,
            &format!("login={login}&password={password}&csrf={csrf}"),
        ),
    )
    .await
}

/// The status, the `Retry-After` header and the alert's text of an answer.
async fn answer(response: Response<Body>) -> (StatusCode, Option<String>, String) {
    let status = response.status();
    let retry = response
        .headers()
        .get(header::RETRY_AFTER)
        .map(|value| value.to_str().unwrap().to_owned());
    let html = body(response).await;
    let alert = html
        .split_once(r#"role="alert">"#)
        .and_then(|(_, rest)| rest.split_once("</p>"))
        .map(|(alert, _)| alert.to_owned())
        .unwrap_or_default();
    (status, retry, alert)
}

#[tokio::test]
async fn the_fifth_refusal_starts_a_wait_and_the_right_password_waits_too() {
    let (app, _) = app_with_journal();
    for _ in 0..4 {
        let (status, retry, alert) = answer(try_sign_in(&app, "ana", "nope").await).await;
        assert_eq!(
            (status, retry, alert.as_str()),
            (
                StatusCode::UNAUTHORIZED,
                None,
                "Invalid username or password."
            ),
        );
    }
    let (status, retry, alert) = answer(try_sign_in(&app, "ana", "nope").await).await;
    assert_eq!((status, retry), (StatusCode::UNAUTHORIZED, None));
    assert_eq!(
        alert,
        "Invalid username or password. Wait 30 seconds before trying again."
    );

    // The right password, sixth: refused unchecked, with no session.
    let sixth = try_sign_in(&app, "ana", "s3cret").await;
    assert!(set_cookie(&sixth, "elzevir_session").is_none());
    let (status, retry, alert) = answer(sixth).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let seconds: u64 = retry.unwrap().parse().unwrap();
    assert!((1..=30).contains(&seconds), "{seconds}");
    assert!(
        alert.starts_with("Too many refused attempts for this username from this computer or network, so the password was not checked. Wait "),
        "{alert}"
    );
    assert!(alert.ends_with(" before trying again."), "{alert}");

    // Another account is not held back by this one's wait.
    let other = try_sign_in(&app, "leo", "s3cret").await;
    assert_eq!(other.status(), StatusCode::SEE_OTHER);
}

#[tokio::test]
async fn a_login_that_does_not_exist_answers_as_one_that_does() {
    let (app, _) = app_with_journal();
    let mut known = Vec::new();
    let mut unknown = Vec::new();
    for _ in 0..6 {
        known.push(answer(try_sign_in(&app, "ana", "nope").await).await);
        unknown.push(answer(try_sign_in(&app, "nobody", "nope").await).await);
    }
    // The seconds left on the sixth answers depend on the clock; the rest is equal.
    let (known_sixth, unknown_sixth) = (known.pop().unwrap(), unknown.pop().unwrap());
    assert_eq!(known, unknown);
    assert_eq!(known_sixth.0, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(unknown_sixth.0, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn refusals_go_to_the_journal_without_the_typed_login() {
    let (app, journal) = app_with_journal();
    for _ in 0..7 {
        try_sign_in(&app, "ana", "nope").await;
    }
    try_sign_in(&app, "s3cret-typed-as-login", "nope").await;
    let written = journal.0.lock().unwrap().clone();
    // Five checked refusals of the account; the two during the wait write nothing.
    let of_ana: Vec<_> = written
        .iter()
        .filter(|refusal| refusal.staff == Some(StaffId(1)))
        .map(|refusal| (refusal.refusals, refusal.wait_seconds, refusal.unchecked))
        .collect();
    assert_eq!(
        of_ana,
        [(1, 0, 0), (2, 0, 0), (3, 0, 0), (4, 0, 0), (5, 30, 0)]
    );
    // A login that names no account leaves no trace of what was typed.
    let stranger = written.last().unwrap();
    assert_eq!((stranger.staff, stranger.refusals), (None, 1));
    assert_eq!(written.len(), 6);
}

#[tokio::test]
async fn a_right_password_ends_the_count() {
    let (app, journal) = app_with_journal();
    for _ in 0..4 {
        try_sign_in(&app, "ana", "nope").await;
    }
    let ok = try_sign_in(&app, "ana", "s3cret").await;
    assert_eq!(ok.status(), StatusCode::SEE_OTHER);
    // Four more refusals are free again.
    for _ in 0..4 {
        let (status, _, alert) = answer(try_sign_in(&app, "ana", "nope").await).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(alert, "Invalid username or password.");
    }
    assert_eq!(journal.0.lock().unwrap().len(), 8);
}
