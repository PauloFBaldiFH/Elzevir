// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use axum::{Router, body::Bytes, extract::Path, routing};
use std::{collections::BTreeMap, sync::Mutex as Shared};

/// A stand-in for Google: the accounts service and the part of Drive that is used.
#[derive(Default)]
struct Fake {
    /// The challenge of the link that the person opened.
    challenge: String,
    /// Identity, parent, name and content. A folder has no content.
    files: BTreeMap<String, (String, String, Option<Bytes>)>,
    issued: u32,
    withdrawn: bool,
    full: bool,
    without_permission: bool,
    /// Times that Drive still answers that it is off.
    off: u32,
}
const ID: &str = "1234567890-fictional.apps.googleusercontent.com";

fn key() -> Key {
    Key::new(ID, " GOCSPX-fictional\n").unwrap()
}

fn permission() -> Permission {
    Permission {
        key: key(),
        refresh: Zeroizing::new("lasting".into()),
    }
}

fn nothing_else(link: &str) -> Result<(), String> {
    panic!("another link: {link}")
}

async fn about(State(world): State<World>) -> axum::response::Response {
    let mut fake = world.lock().unwrap();
    if fake.off > 0 {
        fake.off -= 1;
        return json(
            StatusCode::FORBIDDEN,
            &serde_json::json!({"error":{"code":403,"status":"PERMISSION_DENIED",
                "errors":[{"reason":"accessNotConfigured"}]}}),
        );
    }
    json(
        StatusCode::OK,
        &serde_json::json!({"user":{"emailAddress":"biblioteca@example.org"}}),
    )
}

type World = Arc<Shared<Fake>>;

fn json(status: StatusCode, value: &serde_json::Value) -> axum::response::Response {
    (status, value.to_string()).into_response()
}

fn pairs(text: &str) -> BTreeMap<String, String> {
    url::form_urlencoded::parse(text.as_bytes())
        .into_owned()
        .collect()
}

async fn token(State(world): State<World>, body: String) -> axum::response::Response {
    let asked = pairs(&body);
    let mut fake = world.lock().unwrap();
    assert_eq!(asked["client_id"], ID);
    if asked["client_secret"] != "GOCSPX-fictional" {
        return json(
            StatusCode::UNAUTHORIZED,
            &serde_json::json!({"error":"invalid_client"}),
        );
    }
    let granted = match asked["grant_type"].as_str() {
        "authorization_code" => {
            assert!(asked["redirect_uri"].starts_with("http://127.0.0.1:"));
            asked["code"] == "good/code"
                && URL_SAFE_NO_PAD.encode(Sha256::digest(&asked["code_verifier"])) == fake.challenge
        }
        "refresh_token" => asked["refresh_token"] == "lasting" && !fake.withdrawn,
        _ => false,
    };
    if !granted {
        return json(
            StatusCode::BAD_REQUEST,
            &serde_json::json!({"error":"invalid_grant"}),
        );
    }
    fake.issued += 1;
    let scope = if fake.without_permission {
        "openid"
    } else {
        SCOPE
    };
    json(
        StatusCode::OK,
        &serde_json::json!({"access_token":format!("access-{}", fake.issued),
            "refresh_token":"lasting","expires_in":3599,"scope":scope,"token_type":"Bearer"}),
    )
}

fn allowed(fake: &Fake, headers: &HeaderMap) -> bool {
    let sent = headers[header::AUTHORIZATION].to_str().unwrap();
    sent == format!("Bearer access-{}", fake.issued) && !fake.withdrawn
}

fn described(
    id: &str,
    (parent, name, content): &(String, String, Option<Bytes>),
) -> serde_json::Value {
    let mut value = serde_json::json!({"id":id,"name":name,"parents":[parent],
        "modifiedTime":"2026-12-22T12:00:00.000Z",
        "mimeType":"application/vnd.google-apps.folder"});
    if let Some(content) = content {
        value["mimeType"] = "application/octet-stream".into();
        value["size"] = content.len().to_string().into();
    }
    value
}

