// SPDX-License-Identifier: GPL-3.0-or-later
//! Subjects from the photographs of a book (docs/specs/catalog/ai-proposals.md, "Subjects
//! from a photograph") over a real store and a reader that no network answers.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test: helper functions fail the test on error"
)]

mod fictional_catalog;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderValue, Request, StatusCode, header};
use elzevir_app::ai_control::AiCause;
use elzevir_app::capture_usage::{AuditedProposal, DailyLimit, LimitOf};
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::memory::{MemoryProbe, MemoryReport};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use elzevir_web::{
    AppState, CaptureApprovalError, OpacPorts, PhotoStation, StaffPorts, WebConfig, router,
};
use elzevir_web_templates::I18n;
use fictional_catalog::{BOOKS, stock};
use http_body_util::BodyExt as _;
use tower::ServiceExt as _;

const SCREEN: &str = "/equipe/acervo/instancia/1/assuntos-por-foto";
const JPEG: &[u8] = &[0xff, 0xd8, 0xff, 0xe0, 1, 2, 3];

const PHOTOS: &str = "multipart/form-data; boundary=edge";

struct NoCounters;
impl MemoryProbe for NoCounters {
    fn report(&self) -> MemoryReport {
        MemoryReport {
            allocator: "system",
            counters: None,
        }
    }
}

type Reading = Result<Vec<String>, CaptureApprovalError>;

struct Library {
    app: Router,
    station: PhotoStation,
    store: Arc<ElzevirStore>,
    dir: tempfile::TempDir,
    /// What the next reading answers, and how many were asked.
    next: Arc<Mutex<Option<Reading>>>,
    asked: Arc<AtomicUsize>,
}

struct Answer {
    status: StatusCode,
    location: String,
    cookie: String,
    body: String,
}

struct Person {
    cookie: String,
    csrf: String,
}

/// The library, made outside of the threads that answer requests.
async fn open() -> Library {
    tokio::task::spawn_blocking(library).await.unwrap()
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let store = Arc::new(store);
    let password_hash = hash_password("s3cret").unwrap();
    for (login, permission) in [
        ("fictional-shelver", Permission::Cataloguing),
        ("fictional-desk", Permission::OperateDesk),
    ] {
        let create = WriteCommand::Staff(StaffCommand::Create {
            login: login.into(),
            password_hash: password_hash.clone(),
            permissions: [Permission::StaffInterface, permission].into(),
        });
        store.submit(create).unwrap().wait().unwrap();
    }
    let index = Arc::new(stock(dir.path(), &store, &BOOKS));
    let state = AppState::new(
        Arc::clone(&store) as _,
        Arc::new(NoCounters),
        OpacPorts {
            catalog: Arc::clone(&store) as _,
            index,
        },
        StaffPorts {
            listing: Arc::clone(&store) as _,
            records: Arc::clone(&store) as _,
            editor: Arc::clone(&store) as _,
            suggestions: Arc::clone(&store) as _,
            items: Arc::clone(&store) as _,
            statements: Arc::clone(&store) as _,
            history: Arc::clone(&store) as _,
            authorities: Arc::clone(&store) as _,
            work_lists: Arc::clone(&store) as _,
        },
        I18n::english().unwrap(),
        WebConfig::default(),
    );
    let station = state.photo_station();
    let library = Library {
        app: router(state),
        station,
        store,
        dir,
        next: Arc::default(),
        asked: Arc::default(),
    };
    library.open_station();
    library
}

impl Library {
    fn open_station(&self) {
        let scope = self.store.capture_institution().unwrap();
        self.station
            .open_review(scope, Arc::clone(&self.store), |_, _| async {
                Err::<AuditedProposal, _>(CaptureApprovalError::Unavailable)
            });
        let (next, asked) = (Arc::clone(&self.next), Arc::clone(&self.asked));
        self.station.read_subjects(move |_, photos, language| {
            assert_eq!(photos, [JPEG], "the images and nothing else");
            assert_eq!(language, "en");
            asked.fetch_add(1, Ordering::Relaxed);
            let reading = next.lock().unwrap().take().expect("an unexpected reading");
            async move { reading }
        });
    }

    async fn send(&self, path: &str, cookie: &str, form: Option<(&str, Vec<u8>)>) -> Answer {
        let method = if form.is_some() { "POST" } else { "GET" };
        let (kind, body) = form.unwrap_or_default();
        self.request(method, path, cookie, kind, Body::from(body))
            .await
    }

