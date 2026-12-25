// SPDX-License-Identifier: GPL-3.0-or-later
//! The language of each OPAC visitor (docs/specs/opac/language.md; evolution roadmap item
//! W4-10). The acceptance proof: a server that offers two languages answers every public
//! address in both, in alternating order and also from memory, exactly as a server that
//! has only that language does.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

mod common;
mod running_server;

use std::num::NonZeroUsize;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogReader, WorkChange, WorkUpdate};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::content_translations::ContentTranslation;
use elzevir_app::contents::{
    BlockPlace, ContentAudience, ContentBody, ContentCommand, ContentDates, ContentDraft,
    ContentLibrary, ContentOutput, ContentText, ContentTitle,
};
use elzevir_app::memory::{MemoryProbe, MemoryReport};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::record_lists::{
    LibraryListChange, LibraryListCommand, LibraryListOutput, LibraryLists,
};
use elzevir_app::search::{IndexOptions, index_pending};
use elzevir_app::staff::{Permission, StaffId, hash_password};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::language::{Language, LanguageSelector, OpacLanguages};
use elzevir_domain::patron::Enrolment;
use elzevir_domain::record_list::{ListName, ListSort};
use elzevir_search::TantivyIndex;
use elzevir_store::ElzevirStore;
use elzevir_web::{AppState, OpacPorts, StaffPorts, WebConfig, router};
use elzevir_web_templates::I18n;
use http_body_util::BodyExt;
use jiff::Timestamp;
use jiff::civil::date;
use tower::ServiceExt;

const PASSWORD: &str = "leitura-segura";

struct NoCounters;

impl MemoryProbe for NoCounters {
    fn report(&self) -> MemoryReport {
        MemoryReport {
            allocator: "system",
            counters: None,
        }
    }
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// The 200 records of the staff export with a published list of the first ones, a news
/// item, a page, a block in each place the reader of any page sees, and a patron who can
/// sign in.
fn library() -> (tempfile::TempDir, Arc<ElzevirStore>, Arc<TantivyIndex>) {
    let (dir, store) = common::imported();
    let WriteOutput::StaffCreated(editor) = submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "all".to_owned(),
            password_hash: hash_password(PASSWORD).unwrap(),
            permissions: Permission::ALL.into(),
        }),
    ) else {
        panic!("no account");
    };
    contents(&store, editor);
    library_list(&store, editor);
    patron(&store);
    let mut index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    let store = Arc::new(store);
    index.follow_visibility(Arc::clone(&store) as _);
    let options = IndexOptions {
        parallelism: Parallelism::Serial,
        batch: NonZeroUsize::new(1024).unwrap(),
    };
    index_pending(&*store, &*store, &index, &options).unwrap();
    (dir, store, Arc::new(index))
}

/// Every text has a notice, whose label is the interface's. The first ones say something
/// else in English, and the others are read in the library's words by everyone.
fn contents(store: &ElzevirStore, editor: StaffId) {
    for (title, dates) in [
        (
            "Holiday hours",
            ContentDates::news(date(2020, 1, 1), None).unwrap(),
        ),
        ("About the library", ContentDates::listed_page()),
        ("Foot", ContentDates::Block(BlockPlace::OpacFooter)),
        ("Sign-in", ContentDates::Block(BlockPlace::OpacSignIn)),
        ("Home", ContentDates::Block(BlockPlace::OpacHome)),
    ] {
        let text = format!("> [!TIP]\n> {title}: fictional text.");
        let created = store
            .change(
                editor,
                ContentCommand::Create {
                    draft: ContentDraft {
                        dates,
                        title: ContentTitle::new(title).unwrap(),
                        body: ContentBody::Markdown(ContentText::new(&text).unwrap()),
                        audience: ContentAudience::Opac,
                        branch: None,
                        position: None,
                    },
                    slug: None,
                    author: editor,
                    at: Timestamp::from_second(1_796_000_000).unwrap(),
                },
            )
            .unwrap();
        let ContentOutput::Created(id) = created else {
            panic!("{created:?}");
        };
        if matches!(title, "Holiday hours" | "About the library" | "Foot") {
            let command = ContentCommand::Translate {
                id,
                language: Language::English,
                row_version: 0,
                said: ContentTranslation {
                    title: ContentTitle::new(&format!("{title} (English)")).unwrap(),
                    body: ContentBody::Markdown(ContentText::new("In English.").unwrap()),
                },
                author: editor,
                at: Timestamp::from_second(1_796_000_000).unwrap(),
            };
            store.change(editor, command).unwrap();
        }
    }
}