async fn list(
    State(world): State<World>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> axum::response::Response {
    let fake = world.lock().unwrap();
    if !allowed(&fake, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let asked = pairs(&query.unwrap());
    let files = fake
        .files
        .iter()
        .filter(|(_, (parent, name, _))| {
            let q = &asked["q"];
            q.contains(&format!("'{parent}' in parents"))
                && (!q.contains("name") || q.contains(&format!("'{name}'")))
        })
        .map(|(id, file)| described(id, file))
        .collect::<Vec<_>>();
    json(StatusCode::OK, &serde_json::json!({ "files": files }))
}

async fn folder(
    State(world): State<World>,
    headers: HeaderMap,
    body: String,
) -> axum::response::Response {
    let mut fake = world.lock().unwrap();
    if !allowed(&fake, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let asked: serde_json::Value = serde_json::from_str(&body).unwrap();
    let id = format!("id{}", fake.files.len());
    let file = (
        asked["parents"][0].as_str().unwrap_or("root").to_owned(),
        asked["name"].as_str().unwrap().to_owned(),
        None,
    );
    let answer = described(&id, &file);
    fake.files.insert(id, file);
    json(StatusCode::OK, &answer)
}

async fn upload(
    State(world): State<World>,
    headers: HeaderMap,
    body: Bytes,
) -> axum::response::Response {
    let mut fake = world.lock().unwrap();
    if !allowed(&fake, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if fake.full {
        return json(
            StatusCode::FORBIDDEN,
            &serde_json::json!({"error":{"code":403,"errors":[{"reason":"storageQuotaExceeded"}]}}),
        );
    }
    let kind = headers[header::CONTENT_TYPE].to_str().unwrap();
    let boundary = format!("--{}", kind.split("boundary=").nth(1).unwrap());
    // Two parts: what the file is, and its bytes.
    let find = |from: usize, wanted: &[u8]| {
        body[from..]
            .windows(wanted.len())
            .position(|part| part == wanted)
            .unwrap()
            + from
    };
    let first = find(0, b"\r\n\r\n") + 4;
    let end = find(first, format!("\r\n{boundary}").as_bytes());
    let about: serde_json::Value = serde_json::from_slice(&body[first..end]).unwrap();
    let second = find(end, b"\r\n\r\n") + 4;
    let last = find(second, format!("\r\n{boundary}").as_bytes());
    let id = format!("id{}", fake.files.len());
    let file = (
        about["parents"][0].as_str().unwrap().to_owned(),
        about["name"].as_str().unwrap().to_owned(),
        Some(body.slice(second..last)),
    );
    let answer = described(&id, &file);
    fake.files.insert(id, file);
    json(StatusCode::OK, &answer)
}

async fn read(
    State(world): State<World>,
    Path(id): Path<String>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> axum::response::Response {
    let fake = world.lock().unwrap();
    if !allowed(&fake, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match fake.files.get(&id) {
        None => StatusCode::NOT_FOUND.into_response(),
        Some((_, _, Some(content))) if query.unwrap().contains("alt=media") => {
            content.clone().into_response()
        }
        Some(file) => json(StatusCode::OK, &described(&id, file)),
    }
}

async fn stand_in() -> (World, Service) {
    let world = World::default();
    let router = Router::new()
        .route("/token", routing::post(token))
        .route("/drive/v3/about", routing::get(about))
        .route("/drive/v3/files", routing::get(list).post(folder))
        .route("/drive/v3/files/{id}", routing::get(read))
        .route("/upload/drive/v3/files", routing::post(upload))
        .layer(axum::extract::DefaultBodyLimit::disable())
        .with_state(Arc::clone(&world));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    drop(rustls::crypto::ring::default_provider().install_default());
    let service = Service {
        token: format!("{base}/token"),
        api: base,
        client: reqwest::Client::builder().no_proxy().build().unwrap(),
        pace: Duration::from_millis(20),
    };
    (world, service)
}

/// Opens the link as Google would, and answers with this query and the state of the link.
async fn answer(link: &str, query: &str) -> Result<(), String> {
    let (address, state) = redirect(link).unwrap();
    let pasted = format!("{address}?state={state}&{query}");
    let link = link.to_owned();
    tokio::task::spawn_blocking(move || deliver(&link, &pasted))
        .await
        .unwrap()
}

#[tokio::test]
async fn a_person_authorizes_and_the_copies_go_to_their_folder() {
    let (world, service) = stand_in().await;
    let waiting = Authorization::open(key()).await.unwrap();
    let link = waiting.link();
    assert!(is_link(&link));
    let asked = pairs(link.split_once('?').unwrap().1);
    assert_eq!(asked["scope"], SCOPE);
    assert_eq!(asked["code_challenge_method"], "S256");
    world
        .lock()
        .unwrap()
        .challenge
        .clone_from(&asked["code_challenge"]);
    let (done, sent) = tokio::join!(
        waiting.finish(&service, nothing_else),
        answer(&link, "code=good%2Fcode")
    );
    sent.unwrap();
    let (account, permission) = done.unwrap();
    assert_eq!(account, "biblioteca@example.org");
    assert_eq!(permission.refresh.as_str(), "lasting");

    let op = service.operator(&permission).unwrap();
    op.create_dir("/").await.unwrap();
    let data = b"fictional backup".to_vec();
    let digest = super::super::hash(&data);
    super::super::put(&op, data.clone(), &digest).await.unwrap();
    // The same file again finds the first one.
    super::super::put(&op, data.clone(), &digest).await.unwrap();
    {
        let fake = world.lock().unwrap();
        let named = |wanted: &str| {
            fake.files
                .values()
                .filter(|(_, name, _)| name == wanted)
                .collect::<Vec<_>>()
        };
        assert_eq!(named(FOLDER).len(), 1);
        assert_eq!(named(FOLDER)[0].0, "root");
        assert_eq!(named(&digest).len(), 1);
    }
    // A new process only has the lasting permission.
    let op = service.operator(&permission).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("backup.elzevir.zst");
    super::super::get(&op, &digest, &path).await.unwrap();
    assert_eq!(std::fs::read(path).unwrap(), data);
}

#[tokio::test]
async fn a_full_account_and_a_withdrawn_permission_are_told_apart() {
    let (world, service) = stand_in().await;
    let data = b"fictional backup".to_vec();
    let digest = super::super::hash(&data);
    world.lock().unwrap().full = true;
    let op = service.operator(&permission()).unwrap();
    assert_eq!(
        super::super::put(&op, data.clone(), &digest)
            .await
            .unwrap_err(),
        FULL
    );
    world.lock().unwrap().withdrawn = true;
    for op in [op, service.operator(&permission()).unwrap()] {
        assert_eq!(
            super::super::put(&op, data.clone(), &digest)
                .await
                .unwrap_err(),
            DENIED
        );
    }
}

#[tokio::test]
async fn a_refusal_and_an_unmarked_permission_keep_nothing() {
    let (world, service) = stand_in().await;
    let waiting = Authorization::open(key()).await.unwrap();
    let link = waiting.link();
    let gone = link.clone();
    let (done, sent) = tokio::join!(
        waiting.finish(&service, nothing_else),
        tokio::task::spawn_blocking(move || give_up(&link))
    );
    sent.unwrap().unwrap();
    assert_eq!(done.err().unwrap(), REFUSED);
    // Nobody listens any more.
    assert_eq!(
        answer(&gone, "code=good%2Fcode").await.unwrap_err(),
        EXPIRED
    );

    let waiting = Authorization::open(key()).await.unwrap();
    let link = waiting.link();
    {
        let mut fake = world.lock().unwrap();
        fake.challenge = pairs(link.split_once('?').unwrap().1)["code_challenge"].clone();
        fake.without_permission = true;
    }
    let (done, sent) = tokio::join!(
        waiting.finish(&service, nothing_else),
        answer(&link, "code=good%2Fcode")
    );
    sent.unwrap();
    assert_eq!(done.err().unwrap(), REFUSED);
}

#[tokio::test]
async fn only_the_answer_to_this_link_is_taken() {
    let waiting = Authorization::open(key()).await.unwrap();
    let link = waiting.link();
    let (address, state) = redirect(&link).unwrap();
    for pasted in [
        String::new(),
        "https://example.org".into(),
        format!("{address}?code=other"),
        format!("{address}?state=other&code=other"),
        format!("https://127.0.0.1/?state={state}&code=other"),
        format!("http://127.0.0.1:1/?state={state}&code=other"),
    ] {
        assert!(deliver(&link, &pasted).is_err(), "{pasted}");
    }
    assert!(!is_link("https://accounts.google.com/other"));
    assert!(!is_link(&link.replace("127.0.0.1", "example.org")));
    // A stranger that finds the address does not know the state.
    let (sender, mut answers) = mpsc::channel(1);
    let refused = received(
        State(Arc::new(Waiting { state, sender })),
        RawQuery(Some("state=guess&code=theirs".into())),
        HeaderMap::new(),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    assert!(answers.try_recv().is_err());
}

#[tokio::test]
async fn a_drive_that_is_off_shows_its_page_and_goes_on_when_it_is_turned_on() {
    let (world, service) = stand_in().await;
    for gives_up in [false, true] {
        let waiting = Authorization::open(key()).await.unwrap();
        let link = waiting.link();
        {
            let mut fake = world.lock().unwrap();
            fake.challenge = pairs(link.split_once('?').unwrap().1)["code_challenge"].clone();
            fake.off = if gives_up { u32::MAX } else { 3 };
        }
        let shown = Shared::new(Vec::new());
        let leaving = link.clone();
        let show = |page: &str| {
            assert!(is_link(page) && is_activation(page));
            shown.lock().unwrap().push(page.to_owned());
            if gives_up {
                let link = leaving.clone();
                std::thread::spawn(move || give_up(&link).unwrap());
            }
            Ok(())
        };
        let (done, sent) = tokio::join!(
            waiting.finish(&service, show),
            answer(&link, "code=good%2Fcode")
        );
        sent.unwrap();
        assert_eq!(
            *shown.lock().unwrap(),
            [
                "https://console.cloud.google.com/apis/library/drive.googleapis.com?project=1234567890"
            ]
        );
        if gives_up {
            assert_eq!(done.err().unwrap(), REFUSED);
        } else {
            assert_eq!(done.unwrap().0, "biblioteca@example.org");
        }
    }
}

#[tokio::test]
async fn a_code_that_google_does_not_know_is_told_apart() {
    let (world, service) = stand_in().await;
    let waiting = Authorization::open(Key::new(ID, "other").unwrap())
        .await
        .unwrap();
    let link = waiting.link();
    world.lock().unwrap().challenge =
        pairs(link.split_once('?').unwrap().1)["code_challenge"].clone();
    let (done, sent) = tokio::join!(
        waiting.finish(&service, nothing_else),
        answer(&link, "code=good%2Fcode")
    );
    sent.unwrap();
    assert_eq!(done.err().unwrap(), WRONG_KEY);

    for (id, secret) in [
        ("", "x"),
        ("biblioteca@example.org", "x"),
        (".apps.googleusercontent.com", "x"),
        ("a/b.apps.googleusercontent.com", "x"),
        (ID, ""),
        (ID, "two words"),
    ] {
        assert!(Key::new(id, secret).is_err(), "{id} {secret}");
    }
    let file =
        format!(r#"{{"installed":{{"client_id":"{ID}","project_id":"p","client_secret":"s"}}}}"#);
    assert_eq!(Key::from_file(file.as_bytes()).unwrap().id(), ID);
    assert!(Key::from_file(file.replace("installed", "web").as_bytes()).is_err());
    assert!(!is_activation(
        "https://console.cloud.google.com/apis/library/other"
    ));
}