    async fn request(
        &self,
        method: &str,
        path: &str,
        cookie: &str,
        kind: &str,
        body: Body,
    ) -> Answer {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, "library.example.org")
            .header(header::COOKIE, cookie)
            .header(header::CONTENT_TYPE, kind)
            .body(body)
            .unwrap();
        let (parts, body) = self
            .app
            .clone()
            .oneshot(request)
            .await
            .unwrap()
            .into_parts();
        let text = |value: &HeaderValue| value.to_str().unwrap().to_owned();
        let cookies: Vec<_> = parts.headers.get_all(header::SET_COOKIE).iter().collect();
        let session = cookies
            .iter()
            .find(|cookie| cookie.as_bytes().starts_with(b"elzevir_session="));
        Answer {
            status: parts.status,
            location: parts
                .headers
                .get(header::LOCATION)
                .map(text)
                .unwrap_or_default(),
            cookie: session
                .or(cookies.first())
                .map(|cookie| text(cookie))
                .unwrap_or_default(),
            body: String::from_utf8_lossy(&body.collect().await.unwrap().to_bytes()).into_owned(),
        }
    }

    async fn get(&self, who: &Person, path: &str) -> Answer {
        self.send(path, &who.cookie, None).await
    }

    async fn sign_in(&self, login: &str) -> Person {
        const FORM: &str = "application/x-www-form-urlencoded";
        let first = |cookie: &str| cookie.split(';').next().unwrap().to_owned();
        let page = self.send("/equipe/login", "", None).await;
        let form = format!("login={login}&password=s3cret&csrf={}", csrf_of(&page.body));
        let form = Some((FORM, form.into_bytes()));
        let signed = self.send("/equipe/login", &first(&page.cookie), form).await;
        let cookie = first(&signed.cookie);
        let bar = self.send("/equipe/barra", &cookie, None).await;
        Person {
            cookie,
            csrf: csrf_of(&bar.body),
        }
    }

    /// Sends these photographs, for a reading that answers `reading`.
    async fn read(&self, who: &Person, photos: &[&[u8]], reading: Option<Reading>) -> Answer {
        *self.next.lock().unwrap() = reading;
        let form = Some((PHOTOS, with_photos(who, photos)));
        self.send(SCREEN, &who.cookie, form).await
    }

    async fn add(&self, who: &Person, ids: &[i64]) -> Answer {
        let mut form = format!("csrf={}", who.csrf);
        for id in ids {
            form.push_str("&subject=");
            form.push_str(&id.to_string());
        }
        let form = Some(("application/x-www-form-urlencoded", form.into_bytes()));
        self.send(&format!("{SCREEN}/acrescentar"), &who.cookie, form)
            .await
    }

    fn database(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    /// The subjects of the first record, in order.
    fn subjects(&self) -> Vec<String> {
        let db = self.database();
        let mut read = db
            .prepare(
                "SELECT s.heading FROM work_subjects w JOIN subjects s ON s.id = w.subject_id
                 JOIN instances i ON i.work_id = w.work_id WHERE i.id = 1 ORDER BY w.position",
            )
            .unwrap();
        let rows = read.query_map([], |row| row.get(0)).unwrap();
        rows.map(Result::unwrap).collect()
    }

    fn id_of(&self, heading: &str) -> i64 {
        let sql = "SELECT id FROM subjects WHERE heading = ?1";
        let db = self.database();
        db.query_row(sql, [heading], |row| row.get(0)).unwrap()
    }
}

fn part(name: &str, file: Option<&str>, value: &[u8]) -> Vec<u8> {
    let file = file.map_or_else(String::new, |file| format!("; filename=\"{file}\""));
    let mut part =
        format!("--edge\r\nContent-Disposition: form-data; name=\"{name}\"{file}\r\n\r\n")
            .into_bytes();
    part.extend(value);
    part.extend(b"\r\n");
    part
}

