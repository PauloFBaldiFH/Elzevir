// SPDX-License-Identifier: GPL-3.0-or-later
//! A whole server with the assistant in service, over a fictional catalog and a provider
//! of the test's choice.

#[path = "../files_desk/mod.rs"]
pub(crate) mod files_desk;

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use elzevir::ai_center::{AiCenter, Provider};
use elzevir::capture_provider::Quota;
use elzevir_app::ai_center::{AiCenterStore, AiChange, AiConnection, AiProtocol};
use elzevir_app::ai_control::AiControl;
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::memory::{MemoryProbe, MemoryReport};
use elzevir_app::staff::{Permission, StaffDirectory as _, StaffId, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use elzevir_web::{AppState, OpacPorts, StaffPorts, WebConfig, router};
use elzevir_web_templates::I18n;
use http_body_util::BodyExt as _;
use tower::ServiceExt as _;

use crate::fictional_catalog::{Book, stock};

pub(crate) const PANEL: &str = "/equipe/ia/assistente";
pub(crate) const LOGINS: [(&str, Permission); 3] = [
    ("fictional-system", Permission::System),
    ("fictional-desk", Permission::Assistant),
    ("fictional-shelver", Permission::Cataloguing),
];

/// Where the conversation goes.
#[derive(Clone, Copy)]
pub(crate) struct Connection<'a> {
    pub(crate) provider: &'a str,
    pub(crate) protocol: AiProtocol,
    pub(crate) endpoint: &'a str,
    pub(crate) model: &'a str,
    pub(crate) key: &'a str,
}

/// A provider that no test ever reaches.
pub(crate) const NOWHERE: Connection<'_> = Connection {
    provider: "Example",
    protocol: AiProtocol::ChatCompletions,
    endpoint: "https://never-contact.example.org/v1/chat/completions",
    model: "example/talker",
    key: "fictional-key-0123456789-wxyz",
};

struct NoCounters;
impl MemoryProbe for NoCounters {
    fn report(&self) -> MemoryReport {
        MemoryReport {
            allocator: "system",
            counters: None,
        }
    }
}

/// A server over a real store and a real index.
pub(crate) struct Site<P> {
    pub(crate) app: Router,
    pub(crate) dir: tempfile::TempDir,
    pub(crate) store: Arc<ElzevirStore>,
    pub(crate) center: Arc<AiCenter>,
    pub(crate) provider: P,
    pub(crate) admin: StaffId,
}

pub(crate) struct Person {
    pub(crate) cookie: String,
    pub(crate) csrf: String,
}

pub(crate) struct Answer {
    pub(crate) status: StatusCode,
    pub(crate) cookies: Vec<String>,
    pub(crate) body: String,
}

/// An institution with these books and a conversation in service with `provider`.
pub(crate) fn open<P: Provider + Clone + 'static>(
    provider: P,
    connection: Connection<'_>,
    t: I18n,
    books: &[Book],
) -> Site<P> {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(
        ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap(),
    );
    let password_hash = hash_password("s3cret").unwrap();
    for (login, permission) in LOGINS {
        let create = WriteCommand::Staff(StaffCommand::Create {
            login: login.into(),
            password_hash: password_hash.clone(),
            permissions: [Permission::StaffInterface, permission].into(),
        });
        store.submit(create).unwrap().wait().unwrap();
    }
    let admin = store.by_login(LOGINS[0].0).unwrap().unwrap().id;
    let index = Arc::new(stock(dir.path(), &store, books));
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
        t,
        WebConfig::default(),
    )
    .with_staff_profiles(Arc::clone(&store) as _)
    .with_patrons(Arc::clone(&store) as _)
    .with_loans(Arc::clone(&store) as _)
    .with_reports(Arc::clone(&store) as _)
    .with_repository_desk(files_desk::files_desk(&store))
    .with_trail(Arc::clone(&store) as _)
    .with_pending(Arc::clone(&store) as _)
    .with_calendar(Arc::clone(&store) as _)
    .with_circulation_settings(Arc::clone(&store) as _)
    .with_catalog_settings(Arc::clone(&store) as _);
    let quota = Quota {
        file: None,
        zone: jiff::tz::TimeZone::UTC,
    };
    let stations = (state.photo_station(), state.assistant_station());
    let center = Arc::new(AiCenter::new(
        dir.path(),
        Arc::clone(&store),
        stations,
        quota,
        Arc::new(provider.clone()),
    ));
    let site = Site {
        app: router(state.with_ai_center(Arc::clone(&center) as _)),
        dir,
        store,
        center,
        provider,
        admin,
    };
    let to = AiConnection {
        provider: connection.provider.into(),
        protocol: connection.protocol,
        endpoint: connection.endpoint.into(),
    };
    let revision = site.center.view().unwrap().settings.revision;
    let key = Some(connection.key);
    site.center.connect(admin, revision, to, key).unwrap();
    site.change(AiChange::Models {
        conversation: Some(connection.model.into()),
        photos: None,
        suggestions: None,
    });
    let tested = tokio::runtime::Handle::current().block_on(site.center.test(admin));
    tested.unwrap();
    site.change(AiChange::Functions {
        conversation: true,
        photos: false,
        suggestions: false,
    });
    site.change(AiChange::TurnOn);
    site
}