fn library_list(store: &ElzevirStore, editor: StaffId) {
    let change = |change| {
        store
            .change_library_list(
                editor,
                LibraryListCommand {
                    change,
                    at: Timestamp::from_second(1_796_000_000).unwrap(),
                },
            )
            .unwrap()
    };
    let LibraryListOutput::Saved(list) = change(LibraryListChange::Create {
        name: ListName::parse("Fictional picks").unwrap(),
        sort: ListSort::Title,
        instances: vec![InstanceId(1), InstanceId(2)],
    }) else {
        panic!("no list");
    };
    change(LibraryListChange::Publish {
        list,
        published: true,
    });
}

/// The patron Ana Souza, card 000123.
fn patron(store: &ElzevirStore) {
    let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
        store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Fictional branch".to_owned(),
        }),
    ) else {
        panic!("no branch");
    };
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Fictional category".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
        store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "000123".to_owned(),
            surname: "Souza".to_owned(),
            first_name: Some("Ana".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch,
            category,
            enrolled: date(2026, 1, 31),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no patron");
    };
    submit(
        store,
        WriteCommand::Patrons(PatronCommand::SetPassword {
            patron,
            password_hash: Some(hash_password(PASSWORD).unwrap()),
        }),
    );
}

/// The web of a library whose own language is `own`, as the binary puts it together.
fn state(store: &Arc<ElzevirStore>, index: &Arc<TantivyIndex>, own: Language) -> AppState {
    AppState::new(
        Arc::clone(store) as _,
        Arc::new(NoCounters),
        OpacPorts {
            catalog: Arc::clone(store) as _,
            index: Arc::clone(index) as _,
        },
        StaffPorts {
            listing: Arc::clone(store) as _,
            records: Arc::clone(store) as _,
            editor: Arc::clone(store) as _,
            suggestions: Arc::clone(store) as _,
            items: Arc::clone(store) as _,
            statements: Arc::clone(store) as _,
            history: Arc::clone(store) as _,
            authorities: Arc::clone(store) as _,
            work_lists: Arc::clone(store) as _,
        },
        I18n::of(own).unwrap(),
        WebConfig {
            secure_cookies: false,
            ..WebConfig::default()
        },
    )
    .with_board(Arc::clone(store) as _)
    .with_contents(Arc::clone(store) as _)
    .with_library_lists(Arc::clone(store) as _)
    .with_patron_lists(Arc::clone(store) as _)
    .with_suggestions(Arc::clone(store) as _)
    .with_covers(Arc::clone(store) as _)
    .with_hosts(Arc::clone(store) as _)
    .with_links(Arc::clone(store) as _)
    .with_appearance(Arc::clone(store) as _)
    .with_opac_rules(Arc::clone(store) as _)
    .with_circulation_settings(Arc::clone(store) as _)
    .with_patrons(Arc::clone(store) as _)
    .with_loans(Arc::clone(store) as _)
    .with_patron_accounts(Arc::clone(store) as _)
    .with_detail_requests(Arc::clone(store) as _)
    .with_erasure_requests(Arc::clone(store) as _)
    .with_own_enrolments(Arc::clone(store) as _)
}

fn both() -> Option<OpacLanguages> {
    OpacLanguages::of(&[Language::Portuguese, Language::English])
}

/// What a browser sees of an answer.
#[derive(Debug, PartialEq, Eq)]
struct Answer {
    status: StatusCode,
    location: Option<String>,
    page: bool,
    body: String,
}