fn csrf_of(html: &str) -> String {
    let after = html
        .split_once("name=\"csrf\" value=\"")
        .expect("a token")
        .1;
    after.split_once('"').unwrap().0.to_owned()
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|&word| word.to_owned()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_subject_that_the_library_has_and_a_person_marks_goes_in() {
    let library = open().await;
    let who = library.sign_in("fictional-shelver").await;
    let before = library.subjects();
    let other = other_subject(&library, &before);
    // The card of the edition leads here.
    let listing = library.get(&who, "/equipe/acervo").await.body;
    assert!(listing.contains(&format!("href=\"{SCREEN}\"")));
    let blank = library.get(&who, SCREEN).await;
    assert_eq!(blank.status, StatusCode::OK);
    assert!(blank.body.contains(BOOKS[0].title));

    let suggested = [&before[0], other.1.as_str(), "Marés <b>vivas</b>"];
    let read = library
        .read(&who, &[JPEG], Some(Ok(words(&suggested))))
        .await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    let boxes = read.body.matches("name=\"subject\"").count();
    let own = format!("name=\"subject\" value=\"{}\"", library.id_of(&before[0]));
    assert!(boxes >= 1 && !read.body.contains(&own), "{}", read.body);
    assert!(read.body.contains("this work already has it"));
    assert!(
        read.body
            .contains(&format!("name=\"subject\" value=\"{}\"> ", other.0))
    );
    let form = read.body.split_once("<main").unwrap().1;
    assert!(!form.contains("checked"), "nothing comes marked: {form}");
    kept(form, &who.csrf);
    // What the library lacks is text, with a search, and never a box.
    let (_, unknown) = read
        .body
        .split_once("Words the library has no subject for")
        .unwrap();
    assert!(unknown.contains("Marés &#60;b&#62;vivas&#60;/b&#62;"));
    assert!(unknown.contains("/equipe/acervo/autoridades?classe=assuntos&#38;q=Mar%C3%A9s"));
    assert!(!unknown.contains("name=\"subject\""));
    assert_eq!(library.subjects(), before, "a reading writes nothing");

    let added = library.add(&who, &[other.0, other.0]).await;
    assert_eq!(added.status, StatusCode::SEE_OTHER, "{}", added.body);
    let mut after = before.clone();
    after.push(other.1.clone());
    assert_eq!(library.subjects(), after);
    let done = library.get(&who, &added.location).await.body;
    assert!(done.contains("1 subject was added."), "{done}");
    let (_, undo) = done
        .split_once("/equipe/acervo/desfazer/")
        .expect("the undo");
    let undo = undo.split('"').next().unwrap();
    let undo = library
        .get(&who, &format!("/equipe/acervo/desfazer/{undo}"))
        .await;
    assert_eq!(undo.status, StatusCode::OK);
    // The History of the record says who added it.
    let history = "/equipe/acervo/obra/1/historico";
    let history = library.get(&who, history).await;
    assert_eq!(history.status, StatusCode::OK);
    assert!(
        history.body.contains("fictional-shelver"),
        "{}",
        history.body
    );
    // Again, there is nothing to add.
    let again = library.add(&who, &[other.0]).await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert!(again.body.contains("already has these subjects"));
    assert_eq!(library.subjects(), after);
}

/// The form of the screen with these photographs.
fn with_photos(who: &Person, photos: &[&[u8]]) -> Vec<u8> {
    let mut body = part("csrf", None, who.csrf.as_bytes());
    for photo in photos {
        body.extend(part("photo", Some("IMG_0001.jpg"), photo));
    }
    body.extend(b"--edge--\r\n");
    body
}

/// Compares with the page kept beside the tests, which `e2e/photo-subjects.mjs` also shows
/// in a browser. `UPDATE_PHOTO_SUBJECTS_SNAPSHOT=1` writes it again.
fn kept(main: &str, csrf: &str) {
    let content = main.split_once('>').unwrap().1;
    let content = content.split_once("</main>").unwrap().0.trim();
    let lines: Vec<&str> = content.lines().map(str::trim_end).collect();
    let page = (lines.join("\n") + "\n").replace(csrf, "CSRF");
    if std::env::var_os("UPDATE_PHOTO_SUBJECTS_SNAPSHOT").is_some() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots");
        std::fs::write(folder.join("photo-subjects-en.html"), page).unwrap();
    } else {
        assert_eq!(page, include_str!("snapshots/photo-subjects-en.html"));
    }
}

/// A subject of another record that the first one does not have.
fn other_subject(library: &Library, own: &[String]) -> (i64, String) {
    let heading = BOOKS
        .iter()
        .map(|book| book.subject)
        .find(|heading| !own.iter().any(|one| one == heading))
        .unwrap();
    (library.id_of(heading), heading.to_owned())
}