impl<P> Site<P> {
    pub(crate) fn database(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    /// Gives an account one more permission, for its next session.
    pub(crate) fn grant(&self, login: &str, permission: Permission) {
        let sql = "INSERT INTO staff_permissions (staff_id, permission)
                   SELECT id, ?2 FROM staff_accounts WHERE login = ?1";
        let given = self
            .database()
            .execute(sql, [login, permission.as_str()])
            .unwrap();
        assert_eq!(given, 1);
    }

    pub(crate) fn change(&self, change: AiChange) {
        tokio::task::block_in_place(|| {
            let revision = self.store.ai_settings().unwrap().revision;
            AiControl::change(&*self.center, self.admin, revision, change).unwrap();
        });
    }

    pub(crate) async fn send(
        &self,
        path: &str,
        cookie: &str,
        csrf: &str,
        form: Option<&str>,
    ) -> Answer {
        let request = Request::builder()
            .method(if form.is_some() { "POST" } else { "GET" })
            .uri(path)
            .header(header::HOST, "library.example.org")
            .header(header::COOKIE, cookie)
            .header("x-elzevir-csrf", csrf)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(form.unwrap_or_default().to_owned()))
            .unwrap();
        let answer = self.app.clone().oneshot(request).await.unwrap();
        let (parts, body) = answer.into_parts();
        let body = body.collect().await.unwrap().to_bytes();
        Answer {
            status: parts.status,
            cookies: parts
                .headers
                .get_all(header::SET_COOKIE)
                .iter()
                .map(|value| value.to_str().unwrap())
                .map(|value| value.split(';').next().unwrap().to_owned())
                .collect(),
            body: String::from_utf8_lossy(&body).into_owned(),
        }
    }

    pub(crate) async fn sign_in(&self, login: &str) -> Person {
        let page = self.send("/equipe/login", "", "", None).await;
        let form = format!(
            "login={login}&password=s3cret&csrf={}",
            value(&page.body, "csrf")
        );
        let cookie = page.cookies.first().unwrap();
        let signed = self.send("/equipe/login", cookie, "", Some(&form)).await;
        let cookie = signed
            .cookies
            .iter()
            .find(|cookie| cookie.starts_with("elzevir_session="))
            .expect("a session")
            .clone();
        let bar = self.send("/equipe/barra", &cookie, "", None).await;
        Person {
            cookie,
            csrf: value(&bar.body, "csrf"),
        }
    }

    pub(crate) async fn get(&self, who: &Person, path: &str) -> Answer {
        self.send(path, &who.cookie, &who.csrf, None).await
    }

    /// The field of the panel that says who answers, or an empty one without a panel.
    pub(crate) async fn destination(&self, who: &Person) -> String {
        let panel = self.get(who, PANEL).await.body;
        let to = if panel.contains("name=\"destino\"") {
            value(&panel, "destino")
        } else {
            String::new()
        };
        format!("destino={}", to.replace(' ', "+"))
    }

    pub(crate) async fn ask(&self, who: &Person, question: &str) -> Answer {
        let to = self.destination(who).await;
        let form = format!("pergunta={}&{to}", question.replace(' ', "+"));
        self.send(PANEL, &who.cookie, &who.csrf, Some(&form)).await
    }

    pub(crate) async fn answer(&self, who: &Person) -> String {
        // No piece is newer than this one, so only the end comes.
        let path = format!("{PANEL}/resposta?visto={}", u64::MAX);
        let mut answer = self.get(who, &path).await;
        // A real provider may take longer than one request waits.
        for _ in 0..8 {
            if answer.status != StatusCode::ACCEPTED {
                break;
            }
            answer = self.get(who, &path).await;
        }
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        assert!(!answer.body.contains("data-waiting"), "{}", answer.body);
        answer.body
    }

    /// Asks and waits for the whole conversation.
    pub(crate) async fn talk(&self, who: &Person, question: &str) -> String {
        let asked = self.ask(who, question).await;
        assert_eq!(asked.status, StatusCode::ACCEPTED, "{}", asked.body);
        self.answer(who).await
    }
}

/// The value of the first hidden field with this name.
pub(crate) fn value(html: &str, name: &str) -> String {
    let after = html
        .split_once(&format!("name=\"{name}\" value=\""))
        .expect("the page has the field")
        .1;
    after.split_once('"').unwrap().0.to_owned()
}