struct Site {
    router: Router,
    runtime: tokio::runtime::Runtime,
}

/// The answer of a page before its random form tokens are taken out, and its headers.
struct Raw {
    answer: Answer,
    vary: Vec<String>,
    content_language: Option<String>,
    cookie: Option<String>,
    /// The language the browser is told to remember.
    remembered: Option<String>,
}

impl Site {
    fn new(state: AppState) -> Self {
        Self {
            router: router(state),
            // The store's writer is waited for synchronously, which cannot happen inside a
            // runtime, so the tests stay synchronous.
            runtime: tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap(),
        }
    }

    fn ask(&self, request: Request<Body>) -> Raw {
        self.runtime.block_on(async {
            let response = self.router.clone().oneshot(request).await.unwrap();
            let headers = response.headers().clone();
            let one = |name| {
                headers
                    .get(name)
                    .map(|value| value.to_str().unwrap().to_owned())
            };
            let status = response.status();
            let bytes = response.into_body().collect().await.unwrap().to_bytes();
            Raw {
                answer: Answer {
                    status,
                    location: one(header::LOCATION),
                    page: one(header::CONTENT_TYPE)
                        .is_some_and(|kind| kind.starts_with("text/html")),
                    body: String::from_utf8_lossy(&bytes).into_owned(),
                },
                vary: headers
                    .get_all(header::VARY)
                    .iter()
                    .map(|value| value.to_str().unwrap().to_owned())
                    .collect(),
                content_language: one(header::CONTENT_LANGUAGE),
                cookie: one(header::SET_COOKIE)
                    .map(|cookie| cookie.split(';').next().unwrap().to_owned()),
                remembered: headers
                    .get_all(header::SET_COOKIE)
                    .iter()
                    .filter_map(|value| value.to_str().unwrap().split(';').next())
                    .find_map(|cookie| cookie.strip_prefix("elzevir_language="))
                    .map(str::to_owned),
            }
        })
    }

    fn get(&self, address: &str, accept: &str, cookie: &str) -> Raw {
        let mut request = Request::get(address).header(header::COOKIE, cookie);
        if !accept.is_empty() {
            request = request.header(header::ACCEPT_LANGUAGE, accept);
        }
        self.ask(request.body(Body::empty()).unwrap())
    }

    /// Signs Ana in; the cookie of her session.
    fn sign_in(&self) -> String {
        let form = self.get("/conta/entrar", "en", "");
        let token = running_server::between(&form.answer.body, "name=\"csrf\" value=\"", '"');
        let signed = self.ask(
            Request::post("/conta/entrar")
                .header(header::COOKIE, form.cookie.as_deref().unwrap())
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "csrf={token}&card=000123&password={PASSWORD}"
                )))
                .unwrap(),
        );
        assert_eq!(signed.answer.status, StatusCode::SEE_OTHER);
        signed.cookie.unwrap()
    }
}

/// `text` without the choice of the language of the notices on the patron's account, which
/// only a library with two languages has (docs/specs/circulation/notice-language.md, item
/// 1); `notice_language_page` proves it in each language.
fn without_notice_language(text: &str) -> String {
    let Some((before, choice)) = text.split_once("<p class=\"due-notice-language\">") else {
        return text.to_owned();
    };
    let (_, after) = choice.split_once("</p>\n").unwrap();
    format!("{before}{after}")
}

/// `text` with each random token of 64 hexadecimal digits taken out: they differ at every
/// request.
fn without_tokens(text: &str) -> String {
    let hexadecimal = |c: char| c.is_ascii_hexdigit();
    text.split_inclusive(|c| !hexadecimal(c))
        .map(|part| {
            let digits = part.trim_end_matches(|c| !hexadecimal(c));
            if digits.len() == 64 {
                part.replacen(digits, "TOKEN", 1)
            } else {
                part.to_owned()
            }
        })
        .collect()
}

fn seen(raw: &Raw) -> Answer {
    Answer {
        status: raw.answer.status,
        location: raw.answer.location.clone(),
        page: raw.answer.page,
        body: without_notice_language(&without_tokens(&raw.answer.body)),
    }
}