/// A server that answers and closes with bytes still on their way makes Firefox show
/// "the connection was reset" in the place of the answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_photograph_is_read_to_its_end_so_that_the_refusal_is_seen() {
    let library = open().await;
    let who = library.sign_in("fictional-shelver").await;
    let phone = [JPEG, &vec![0; 12 * 1024 * 1024]].concat();
    let form = with_photos(&who, &[&phone, &phone, &phone]);
    let (whole, taken) = (form.len(), Arc::new(AtomicUsize::new(0)));
    let chunks: Vec<Vec<u8>> = form.chunks(64 * 1024).map(<[u8]>::to_vec).collect();
    let counter = Arc::clone(&taken);
    let chunks = futures_util::stream::iter(chunks.into_iter().map(move |chunk| {
        counter.fetch_add(chunk.len(), Ordering::Relaxed);
        Ok::<_, std::io::Error>(chunk)
    }));
    let body = Body::from_stream(chunks);
    let read = library
        .request("POST", SCREEN, &who.cookie, PHOTOS, body)
        .await;
    assert_eq!(read.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert!(read.body.contains("Nothing was sent to the provider"));
    assert_eq!(taken.load(Ordering::Relaxed), whole);
    assert_eq!(library.asked.load(Ordering::Relaxed), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn every_refusal_says_what_to_do_and_changes_nothing() {
    let library = open().await;
    let who = library.sign_in("fictional-shelver").await;
    let before = library.subjects();
    let large = [JPEG, &vec![0; 2 * 1024 * 1024]].concat();
    for (photos, status) in [
        (vec![], StatusCode::UNPROCESSABLE_ENTITY),
        (vec![b"GIF89a".as_slice()], StatusCode::UNPROCESSABLE_ENTITY),
        (vec![JPEG; 4], StatusCode::PAYLOAD_TOO_LARGE),
        (vec![&large], StatusCode::PAYLOAD_TOO_LARGE),
    ] {
        let read = library.read(&who, &photos, None).await;
        assert_eq!(read.status, status);
        assert!(read.body.contains("Nothing was sent to the provider"));
    }
    assert_eq!(library.asked.load(Ordering::Relaxed), 0);

    let limit = DailyLimit {
        of: LimitOf::Operator,
        limit: 7,
    };
    for (reading, status, said) in [
        (Ok(vec![]), StatusCode::OK, "found no subject"),
        (
            Err(CaptureApprovalError::Unavailable),
            StatusCode::SERVICE_UNAVAILABLE,
            "No suggestion came back",
        ),
        (
            Err(CaptureApprovalError::Provider(AiCause::Limit)),
            StatusCode::SERVICE_UNAVAILABLE,
            "reached its limit",
        ),
        (
            Err(CaptureApprovalError::Provider(AiCause::Key)),
            StatusCode::SERVICE_UNAVAILABLE,
            "refused the library",
        ),
        (
            Err(CaptureApprovalError::Provider(AiCause::Network)),
            StatusCode::SERVICE_UNAVAILABLE,
            "did not answer. Wait a few minutes and try again",
        ),
        (
            Err(CaptureApprovalError::Denied),
            StatusCode::FORBIDDEN,
            "no longer has the cataloging permission",
        ),
        (
            Err(CaptureApprovalError::DailyLimit(limit)),
            StatusCode::TOO_MANY_REQUESTS,
            "your daily limit of AI requests (7)",
        ),
    ] {
        let read = library.read(&who, &[JPEG], Some(reading)).await;
        assert_eq!(read.status, status);
        assert!(read.body.contains(said), "{said}: {}", read.body);
    }

    let none = library.add(&who, &[]).await;
    assert_eq!(none.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(none.body.contains("No subject was marked"));
    let gone = library
        .add(&who, &[other_subject(&library, &before).0, 9_999])
        .await;
    assert_eq!(gone.status, StatusCode::CONFLICT);
    assert!(gone.body.contains("no longer in the library"));
    let forged = Person {
        cookie: who.cookie.clone(),
        csrf: "forged".into(),
    };
    assert_eq!(
        library.add(&forged, &[1]).await.status,
        StatusCode::FORBIDDEN
    );
    let read = library.read(&forged, &[JPEG], None).await;
    assert_eq!(read.status, StatusCode::FORBIDDEN);
    assert_eq!(library.subjects(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_screen_needs_the_function_and_the_permission() {
    let library = open().await;
    let who = library.sign_in("fictional-shelver").await;
    let desk = library.sign_in("fictional-desk").await;
    let signed_out = library.send(SCREEN, "", None).await;
    assert_eq!(signed_out.location, "/equipe/login");
    let refused = library.get(&desk, SCREEN).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    let read = library.read(&desk, &[JPEG], None).await;
    assert_eq!(read.status, StatusCode::FORBIDDEN);
    assert_eq!(library.add(&desk, &[1]).await.status, StatusCode::FORBIDDEN);
    let gone = "/equipe/acervo/instancia/999/assuntos-por-foto";
    assert_eq!(library.get(&who, gone).await.status, StatusCode::NOT_FOUND);

    library.station.close();
    assert_eq!(
        library.get(&who, SCREEN).await.status,
        StatusCode::NOT_FOUND
    );
    let listing = library.get(&who, "/equipe/acervo").await.body;
    assert!(!listing.contains("assuntos-por-foto"));
}