/// Every address the web crate routes outside the staff interface, with `1` for each
/// parameter, and searches, records and contents that exist and that do not.
fn public_addresses() -> Vec<String> {
    let mut addresses: Vec<String> = running_server::routed_addresses()
        .into_iter()
        .filter(|address| !address.starts_with("/equipe"))
        .collect();
    addresses.extend(
        [
            "/search?q=brasil",
            "/search?q=brasil&advanced=1",
            "/search?q=zzzzzz",
            "/search?q=brasil&page=2",
            "/search/contagem?q=brasil",
            "/record/2",
            "/record/999999",
            "/record/x",
            "/page/2",
            "/news/999",
            "/listas/999",
            "/conta/reservar/2",
            "/conta/entrar?voltar=/conta",
            "/nothing-here",
        ]
        .map(str::to_owned),
    );
    addresses
}

/// What the page at `address` varies by: the language, and at the address of a record also
/// the form asked for (docs/specs/opac/record-as-data.md, item 3).
fn varies_by(address: &str) -> &'static [&'static str] {
    let path = address.split('?').next().unwrap_or_default();
    match path.strip_prefix("/record/") {
        Some(id) if id.parse::<i64>().is_ok() => &["Accept", "Accept-Language, Cookie"],
        _ => &["Accept-Language, Cookie"],
    }
}

#[test]
fn every_public_page_comes_in_each_visitor_s_language_also_from_memory() {
    let (_dir, store, index) = library();
    // The controls offer one language each, in the same library; the visitor's site offers
    // both.
    let only_english = state(&store, &index, Language::Portuguese);
    let english = Some(OpacLanguages::only(Language::English));
    only_english.offer_languages(english, LanguageSelector::Hidden);
    let english = Site::new(only_english);
    let portuguese = Site::new(state(&store, &index, Language::Portuguese));
    let offering = state(&store, &index, Language::Portuguese);
    // The choice on the page is the one thing a site with one language does not have.
    offering.offer_languages(both(), LanguageSelector::Hidden);
    let site = Site::new(offering);
    let sessions = [&site, &english, &portuguese].map(Site::sign_in);
    let [own, en, pt] = &sessions;
    let addresses = public_addresses();
    assert!(addresses.len() > 80, "{}", addresses.len());
    let mut pages = 0;
    for (cookies, who) in [(["", "", ""], "nobody"), ([own, en, pt], "Ana")] {
        let [own, en, pt] = cookies;
        // Twice, each time starting with the other language: the second answer of a record
        // comes from memory, after the other language's was kept.
        for round in 0..2 {
            for (place, address) in addresses.iter().enumerate() {
                let mut asked = [
                    ("en-US,en;q=0.9,pt;q=0.5", &english, en, "en"),
                    ("pt-PT,en;q=0.5", &portuguese, pt, "pt-BR"),
                ];
                if (place + round) % 2 == 1 {
                    asked.reverse();
                }
                let mut bodies = Vec::new();
                for (accept, control, cookie, tag) in asked {
                    let shown = site.get(address, accept, own);
                    let expected = control.get(address, "", cookie);
                    assert_eq!(
                        seen(&shown),
                        seen(&expected),
                        "{address} for {who} in {tag}"
                    );
                    if shown.answer.page {
                        assert_eq!(shown.content_language.as_deref(), Some(tag), "{address}");
                        assert_eq!(shown.vary, varies_by(address), "{address}");
                        bodies.push(seen(&shown).body);
                    }
                }
                // The two languages are told apart by what they say, not only by a header.
                if let [first, second] = bodies.as_slice()
                    && first.contains("<html")
                {
                    assert_ne!(first, second, "{address}");
                    pages += 1;
                }
            }
        }
    }
    assert!(pages > 60, "{pages}");
}

#[test]
fn a_visitor_without_a_language_reads_the_library_s_and_the_staff_always_do() {
    let (_dir, store, index) = library();
    let offering = state(&store, &index, Language::Portuguese);
    offering.offer_languages(both(), LanguageSelector::Both);
    let site = Site::new(offering);
    for accept in ["", "fr,de;q=0.4", "*", "en;q=nothing"] {
        let home = site.get("/", accept, "").answer.body;
        assert!(home.contains("<html lang=\"pt-BR\""), "{accept}");
    }
    let staff = site.get("/equipe/login", "en", "");
    assert!(staff.answer.body.contains("<html lang=\"pt-BR\""));
    assert_eq!(staff.content_language, None);
    // One session, whatever the language it is read in.
    let ana = site.sign_in();
    for (accept, tag) in [("en", "en"), ("pt", "pt-BR"), ("en", "en")] {
        let account = site.get("/conta", accept, &ana);
        assert_eq!(account.answer.status, StatusCode::OK);
        assert!(account.answer.body.contains("Ana"));
        assert_eq!(account.content_language.as_deref(), Some(tag));
    }
}

#[test]
fn a_library_that_offers_one_language_answers_as_before() {
    let (_dir, store, index) = library();
    let state = state(&store, &index, Language::Portuguese);
    let site = Site::new(state.clone());
    let home = site.get("/", "en", "");
    assert!(home.answer.body.contains("<html lang=\"pt-BR\""));
    assert_eq!(home.vary, Vec::<String>::new());
    assert_eq!(home.content_language, None);
    // Offering another and taking it back takes effect at the next request.
    state.offer_languages(both(), LanguageSelector::Both);
    assert!(
        site.get("/", "en", "")
            .answer
            .body
            .contains("<html lang=\"en\"")
    );
    state.offer_languages(None, LanguageSelector::Both);
    assert!(
        site.get("/", "en", "")
            .answer
            .body
            .contains("<html lang=\"pt-BR\"")
    );
}

#[test]
fn a_changed_record_changes_in_every_language() {
    let (_dir, store, index) = library();
    let offering = state(&store, &index, Language::Portuguese);
    offering.offer_languages(both(), LanguageSelector::Both);
    let site = Site::new(offering);
    for accept in ["en", "pt"] {
        site.get("/record/1", accept, "");
    }
    let record = store.instance(InstanceId(1)).unwrap().unwrap();
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::UpdateWork(Box::new(WorkUpdate {
            work: record.work,
            row_version: record.work_version,
            changes: vec![WorkChange::Summary(Some("A fictional summary.".into()))],
        }))),
    );
    for (accept, tag) in [("pt", "pt-BR"), ("en", "en")] {
        let page = site.get("/record/1", accept, "").answer.body;
        assert!(page.contains("A fictional summary."), "{tag}");
        assert!(page.contains(&format!("<html lang=\"{tag}\"")), "{tag}");
    }
}

impl Site {
    /// Chooses `tag` on the page at `from`, as its buttons do.
    fn choose(&self, from: &str, tag: &str, cookies: &str) -> Raw {
        let mut request = Request::post("/idioma")
            .header(header::COOKIE, cookies)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
        if !from.is_empty() {
            request = request.header(header::REFERER, format!("http://library.example{from}"));
        }
        self.ask(request.body(Body::from(format!("idioma={tag}"))).unwrap())
    }
}

/// Item 12: the address, then the choice remembered, then the browser, then the library.
#[test]
fn the_address_then_the_remembered_choice_then_the_browser_decide() {
    let (_dir, store, index) = library();
    let offering = state(&store, &index, Language::Portuguese);
    offering.offer_languages(both(), LanguageSelector::Both);
    let site = Site::new(offering.clone());
    let remembered = "elzevir_language=en";
    for (address, accept, cookies, tag) in [
        ("/", "", "", "pt-BR"),
        ("/", "en", "", "en"),
        ("/", "en", "elzevir_language=pt-BR", "pt-BR"),
        ("/", "pt", remembered, "en"),
        ("/?idioma=pt-BR", "en", remembered, "pt-BR"),
        ("/search?q=brasil&idioma=en&page=2", "pt", "", "en"),
        // What is not offered is as if nothing were said.
        ("/?idioma=fr", "pt", remembered, "en"),
        ("/?idioma=", "en", "", "en"),
        ("/", "en", "elzevir_language=xx", "en"),
    ] {
        let page = site.get(address, accept, cookies);
        assert_eq!(page.content_language.as_deref(), Some(tag), "{address}");
        // Only an address that names an offered language is remembered.
        let named = ["pt-BR", "en"]
            .into_iter()
            .find(|tag| address.contains(&format!("idioma={tag}")));
        assert_eq!(page.remembered.as_deref(), named, "{address}");
    }
    // The staff interface follows neither.
    let staff = site.get("/equipe/login?idioma=en", "en", remembered);
    assert!(staff.answer.body.contains("<html lang=\"pt-BR\""));
    // A language taken away is not read any more, whoever remembers it.
    offering.offer_languages(None, LanguageSelector::Both);
    let home = site.get("/?idioma=en", "en", remembered);
    assert!(home.answer.body.contains("<html lang=\"pt-BR\""));
    assert_eq!(home.remembered, None);
}

/// Items 13 and 14: the page the choice was made on opens again in the language chosen.
#[test]
fn a_choice_opens_the_same_page_again_and_is_remembered() {
    let (_dir, store, index) = library();
    let offering = state(&store, &index, Language::Portuguese);
    offering.offer_languages(both(), LanguageSelector::Both);
    let site = Site::new(offering);
    let ana = site.sign_in();
    for (from, back) in [
        (
            "/search?q=brasil&idioma=pt-BR&page=2",
            "/search?q=brasil&page=2",
        ),
        ("/record/1", "/record/1"),
        ("/conta", "/conta"),
        ("//elsewhere.example/x", "/"),
        ("", "/"),
    ] {
        let chosen = site.choose(from, "en", &ana);
        assert_eq!(chosen.answer.status, StatusCode::SEE_OTHER, "{from}");
        assert_eq!(chosen.answer.location.as_deref(), Some(back), "{from}");
        assert_eq!(chosen.cookie.as_deref(), Some("elzevir_language=en"));
    }
    // Ana is still signed in, now in English.
    let account = site.get("/conta", "pt", &format!("{ana}; elzevir_language=en"));
    assert_eq!(account.answer.status, StatusCode::OK);
    assert_eq!(account.content_language.as_deref(), Some("en"));
    let unknown = site.choose("/record/1", "fr", "");
    assert_eq!(unknown.answer.location.as_deref(), Some("/record/1"));
    assert_eq!(unknown.cookie, None);
}

/// Item 13: where the choice shows, each language by its own name.
#[test]
fn the_choice_shows_where_the_library_says() {
    let (_dir, store, index) = library();
    let offering = state(&store, &index, Language::Portuguese);
    let site = Site::new(offering.clone());
    let shown = |accept: &str| {
        let page = site.get("/record/1", accept, "").answer.body;
        let bar = page.contains("language-btn");
        let foot = page.contains("language-link");
        (bar, foot, page)
    };
    for (place, bar, foot) in [
        (LanguageSelector::Both, true, true),
        (LanguageSelector::Top, true, false),
        (LanguageSelector::Footer, false, true),
        (LanguageSelector::Hidden, false, false),
    ] {
        offering.offer_languages(both(), place);
        for accept in ["en", "pt"] {
            let (in_bar, at_foot, _) = shown(accept);
            assert_eq!((in_bar, at_foot), (bar, foot), "{place:?} {accept}");
        }
    }
    offering.offer_languages(both(), LanguageSelector::Top);
    assert!(shown("en").2.contains("lang=\"pt-BR\">Português</button>"));
    assert!(shown("pt").2.contains("lang=\"en\">English</button>"));
    // The staff pages have no choice, and neither has a library with one language.
    let staff = site.get("/equipe/login", "en", "").answer.body;
    assert!(!staff.contains("/idioma"));
    offering.offer_languages(None, LanguageSelector::Both);
    assert!(!shown("en").2.contains("/idioma"));
}
