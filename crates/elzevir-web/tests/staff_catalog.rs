// SPDX-License-Identifier: GPL-3.0-or-later
//! HTTP-level tests of the staff catalog listing (docs/specs/catalog/listing.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

mod common;
mod contract;

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, Response, StatusCode, header};
use elzevir_app::authority_sources::{AuthorityDraft, AuthorityQuery, AuthoritySource};
use elzevir_app::catalog::AuthorityRole;
use elzevir_app::catalog::{
    InstanceView, ItemData, ItemNotes, ItemStatus, ItemView, NewContribution, NewIdentifier,
    NewInstance, NewNote, NewRecord,
};
use elzevir_app::drafts::{
    Draft, DraftQuery, DraftSource, DraftSummary, SourceOutcome, SourceResult,
};
use elzevir_app::editing::Edit;
use elzevir_app::export::StoredRecord;
use elzevir_app::listing::{Family, FamilyCursor, FamilyHead, FamilyInstance, FamilyWork};
use elzevir_app::marc_mapping::{AuthorityHeading, bibframe_to_marc};
use elzevir_app::material::{ContentKind, Material};
use elzevir_app::memory::{MemoryProbe, MemoryReport};
use elzevir_app::search::SearchHit;
use elzevir_app::staff::{
    Permission, StaffAccount, StaffDirectory, StaffDirectoryError, StaffId, hash_password,
};
use elzevir_domain::call_number::AuthorTable;
use elzevir_domain::catalog::{
    AgentKind, BranchId, IdentifierKind, InstanceId, ItemId, NoteKind, PolicyId, WorkId,
};
use elzevir_web::{AppState, OpacPorts, StaffPorts, WebConfig, router};
use elzevir_web_templates::I18n;
use http_body_util::BodyExt;
use tower::ServiceExt;

struct Accounts(Vec<StaffAccount>);

impl StaffDirectory for Accounts {
    fn by_login(&self, login: &str) -> Result<Option<StaffAccount>, StaffDirectoryError> {
        Ok(self.0.iter().find(|a| a.login == login).cloned())
    }
}

struct NoCounters;

impl MemoryProbe for NoCounters {
    fn report(&self) -> MemoryReport {
        MemoryReport {
            allocator: "system",
            counters: None,
        }
    }
}

fn family(n: i64, title: &str, lost: bool) -> Family {
    let status = ItemStatus {
        lost: i64::from(lost),
        ..ItemStatus::default()
    };
    Family {
        cursor: FamilyCursor {
            sort_key: format!("{n:03}"),
            head: FamilyHead::Work(WorkId(n)),
        },
        hub_title: None,
        works: vec![FamilyWork {
            id: WorkId(n),
            title: title.to_owned(),
            main_contributor: Some((AgentKind::Person, "Assis, Machado de".to_owned())),
            main_agent: Some(elzevir_domain::catalog::AgentId(1)),
            // The second family's Work has no main entry: its first contributor is shown,
            // not "written by" (authorities.md, item 21).
            main_entry: n != 2,
            main_roles: Vec::new(),
            other_agents: vec![elzevir_app::listing::ShownAgent {
                id: elzevir_domain::catalog::AgentId(2),
                kind: AgentKind::Person,
                heading: "Candido, Antonio".to_owned(),
                roles: vec!["editor".to_owned()],
            }],
            classification: Some("869.3".to_owned()),
            languages: vec!["por".to_owned()],
            other_titles: vec!["Senhor Casmurro".to_owned()],
            genres: vec!["Romance".to_owned(), "Ficção".to_owned()],
            audience: Some("Adulto".to_owned()),
            summary: Some("Bentinho recorda Capitu.".to_owned()),
            coverage: vec!["Rio de Janeiro (RJ)".to_owned()],
            subjects: vec![elzevir_app::listing::ShownSubject {
                id: elzevir_domain::catalog::SubjectId(1),
                kind: elzevir_domain::catalog::SubjectKind::Topic,
                heading: "Ficção".to_owned(),
            }],
            instances: vec![FamilyInstance {
                opac_hidden: false,
                id: InstanceId(n * 10),
                version: 1,
                title: title.to_owned(),
                edition: None,
                place: Some("Rio de Janeiro".to_owned()),
                extent: Some("256 p.".to_owned()),
                responsibility: Some("Machado de Assis".to_owned()),
                series: Some("Clássicos brasileiros".to_owned()),
                publisher: Some("Garnier".to_owned()),
                date: Some("1899".to_owned()),
                isbn: Some("9788535910667".to_owned()),
                material: Material {
                    content: Some(ContentKind::Text),
                    carrier: None,
                },
                items: vec![ItemView {
                    id: ItemId(n),
                    barcode: None,
                    inventory_number: Some(format!("T{n}")),
                    home_branch: BranchId(1),
                    policy: PolicyId(1),
                    call_number: Some("869.3 A848d".to_owned()),
                    location: None,
                    collection: None,
                    status,
                    due: None,
                    movement: elzevir_app::catalog::Movement::Shelved,
                    acquired_on: None,
                    opac_hidden: false,
                }],
            }],
        }],
    }
}

/// A record nobody imported: it is written from the model.
fn literal(property: &str, text: &str) -> elzevir_domain::statement::Statement {
    elzevir_domain::statement::Statement {
        property: property.to_owned(),
        value: elzevir_domain::statement::Value::Literal {
            text: text.to_owned(),
            language: None,
        },
    }
}

fn stored(instance: i64) -> StoredRecord {
    StoredRecord {
        instance: InstanceId(instance),
        work: WorkId(instance),
        record: NewRecord {
            work_title: "Dom Casmurro".to_owned(),
            work_description: {
                let mut work = elzevir_app::description::printed_book().0;
                work.statements.push(literal("originDate", "1899"));
                work.statements.push(literal("awards", "Prêmio Fictício"));
                work
            },
            hub: None,
            relations: Vec::new(),
            classification: Some("869.3".to_owned()),
            classification_scheme: Some("ddc".to_owned()),
            summary: Some("Bentinho recorda Capitu.".to_owned()),
            audience: None,
            languages: vec!["por".to_owned()],
            contributions: vec![NewContribution {
                kind: AgentKind::Person,
                heading: "Assis, Machado de, 1839-1908".to_owned(),
                role: Some("author".to_owned()),
                primary: true,
                name_parts: Vec::new(),
                role_term: None,
                identifiers: Vec::new(),
                authority: None,
            }],
            subjects: Vec::new(),
            instance: NewInstance {
                title: "Dom Casmurro".to_owned(),
                description: elzevir_domain::statement::Description {
                    classes: Vec::new(),
                    statements: vec![literal("responsibilityStatement", "Machado de Assis")],
                },
                place: Some("Rio de Janeiro".to_owned()),
                publisher: Some("Garnier".to_owned()),
                date: Some("1899".to_owned()),
                extent: Some("256 p.".to_owned()),
                identifiers: vec![NewIdentifier {
                    kind: IdentifierKind::Isbn,
                    value: "9788535910667".to_owned(),
                    qualifier: None,
                }],
                notes: vec![NewNote {
                    visibility: None,
                    kind: NoteKind::Local,
                    text: "Doação da família Silva.".to_owned(),
                }],
                ..NewInstance::default()
            },
            items: vec![ItemData {
                issue_statement: None,
                enumeration: None,
                chronology: None,
                barcode: Some("000123".to_owned()),
                inventory_number: Some("T-77".to_owned()),
                home_branch: "CENTRAL".to_owned(),
                holding_branch: "CENTRAL".to_owned(),
                item_type: "T1".to_owned(),
                call_number: Some("869.3 A848d".to_owned()),
                location: None,
                collection: None,
                price: None,
                replacement_price: None,
                copy_number: None,
                status: ItemStatus::default(),
                acquired_on: None,
                opac_hidden: false,
                notes: ItemNotes::default(),
            }]
            .into(),
            source: None,
        },
    }
}

fn hit(n: i64) -> SearchHit {
    SearchHit {
        instance: InstanceId(n * 10),
        work: WorkId(n),
        hub: None,
        score: 1.0,
        title: String::new(),
        main_contributor: None,
        date: None,
        material: Material::default(),
        call_number: None,
    }
}

/// The reader the form asks for versions: Instance 10 of Work 1, both at version 1.
fn catalog_with_record() -> common::Catalog {
    let catalog = common::Catalog::default();
    let view = InstanceView {
        id: InstanceId(10),
        version: 1,
        work: WorkId(1),
        work_version: 1,
        work_title: "Dom Casmurro".to_owned(),
        hub: None,
        material: Material::default(),
        relations: Vec::new(),
        title: "Dom Casmurro".to_owned(),
        other_titles: Vec::new(),
        chain_titles: Vec::new(),
        series: None,
        series_titles: Vec::new(),
        place: None,
        typed_notes: Vec::new(),
        publisher: None,
        date: None,
        classification: None,
        summary: None,
        audience: None,
        genres: Vec::new(),
        audience_codes: Vec::new(),
        supplements: Vec::new(),
        original_languages: Vec::new(),
        contributors: Vec::new(),
        subjects: Vec::new(),
        contributor_variants: Vec::new(),
        subject_variants: Vec::new(),
        identifiers: Vec::new(),
        notes: Vec::new(),
        languages: Vec::new(),
        hosts: elzevir_app::host_view::IndexedHosts::default(),
        electronic_locations: Vec::new(),
        opac_hidden: false,
        hidden_by_rule: false,
        cover: None,
    };
    // Another edition, where an Item of Instance 10 can move (moving.md).
    let other = InstanceView {
        id: InstanceId(11),
        title: "Dom Casmurro (2a ed.)".to_owned(),
        publisher: Some("Garnier".to_owned()),
        date: Some("1900".to_owned()),
        ..view.clone()
    };
    // The only Instance of Work 2, where an Instance of Work 1 can move (moving.md, §4).
    let alone = InstanceView {
        id: InstanceId(12),
        work: WorkId(2),
        work_title: "Memórias póstumas de Brás Cubas".to_owned(),
        title: "Memórias póstumas de Brás Cubas".to_owned(),
        ..view.clone()
    };
    let mut records = catalog.records.lock().unwrap();
    records.insert(10, (1, view, Vec::new()));
    records.insert(11, (1, other, Vec::new()));
    records.insert(12, (1, alone, Vec::new()));
    drop(records);
    catalog
}

fn app() -> Router {
    router(state(Arc::new(common::Editor::default())))
}

fn state(editor: Arc<common::Editor>) -> AppState {
    let families: Vec<Family> = (1..=35)
        .map(|n| match n {
            1 => family(1, "Dom Casmurro", true),
            _ => family(n, &format!("Livro {n:03}"), false),
        })
        .collect();
    state_with(editor, families)
}

/// The staff state over these families.
fn state_with(editor: Arc<common::Editor>, families: Vec<Family>) -> AppState {
    state_with_hits(editor, families, vec![hit(2)], WebConfig::default())
}

/// The state with these hits for every search and the settings of `config`, beside the
/// test author table.
fn state_with_hits(
    editor: Arc<common::Editor>,
    families: Vec<Family>,
    hits: Vec<SearchHit>,
    config: WebConfig,
) -> AppState {
    state_with_catalog(editor, families, hits, config, catalog_with_record())
}

fn state_with_catalog(
    editor: Arc<common::Editor>,
    families: Vec<Family>,
    hits: Vec<SearchHit>,
    config: WebConfig,
    catalog: common::Catalog,
) -> AppState {
    let accounts = Accounts(vec![
        StaffAccount {
            id: StaffId(1),
            login: "ana".to_owned(),
            password_hash: hash_password("s3cret").unwrap(),
            permissions: [Permission::StaffInterface, Permission::Cataloguing].into(),
            active: true,
        },
        StaffAccount {
            id: StaffId(2),
            login: "bia".to_owned(),
            password_hash: hash_password("s3cret").unwrap(),
            permissions: [Permission::StaffInterface].into(),
            active: true,
        },
        // Catalogues, works the desk and its back office, and deletes Items and records: the
        // item batches offer the statuses, the grid "Delete Item".
        StaffAccount {
            id: StaffId(3),
            login: "caio".to_owned(),
            password_hash: hash_password("s3cret").unwrap(),
            permissions: [
                Permission::StaffInterface,
                Permission::Cataloguing,
                Permission::OperateDesk,
                Permission::CirculationBackOffice,
                Permission::DeleteItems,
                Permission::DeleteRecords,
            ]
            .into(),
            active: true,
        },
        // May delete Items and nothing else of the catalog (item-batches.md, item 22).
        StaffAccount {
            id: StaffId(4),
            login: "duda".to_owned(),
            password_hash: hash_password("s3cret").unwrap(),
            permissions: [Permission::StaffInterface, Permission::DeleteItems].into(),
            active: true,
        },
    ]);
    AppState::new(
        Arc::new(accounts),
        Arc::new(NoCounters),
        OpacPorts {
            catalog: Arc::new(catalog),
            index: Arc::new(common::Index(hits)),
        },
        StaffPorts {
            listing: Arc::new(common::Families(families)),
            records: Arc::new(common::Records(vec![stored(10)])),
            editor: editor as _,
            suggestions: Arc::new(common::Suggestions),
            items: Arc::new(common::ItemGrid),
            statements: Arc::new(common::Statements),
            history: Arc::new(common::History),
            authorities: Arc::new(common::Authorities),
            work_lists: Arc::new(common::WorkLists),
        },
        I18n::english().unwrap(),
        WebConfig {
            secure_cookies: false,
            // A made-up author table; the real ones are copyrighted.
            author_table: Some(Arc::new(
                AuthorTable::parse("Ass 847\nAssi 848\nAst 849\n")
                    .unwrap()
                    .0,
            )),
            ..config
        },
    )
}

async fn send(app: &Router, request: Request<Body>) -> Response<Body> {
    app.clone().oneshot(request).await.unwrap()
}

async fn body(response: Response<Body>) -> String {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn get(uri: &str, cookie: Option<&str>, htmx_target: Option<&str>) -> Request<Body> {
    let mut builder = Request::get(uri);
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    if let Some(target) = htmx_target {
        builder = builder.header("hx-request", "true");
        if !target.is_empty() {
            builder = builder.header("hx-target", target);
        }
    }
    builder.body(Body::empty()).unwrap()
}

fn set_cookie(response: &Response<Body>, name: &str) -> String {
    response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.starts_with(&format!("{name}=")))
        .and_then(|v| v.split(';').next())
        .unwrap()
        .to_owned()
}

async fn signed_in(app: &Router) -> String {
    signed_in_as(app, "ana").await
}

async fn signed_in_as(app: &Router, login: &str) -> String {
    let form = send(app, get("/equipe/login", None, None)).await;
    let login_cookie = set_cookie(&form, "elzevir_login_csrf");
    let html = body(form).await;
    let csrf = html
        .split(r#"name="csrf" value=""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap()
        .to_owned();
    let request = Request::post("/equipe/login")
        .header(header::COOKIE, login_cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(format!(
            "login={login}&password=s3cret&csrf={csrf}"
        )))
        .unwrap();
    let ok = send(app, request).await;
    assert_eq!(ok.status(), StatusCode::SEE_OTHER);
    set_cookie(&ok, "elzevir_session")
}

#[tokio::test]
async fn the_listing_requires_a_session() {
    let response = send(&app(), get("/equipe/acervo", None, None)).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
}

#[tokio::test]
async fn the_first_page_shows_families_with_pills_and_a_loader_for_the_next() {
    let app = app();
    let session = signed_in(&app).await;
    let response = send(&app, get("/equipe/acervo", Some(&session), None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body(response).await;
    assert_eq!(html.matches(r#"<li class="family" id="f-w"#).count(), 30);
    assert!(html.contains("Dom Casmurro"));
    assert!(html.contains("Assis, Machado de"));
    assert!(html.contains("Rio de Janeiro : Garnier, 1899"));
    // Under the Work's title, its other title, forms and audience; the Instance labels its
    // imprint, extent, ISBN and carrier, as the sketch does.
    assert!(html.contains(r#"<span class="row-other-title">Other title: Senhor Casmurro</span>"#));
    assert!(html.contains("<strong>Form:</strong> Romance / Ficção"));
    assert!(html.contains("<strong>Audience:</strong> Adulto"));
    assert!(html.contains("<strong>Coverage:</strong> Rio de Janeiro (RJ)"));
    assert!(html.contains(r#"<span class="row-summary" title="Bentinho recorda Capitu.">"#));
    assert!(html.contains(r#"<span class="compact-responsibility">Machado de Assis</span>"#));
    assert!(html.contains("<strong>Series:</strong> Clássicos brasileiros"));
    assert!(html.contains("<strong>Imprint:</strong> Rio de Janeiro : Garnier, 1899"));
    assert!(html.contains("<strong>Physical:</strong> 256 p."));
    assert!(html.contains(r#"<strong>ISBN:</strong> <span class="mono">9788535910667</span>"#));
    // Each family is a compact row that opens into its blocks; none is open while browsing.
    assert!(html.contains(r#"<li class="family" id="f-w1" data-head="w1">"#));
    // The compact card (listing.md, item 27): the Work with the whole call number of its
    // first Item, then its Instance with the count by signal and its Items, whose signal is
    // said by colour, icon and words for screen readers, never by visible text.
    assert!(!html.contains("One work, one instance"));
    assert!(html.contains(r#"<span class="row-class call-number">869.3 A848d</span>"#));
    assert!(html.contains(r#"<span class="compact-instance">"#));
    assert!(html.contains(
        r#"<span class="compact-pill signal-out-of-circulation" title="Lost or damaged"><svg class="signal-icon" aria-hidden="true" focusable="false"><use href="/static/elzevir-icons.svg#status-unavailable"></use></svg><span class="visually-hidden">Lost or damaged: </span><span class="compact-pill-text">Main Library | 869.3 A848d | T1</span></span>"#
    ));
    // The agent's kind, and each Item's signal, carry their icon (bibframe-completo.md, 17b).
    assert!(html.contains(
        r#"<span class="chip chip-agent"><svg class="badge-icon" aria-hidden="true" focusable="false"><use href="/static/elzevir-icons.svg#agent-person"></use></svg>Assis, Machado de</span>"#
    ));
    assert!(!html.contains("<details class=\"family-focus\" open>"));
    assert!(html.contains(
        r#"<use href="/static/elzevir-icons.svg#content-text"></use></svg><svg class="signal-icon" aria-hidden="true" focusable="false"><use href="/static/elzevir-icons.svg#status-unavailable"></use></svg><span class="item-signal visually-hidden">Lost or damaged: </span><span class="item-pill-text">Main Library | 869.3 A848d | T1</span><button type="button" class="pill-move" data-action="move-item" data-item="1" title="Move this item to another record" aria-label="Move this item to another record"><svg class="badge-icon" aria-hidden="true" focusable="false"><use href="/static/elzevir-icons.svg#item-move"></use></svg></button></li>"#
    ));
    // Each Instance counts its Items by signal above the pills (listing.md, item 23a).
    assert!(html.contains(
        r#"<li class="items-summary" aria-label="Items by status"><strong>1 item</strong> <span class="signal-count signal-out-of-circulation"><svg class="signal-icon" aria-hidden="true" focusable="false"><use href="/static/elzevir-icons.svg#status-unavailable"></use></svg>1 lost or damaged</span></li>"#
    ));
    assert!(html.contains(r#"<span class="signal-count signal-available">"#));
    assert!(html.contains(r#"hx-get="/equipe/acervo?after=w30.030""#));
    // Blocks name their parent, for the cords drawn by the page's script.
    assert!(html.contains(r#"<script type="module" src="/static/elzevir-catalog.js"></script>"#));
    assert!(html.contains(r#"data-level="instance" tabindex="0" data-node="i10""#));
    assert!(html.contains(r#"data-parent="w1" data-cord-label="edition""#));
    assert!(html.contains(r#"data-parent="i10" data-cord-label="items""#));
    // The main contributor is an authority block, parent of its Work with a dashed cord.
    assert!(html.contains(
        r#"<article class="card card-auth" data-level="auth" tabindex="0" data-node="a0" data-block="autoridade-1" data-fields="/equipe/acervo/autoridade/1/campos">"#
    ));
    // Every other contributor and every subject is one too (listing.md, item 45j), with
    // cords that say its role or its kind, or that no role was given (cord-list.md, item 15).
    assert!(html.contains(
        r#"<article class="card card-auth" data-level="auth" tabindex="0" data-node="a1" data-block="autoridade-2" data-fields="/equipe/acervo/autoridade/2/campos">"#
    ));
    assert!(html.contains("Candido, Antonio"));
    assert!(html.contains(r#"data-parent="a0 a1 a2""#));
    assert!(html.contains(r#"data-cord-label="written by|editor|topic" data-cord-missing="""#));
    assert!(html.contains(r#"data-cord-label="no role|editor|topic" data-cord-missing="a0""#));
    // Toggles for the Hub and Authorities columns stay hidden until the script runs.
    assert!(html.contains(r#"data-toggle="auth" aria-pressed="true" hidden>Authorities</button>"#));
    assert!(html.contains(r#"data-toggle="hub" aria-pressed="true" hidden>Hub</button>"#));
    let icons = send(&app, get("/static/elzevir-icons.svg", None, None)).await;
    assert_eq!(icons.status(), StatusCode::OK);
    assert!(body(icons).await.contains(r#"<symbol id="content-serial""#));
    let script = send(&app, get("/static/elzevir-catalog.js", None, None)).await;
    assert_eq!(script.status(), StatusCode::OK);
    assert!(
        body(script)
            .await
            .contains(r#"from "/static/elzevir-cords.js""#)
    );
    // The cords, shared with the OPAC record (search-and-record.md, item 21).
    let cords = send(&app, get("/static/elzevir-cords.js", None, None)).await;
    assert_eq!(cords.status(), StatusCode::OK);
    assert!(body(cords).await.contains("ResizeObserver"));

    // The loader gets the rows alone: the last five families, and no further loader.
    let next = send(
        &app,
        get("/equipe/acervo?after=w30.030", Some(&session), Some("")),
    )
    .await;
    let rows = body(next).await;
    assert!(!rows.contains("<html"));
    assert_eq!(rows.matches(r#"<li class="family" id="f-w"#).count(), 5);
    assert!(!rows.contains("hx-trigger"));
}

#[tokio::test]
async fn the_full_view_opens_every_family_of_the_page_and_the_rows_that_follow() {
    let app = app();
    let session = signed_in(&app).await;
    let compact = body(send(&app, get("/equipe/acervo", Some(&session), None)).await).await;
    assert!(compact.contains(r#"data-zoom="compact" data-zoom-screen="catalog""#));
    assert!(compact.contains(r#"class="zoom-toggle" data-zoom-toggle aria-pressed="false""#));
    // The cookie this browser chose opens the page full, with no flash of the other view.
    let full_cookie = format!("{session}; elzevir_zoom_catalog=full");
    let full = body(send(&app, get("/equipe/acervo", Some(&full_cookie), None)).await).await;
    assert!(full.contains(r#"data-zoom="full" data-zoom-screen="catalog""#));
    assert!(full.contains(r#"aria-pressed="true""#));
    assert_eq!(
        full.matches(r#"<details class="family-focus" open>"#)
            .count(),
        30
    );
    // Selection, signal and export stay (interface §24.5, item 3).
    assert_eq!(full.matches(r#"class="family-select""#).count(), 30);
    assert!(full.contains(r#"<span class="signal-count signal-available">"#));
    let rows = body(
        send(
            &app,
            get("/equipe/acervo?after=w30.030", Some(&full_cookie), Some("")),
        )
        .await,
    )
    .await;
    assert_eq!(
        rows.matches(r#"<details class="family-focus" open>"#)
            .count(),
        5
    );
    // An unknown value is the screen's own, compact.
    let odd = format!("{session}; elzevir_zoom_catalog=huge");
    let page = body(send(&app, get("/equipe/acervo", Some(&odd), None)).await).await;
    assert!(!page.contains(r#"<details class="family-focus" open>"#));
}

#[tokio::test]
async fn a_search_shows_the_families_found_on_the_same_screen() {
    let app = app();
    let session = signed_in(&app).await;
    // The search form swaps the whole list, so it gets the full page to pick it from.
    let response = send(
        &app,
        get("/equipe/acervo?q=livro", Some(&session), Some("families")),
    )
    .await;
    let html = body(response).await;
    assert!(html.contains("<html"));
    assert!(html.contains("One record found"));
    assert_eq!(html.matches(r#"<li class="family" id="f-w"#).count(), 1);
    // The family with the Instance found opens by itself.
    assert!(html.contains(r#"<details class="family-focus" open>"#));
    assert!(html.contains(r#"<article class="card card-instance found""#));
    assert!(html.contains("Livro 002"));
}

#[tokio::test]
async fn the_facets_strip_adds_and_drops_filters() {
    let app = app();
    let session = signed_in(&app).await;
    let page = |uri: &'static str| {
        let app = app.clone();
        let session = session.clone();
        async move { body(send(&app, get(uri, Some(&session), None)).await).await }
    };
    // Browsing shows the strip too, with each value linked by name.
    let browse = page("/equipe/acervo").await;
    assert!(browse.contains(r#"<div class="facet-strip""#));
    assert!(browse.contains("One family"));
    assert!(browse.contains("<summary>Language</summary>"));
    assert!(browse.contains(
        r#"<a href="/equipe/acervo?q=&#38;f=language%3Apor">Portuguese</a> <span class="facet-count">1</span>"#
    ));
    assert!(!browse.contains("chip-filter"));
    // A filter alone searches: the chip drops it, the form keeps it, the value is not a link.
    let filtered = page("/equipe/acervo?q=&f=language%3Apor&f=itemtype%3ABK").await;
    assert!(filtered.contains("One record found"));
    assert!(filtered.contains("Livro 002"));
    assert!(filtered.contains(
        r#"<a class="chip chip-filter" href="/equipe/acervo?q=" title="Remove this filter">Language: Portuguese"#
    ));
    assert!(filtered.contains(r#"<input type="hidden" name="f" value="language:por">"#));
    assert!(filtered.contains("<strong>Portuguese</strong>"));
    assert!(
        filtered.contains(r#"href="/equipe/acervo?q=&#38;f=language%3Apor&#38;f=language%3Aeng""#)
    );
    assert!(!filtered.contains("itemtype"));
    // The next page's rows come without a strip.
    let rows = send(
        &app,
        get(
            "/equipe/acervo?q=livro&from=1",
            Some(&session),
            Some("next"),
        ),
    )
    .await;
    assert!(!body(rows).await.contains("facet-strip"));
}

#[tokio::test]
async fn the_work_lists_show_what_the_person_touched_and_imported_today() {
    let app = app();
    let session = signed_in(&app).await;
    let page = |uri: &'static str| {
        let app = app.clone();
        let session = session.clone();
        async move { body(send(&app, get(uri, Some(&session), None)).await).await }
    };
    // Outside a list, "whole catalog" is the one marked; the others order the search shown.
    let browse = page("/equipe/acervo").await;
    assert!(browse.contains(
        r#"<a href="/equipe/acervo" aria-current="page">Whole catalog</a><a href="/equipe/acervo?q=&#38;sort=newest">Cataloged last</a><a href="/equipe/acervo?q=&#38;sort=date">Newest published</a><a href="/equipe/acervo?q=&#38;sort=relevance">Most relevant</a>"#
    ));
    assert!(!browse.contains("My recent") && !browse.contains("Imported today"));
    let newest = page("/equipe/acervo?q=livro&sort=newest").await;
    assert!(newest.contains(
        r#"<a href="/equipe/acervo?q=livro&#38;sort=newest" aria-current="page">Cataloged last</a>"#
    ));
    assert!(newest.contains(r#"<a href="/equipe/acervo">Whole catalog</a>"#));
    // Ana's list, still at its address, starts with what ana touched last, without
    // counts or facet menus; no view is marked.
    let recent = page("/equipe/acervo?list=recent").await;
    assert!(recent.contains(r#"<a href="/equipe/acervo?sort=newest">Cataloged last</a>"#));
    assert!(!recent.contains(r#"aria-current="page">"#));
    // Only the saved lists' menu, no facet.
    assert!(!recent.contains("data-facet=") && !recent.contains("facet-families"));
    let first = recent.find("Dom Casmurro").unwrap();
    assert!(recent.find("Livro 035").is_some_and(|next| first < next));
    assert!(recent.contains("/equipe/acervo?list=recent&#38;from=30"));
    assert!(!recent.contains("Nothing in this list."));
    // The next page goes on where the first stopped, as rows alone.
    let rows = send(
        &app,
        get(
            "/equipe/acervo?list=recent&from=30",
            Some(&session),
            Some("next"),
        ),
    )
    .await;
    let rows = body(rows).await;
    assert!(rows.contains("Livro 006") && !rows.contains("Livro 007"));
    assert!(!rows.contains("work-lists"));
    let today = page("/equipe/acervo?list=imported-today").await;
    assert!(today.contains("Nothing in this list."));
    // Text wins over a list; an unknown list is the plain listing.
    assert!(
        page("/equipe/acervo?list=recent&q=livro")
            .await
            .contains("facet-menu")
    );
    let unknown = page("/equipe/acervo?list=quarantine").await;
    assert!(unknown.contains(r#"<a href="/equipe/acervo" aria-current="page">"#));
}

#[tokio::test]
async fn a_malformed_cursor_starts_from_the_first_page() {
    let app = app();
    let session = signed_in(&app).await;
    let response = send(
        &app,
        get("/equipe/acervo?after=garbage", Some(&session), None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(body(response).await.contains("Dom Casmurro"));
}

#[tokio::test]
async fn the_selected_families_are_exported_as_one_file() {
    let app = app();
    let uri = "/equipe/acervo/lote/marc?format=marcxml&head=w1&head=w2&head=w1&head=zz";
    let refused = send(&app, get(uri, None, None)).await;
    assert_eq!(refused.status(), StatusCode::SEE_OTHER);
    let session = signed_in(&app).await;
    // Each row has its box, and the bar waits hidden for a selection.
    let page = body(send(&app, get("/equipe/acervo", Some(&session), None)).await).await;
    assert!(page.contains(r#"<input type="checkbox" class="family-select" value="w1""#));
    assert!(page.contains(
        r#"<div class="selection-bar" role="region" aria-label="Selected families" hidden>"#
    ));
    // Work 2's Instance has no stored record: it is left out, Work 1's comes once.
    let xml = send(&app, get(uri, Some(&session), None)).await;
    assert_eq!(xml.status(), StatusCode::OK);
    assert_eq!(
        xml.headers()[header::CONTENT_DISPOSITION],
        r#"attachment; filename="elzevir-lote.xml""#
    );
    let xml = body(xml).await;
    assert!(xml.starts_with("<?xml") && xml.ends_with("</collection>\n"));
    assert_eq!(xml.matches("<record>").count(), 1);
    let marc21 = send(
        &app,
        get("/equipe/acervo/lote/marc?head=w1", Some(&session), None),
    )
    .await;
    assert_eq!(marc21.headers()[header::CONTENT_TYPE], "application/marc");
    for bad in [
        "/equipe/acervo/lote/marc?format=pdf&head=w1",
        "/equipe/acervo/lote/marc?format=marc21&head=x9",
    ] {
        let response = send(&app, get(bad, Some(&session), None)).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{bad}");
    }
}

/// Prints each label as its call number lines, one label to a line.
struct Labels;

impl elzevir_app::printing::Printer for Labels {
    fn spine_labels(
        &self,
        labels: &[elzevir_app::printing::SpineLabel],
    ) -> Result<Vec<u8>, elzevir_app::printing::PrintError> {
        let lines: Vec<String> = labels.iter().map(|label| label.lines.join("|")).collect();
        Ok(format!("%PDF-\n{}", lines.join("\n")).into_bytes())
    }

    fn patron_cards(
        &self,
        _: &[elzevir_app::printing::PatronCard],
        _: &elzevir_app::printing::CardTexts,
    ) -> Result<Vec<u8>, elzevir_app::printing::PrintError> {
        Ok(b"%PDF-".to_vec())
    }

    fn receipt(
        &self,
        _: &elzevir_app::printing::Receipt,
    ) -> Result<Vec<u8>, elzevir_app::printing::PrintError> {
        Ok(b"%PDF-".to_vec())
    }

    fn basket_group_order(
        &self,
        _: &elzevir_app::printing::GroupOrder,
    ) -> Result<Vec<u8>, elzevir_app::printing::PrintError> {
        Ok(b"%PDF-".to_vec())
    }

    fn catalog_card(
        &self,
        card: &elzevir_app::citation::CatalogCard,
    ) -> Result<Vec<u8>, elzevir_app::printing::PrintError> {
        Ok(format!("%PDF-\n{}", card.body).into_bytes())
    }
}

#[tokio::test]
async fn the_selection_prints_the_spine_labels_of_its_items() {
    let uri = "/equipe/acervo/lote/etiquetas?head=w1&head=w2&head=w1";
    let without = app();
    let session = signed_in(&without).await;
    let page = body(send(&without, get("/equipe/acervo", Some(&session), None)).await).await;
    assert!(page.contains(r#"<a class="selection-labels" href="/equipe/acervo/lote/etiquetas" download>Spine labels (PDF)</a>"#));
    let missing = send(&without, get(uri, Some(&session), None)).await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let app = router(state(Arc::new(common::Editor::default())).with_printer(Arc::new(Labels)));
    assert_eq!(
        send(&app, get(uri, None, None)).await.status(),
        StatusCode::SEE_OTHER
    );
    let session = signed_in(&app).await;
    let pdf = send(&app, get(uri, Some(&session), None)).await;
    assert_eq!(pdf.status(), StatusCode::OK);
    assert_eq!(pdf.headers()[header::CONTENT_TYPE], "application/pdf");
    assert_eq!(
        pdf.headers()[header::CONTENT_DISPOSITION],
        r#"attachment; filename="etiquetas.pdf""#
    );
    assert_eq!(pdf.headers()["x-elzevir-without-call-number"], "0");
    // One label per Item, family by family, each family once.
    assert_eq!(body(pdf).await, "%PDF-\n869.3|A848d\n869.3|A848d");
    let none = send(
        &app,
        get("/equipe/acervo/lote/etiquetas", Some(&session), None),
    )
    .await;
    assert_eq!(none.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn the_items_of_the_selection_change_at_once_or_come_back_refused() {
    let app = app();
    let uri = "/equipe/acervo/lote/exemplares";
    let change =
        r#"{"heads": ["w1", "w2", "w1"], "set": {"holding_branch": "1", "collection": "none"}}"#;
    let anonymous = send(&app, post_json(uri, None, None, change)).await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let bia = signed_in_as(&app, "bia").await;
    let page = body(send(&app, get("/equipe/acervo", Some(&bia), None)).await).await;
    // Readers get the card, authority Works (authorities.md, item 28), read-only help and the
    // header's keyboard help.
    assert!(!page.contains("selection-items"));
    assert_eq!(page.matches("<dialog").count(), 4);
    let (_, help) = page.split_once(r#"<dialog id="staff-help""#).unwrap();
    let (help, _) = help.split_once("</dialog>").unwrap();
    assert!(!help.contains("<form") && !help.contains("<input"));
    assert!(page.contains(r#"<dialog class="card-dialog""#));
    assert!(page.contains(r#"<dialog class="move-dialog""#));
    let bia_token = page_token(&app, &bia).await;
    let reader = send(&app, post_json(uri, Some(&bia), Some(&bia_token), change)).await;
    assert_eq!(reader.status(), StatusCode::FORBIDDEN);
    let ana = signed_in(&app).await;
    let page = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(
        page.contains(r#"<button type="button" class="selection-items">Change items</button>"#)
    );
    assert!(page.contains(r#"<option value="none">None</option>"#));
    let no_token = send(&app, post_json(uri, Some(&ana), None, change)).await;
    assert_eq!(no_token.status(), StatusCode::FORBIDDEN);
    let token = page_token(&app, &ana).await;
    let changed = send(&app, post_json(uri, Some(&ana), Some(&token), change)).await;
    assert_eq!(changed.status(), StatusCode::OK);
    assert_eq!(body(changed).await, r#"{"instances":2,"items":4}"#);
    // Each refused Item comes back with its barcode, column and reason.
    let refused = send(
        &app,
        post_json(
            uri,
            Some(&ana),
            Some(&token),
            r#"{"heads": ["w1"], "set": {"location": "404"}}"#,
        ),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let refused = body(refused).await;
    assert!(
        refused.contains(r#""item":"0001234","field":"location","column":"Location""#),
        "{refused}"
    );
    for bad in [
        r#"{"heads": ["w1"], "set": {"policy": "none"}}"#,
        r#"{"heads": ["x9"], "set": {"policy": "1"}}"#,
    ] {
        let response = send(&app, post_json(uri, Some(&ana), Some(&token), bad)).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{bad}");
    }
}

#[tokio::test]
async fn the_selection_goes_to_a_saved_list_that_the_strip_opens() {
    let app = app();
    let ana = signed_in(&app).await;
    // The strip's menu names each saved list; the selection bar can add to it.
    let page = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(page.contains(
        r#"<a href="/equipe/acervo?list=s3">Doações</a> <span class="facet-count">2</span>"#
    ));
    assert!(
        page.contains(
            r#"<option value="3">Doações</option><option value="new">New list…</option>"#
        )
    );
    assert!(!page.contains("selection-list-remove") && !page.contains("saved-list-delete"));
    // The list's page shows its families and lets a cataloguer take some out or delete it.
    let list = body(send(&app, get("/equipe/acervo?list=s3", Some(&ana), None)).await).await;
    assert!(list.contains("<summary>Doações</summary>"));
    assert!(list.contains(r#"id="f-w2""#) && list.contains(r#"id="f-w1""#));
    assert!(!list.contains(r#"id="f-w3""#));
    assert!(list.contains(r#"class="selection-list-remove" data-list="3""#));
    assert!(list.contains(r#"class="saved-list-delete" data-list="3""#));
    // Someone who only reads sees the list but cannot change it.
    let bia = signed_in_as(&app, "bia").await;
    let read_only = body(send(&app, get("/equipe/acervo?list=s3", Some(&bia), None)).await).await;
    assert!(read_only.contains(r#"id="f-w2""#) && !read_only.contains("saved-list-delete"));
    let uri = "/equipe/acervo/listas";
    let create = r#"{"action": "create", "name": "Para revisar", "heads": ["w1", "w4"]}"#;
    let bia_token = page_token(&app, &bia).await;
    let reader = send(&app, post_json(uri, Some(&bia), Some(&bia_token), create)).await;
    assert_eq!(reader.status(), StatusCode::FORBIDDEN);
    let no_token = send(&app, post_json(uri, Some(&ana), None, create)).await;
    assert_eq!(no_token.status(), StatusCode::FORBIDDEN);
    let token = page_token(&app, &ana).await;
    let created = send(&app, post_json(uri, Some(&ana), Some(&token), create)).await;
    assert_eq!(created.status(), StatusCode::OK);
    assert_eq!(
        body(created).await,
        r#"{"list":9,"url":"/equipe/acervo?list=s9"}"#
    );
    let name_refused = send(
        &app,
        post_json(
            uri,
            Some(&ana),
            Some(&token),
            r#"{"action": "create", "name": "Taken", "heads": []}"#,
        ),
    )
    .await;
    assert_eq!(name_refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body(name_refused)
            .await
            .contains(r#""field":"name","key":"saved-list-error-taken""#)
    );
    let gone = send(
        &app,
        post_json(
            uri,
            Some(&ana),
            Some(&token),
            r#"{"action": "delete", "list": 404}"#,
        ),
    )
    .await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);
    let empty = send(
        &app,
        post_json(
            uri,
            Some(&ana),
            Some(&token),
            r#"{"action": "add", "list": 3, "heads": ["x1"]}"#,
        ),
    )
    .await;
    assert_eq!(empty.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn one_record_is_exported_as_marc21_or_marcxml() {
    let app = app();
    let refused = send(&app, get("/equipe/acervo/instancia/10/marc", None, None)).await;
    assert_eq!(refused.status(), StatusCode::SEE_OTHER);

    let session = signed_in(&app).await;
    let page = body(send(&app, get("/equipe/acervo", Some(&session), None)).await).await;
    assert!(page.contains(r#"href="/equipe/acervo/instancia/10/marc?format=marcxml""#));

    let marc21 = send(
        &app,
        get("/equipe/acervo/instancia/10/marc", Some(&session), None),
    )
    .await;
    assert_eq!(marc21.status(), StatusCode::OK);
    assert_eq!(marc21.headers()[header::CONTENT_TYPE], "application/marc");
    assert_eq!(
        marc21.headers()[header::CONTENT_DISPOSITION],
        r#"attachment; filename="elzevir-10.mrc""#
    );
    let bytes = body(marc21).await;
    assert!(bytes.contains("Dom Casmurro"));
    assert!(
        bytes.ends_with('\u{1d}'),
        "an ISO 2709 record ends with its terminator"
    );

    let xml = send(
        &app,
        get(
            "/equipe/acervo/instancia/10/marc?format=marcxml",
            Some(&session),
            None,
        ),
    )
    .await;
    assert_eq!(
        xml.headers()[header::CONTENT_DISPOSITION],
        r#"attachment; filename="elzevir-10.xml""#
    );
    let xml = body(xml).await;
    assert!(xml.starts_with("<?xml"));
    assert!(xml.contains("Dom Casmurro"));

    // UNIMARC (docs/specs/catalog/unimarc.md, item 16).
    let unimarc = send(
        &app,
        get(
            "/equipe/acervo/instancia/10/marc?format=unimarc",
            Some(&session),
            None,
        ),
    )
    .await;
    assert_eq!(
        unimarc.headers()[header::CONTENT_DISPOSITION],
        r#"attachment; filename="elzevir-10-unimarc.mrc""#
    );
    let unimarc = body(unimarc).await;
    assert!(unimarc.contains("Dom Casmurro") && unimarc.contains("50  "));
    assert!(page.contains(r#"href="/equipe/acervo/instancia/10/marc?format=unimarcxml""#));

    let missing = send(
        &app,
        get("/equipe/acervo/instancia/20/marc", Some(&session), None),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let unknown = send(
        &app,
        get(
            "/equipe/acervo/instancia/10/marc?format=pdf",
            Some(&session),
            None,
        ),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn one_record_is_exported_as_bibframe_turtle_or_rdf_xml() {
    let app = app();
    let refused = send(
        &app,
        get("/equipe/acervo/instancia/10/bibframe", None, None),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::SEE_OTHER);

    let session = signed_in(&app).await;
    let page = body(send(&app, get("/equipe/acervo", Some(&session), None)).await).await;
    assert!(page.contains(r#"href="/equipe/acervo/instancia/10/bibframe?format=rdfxml""#));

    // Without a configured base, the IRIs are named after the requested host.
    let mut request = get("/equipe/acervo/instancia/10/bibframe", Some(&session), None);
    request
        .headers_mut()
        .insert(header::HOST, "biblioteca.example".parse().unwrap());
    let turtle = send(&app, request).await;
    assert_eq!(turtle.status(), StatusCode::OK);
    assert_eq!(
        turtle.headers()[header::CONTENT_TYPE],
        "text/turtle; charset=utf-8"
    );
    assert_eq!(
        turtle.headers()[header::CONTENT_DISPOSITION],
        r#"attachment; filename="elzevir-10.ttl""#
    );
    let turtle = body(turtle).await;
    assert!(turtle.contains("<http://biblioteca.example/bibframe/instances/10>"));
    assert!(turtle.contains(r#"bf:mainTitle "Dom Casmurro""#));
    // The cover is named under the base, with the address of its image (covers.md,
    // item 13).
    assert!(turtle.contains("bf:coverArt <http://biblioteca.example/bibframe/covers/100>"));
    assert!(turtle.contains("bf:electronicLocator <http://biblioteca.example/capa/100>"));

    let mut request = get(
        "/equipe/acervo/instancia/10/bibframe?format=rdfxml",
        Some(&session),
        None,
    );
    request
        .headers_mut()
        .insert(header::HOST, "biblioteca.example".parse().unwrap());
    let xml = body(send(&app, request).await).await;
    assert!(xml.starts_with("<?xml"));
    assert!(
        xml.contains(
            r#"<bf:Instance rdf:about="http://biblioteca.example/bibframe/instances/10">"#
        )
    );

    let mut request = get("/equipe/acervo/instancia/10/bibframe", Some(&session), None);
    request
        .headers_mut()
        .insert(header::HOST, "bad\"host".parse().unwrap());
    assert_eq!(send(&app, request).await.status(), StatusCode::BAD_REQUEST);
    let missing = send(
        &app,
        get("/equipe/acervo/instancia/20/bibframe", Some(&session), None),
    )
    .await;
    assert_ne!(missing.status(), StatusCode::OK);
}

#[tokio::test]
async fn one_record_is_cited_in_the_four_formats() {
    let app = app();
    let uri = "/equipe/acervo/instancia/10/citacao?format=ris";
    assert_eq!(
        send(&app, get(uri, None, None)).await.status(),
        StatusCode::SEE_OTHER
    );

    let session = signed_in(&app).await;
    let page = body(send(&app, get("/equipe/acervo", Some(&session), None)).await).await;
    assert!(page.contains(r#"href="/equipe/acervo/instancia/10/citacao?format=bibtex""#));

    for (format, content_type, file, title) in [
        (
            "ris",
            "application/x-research-info-systems; charset=utf-8",
            "elzevir-10.ris",
            "TI  - Dom Casmurro",
        ),
        (
            "bibtex",
            "application/x-bibtex; charset=utf-8",
            "elzevir-10.bib",
            "title = {Dom Casmurro",
        ),
        (
            "mods",
            "application/mods+xml; charset=utf-8",
            "elzevir-10-mods.xml",
            "<title>Dom Casmurro",
        ),
        (
            "dc",
            "application/xml; charset=utf-8",
            "elzevir-10-dc.xml",
            "<dc:title>Dom Casmurro",
        ),
    ] {
        let uri = format!("/equipe/acervo/instancia/10/citacao?format={format}");
        let response = send(&app, get(&uri, Some(&session), None)).await;
        assert_eq!(response.status(), StatusCode::OK, "{format}");
        assert_eq!(response.headers()[header::CONTENT_TYPE], content_type);
        assert_eq!(
            response.headers()[header::CONTENT_DISPOSITION],
            format!("attachment; filename=\"{file}\"").as_str()
        );
        let text = body(response).await;
        assert!(text.contains(title), "{format}: {text}");
    }

    for (uri, status) in [
        (
            "/equipe/acervo/instancia/20/citacao?format=ris",
            StatusCode::NOT_FOUND,
        ),
        (
            "/equipe/acervo/instancia/10/citacao?format=endnote",
            StatusCode::BAD_REQUEST,
        ),
        (
            "/equipe/acervo/instancia/10/citacao",
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let response = send(&app, get(uri, Some(&session), None)).await;
        assert_eq!(response.status(), status, "{uri}");
    }
}

#[tokio::test]
async fn a_focused_block_loads_every_filled_field() {
    let app = app();
    let refused = send(&app, get("/equipe/acervo/instancia/10/campos", None, None)).await;
    assert_eq!(refused.status(), StatusCode::SEE_OTHER);

    // Bia reads the catalog but does not catalogue: she gets the fields to read.
    let session = signed_in_as(&app, "bia").await;
    let page = body(send(&app, get("/equipe/acervo", Some(&session), None)).await).await;
    assert!(page.contains(r#"data-fields="/equipe/acervo/instancia/10/campos?level=work""#));
    assert!(page.contains(r#"data-fields="/equipe/acervo/instancia/10/campos?level=instance""#));

    let work = body(
        send(
            &app,
            get(
                "/equipe/acervo/instancia/10/campos?level=work",
                Some(&session),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(work.contains("Assis, Machado de, 1839-1908"));
    assert!(work.contains("person · author · main entry"));
    assert!(work.contains("Bentinho recorda Capitu."));
    assert!(work.contains("869.3"));
    // Only what is filled: the record has no audience.
    assert!(!work.contains("Intended audience"));
    assert!(!work.contains("<table>"), "items belong to the Instance");

    let instance = body(
        send(
            &app,
            get(
                "/equipe/acervo/instancia/10/campos?level=instance",
                Some(&session),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(instance.contains("256 p."));
    assert!(instance.contains("9788535910667"));
    assert!(instance.contains("Local note"));
    assert!(instance.contains("Doação da família Silva."));
    assert!(instance.contains("000123"));
    assert!(instance.contains("T-77"));
    assert!(instance.contains("869.3 A848d"));
    // Names in place of codes (exemplares.md, item 29).
    assert!(instance.contains("<td>Main Library</td>"));
    assert!(instance.contains("<td>Normal loan</td>"));
    assert!(!instance.contains("Edition"));

    let missing = send(
        &app,
        get("/equipe/acervo/instancia/20/campos", Some(&session), None),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let unknown = send(
        &app,
        get(
            "/equipe/acervo/instancia/10/campos?level=hub",
            Some(&session),
            None,
        ),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::BAD_REQUEST);
}

/// The CSRF token the catalog page hands to its script.
#[tokio::test]
async fn an_open_family_shows_every_filled_field_of_its_blocks_in_reading_order() {
    let app = app();
    let anonymous = send(
        &app,
        get("/equipe/acervo/instancia/10/resumo?level=work", None, None),
    )
    .await;
    assert_eq!(anonymous.status(), StatusCode::SEE_OTHER);

    let session = signed_in_as(&app, "bia").await;
    let page = body(send(&app, get("/equipe/acervo", Some(&session), None)).await).await;
    assert!(page.contains(r#"data-summary="/equipe/acervo/instancia/10/resumo?level=work""#));
    assert!(page.contains(r#"data-summary="/equipe/acervo/instancia/10/resumo?level=instance""#));
    assert!(
        page.contains(r#"<div class="card-summary">"#),
        "short fields without JavaScript"
    );

    let summary = |level: &'static str| {
        let app = app.clone();
        let session = session.clone();
        async move {
            let uri = format!("/equipe/acervo/instancia/10/resumo?level={level}");
            send(&app, get(&uri, Some(&session), None)).await
        }
    };
    let work = body(summary("work").await).await;
    let order = [
        "Origin date",
        "Contributions",
        "Content",
        "Languages",
        "Classification",
        "Summary",
        "Award note",
    ];
    let positions: Vec<usize> = order
        .iter()
        .map(|label| work.find(&format!(">{label}<")).unwrap())
        .collect();
    assert!(positions.is_sorted(), "{order:?} at {positions:?}");
    assert!(work.contains("1899"));
    assert!(work.contains(
        "Assis, Machado de, 1839-1908 <span class=\"chip-qualifier\">author · main entry</span>"
    ));
    assert!(
        work.contains("Prêmio Fictício"),
        "an unplaced statement is still shown"
    );
    assert!(
        !work.contains("Dom Casmurro"),
        "the block keeps its own title"
    );
    assert!(!work.contains("Subjects"), "nothing empty");

    let instance = body(summary("instance").await).await;
    let responsibility = instance.find("Machado de Assis").unwrap();
    let publication = instance.find("Rio de Janeiro : Garnier, 1899").unwrap();
    let identifiers = instance.find("9788535910667").unwrap();
    let extent = instance.find("256 p.").unwrap();
    let note = instance.find("Doação da família Silva.").unwrap();
    assert!(responsibility < publication && publication < identifiers);
    assert!(identifiers < extent && extent < note);
    assert!(instance.contains(r#"class="summary-row summary-text""#));

    assert_eq!(summary("hub").await.status(), StatusCode::BAD_REQUEST);
    let missing = send(
        &app,
        get("/equipe/acervo/instancia/999/resumo", Some(&session), None),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_open_family_has_a_record_toolbar_column_adds_and_edit_apart_from_focus() {
    let app = app();
    // Ana catalogues: the toolbar, the column adds and an Edit button on each block.
    let ana = signed_in(&app).await;
    let page = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(
        page.contains(r#"<div class="record-toolbar" role="toolbar" aria-label="Record actions">"#)
    );
    assert!(page.contains(r#"<span class="record-node">bf:Work/1</span>"#));
    assert!(page.contains(r#"<a class="tool-btn" href="/equipe/acervo/importar">"#));
    assert!(page.contains(
        r#"href="/equipe/acervo/lote/marc?format=marcxml&amp;head=w1" download>MARCXML</a>"#
    ));
    assert!(page.contains(r#"data-action="family-to-list" data-head="w1""#));
    assert!(page.contains(r#"data-history="/equipe/acervo/obra/1/historico""#));
    assert!(page.contains(r#"data-history="/equipe/acervo/instancia/10/origem""#));
    // Nothing still to come is shown (interface §22 item 13): no disabled AI button.
    assert!(!page.contains(r#"class="tool-btn tool-ai""#) && !page.contains("Coming soon"));
    assert!(
        page.contains(r#"class="card-add add-instance" data-action="new-instance" data-from="10""#)
    );
    assert!(page.contains(
        r#"class="card-add add-item" data-action="edit-items" data-from="10" data-pick="focused""#
    ));
    assert!(page.contains(r#"<button type="button" class="card-edit" data-action="edit-block" title="Edit this block">"#));
    // The toolbar is not part of the <summary>, so its buttons never toggle the family.
    let (summary, _) = page.split_once("</summary>").unwrap();
    assert!(!summary.contains("record-toolbar"));

    // Bia only reads: no import, history, adds or Edit.
    let bia = signed_in_as(&app, "bia").await;
    let read_only = body(send(&app, get("/equipe/acervo", Some(&bia), None)).await).await;
    assert!(read_only.contains("record-toolbar"));
    assert!(!read_only.contains("/equipe/acervo/importar"));
    assert!(!read_only.contains("data-history="));
    assert!(!read_only.contains("card-edit"));
    assert!(!read_only.contains("add-instance"));
    assert!(!read_only.contains("add-work"));
}

#[tokio::test]
async fn plus_work_offers_the_relations_and_puts_an_expression_in_a_hub() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let page = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(page.contains(r#"class="card-add add-work" data-action="new-work" data-from="10""#));

    // The form names the stored Work and asks how the new one stands to it.
    let form = body(
        send(
            &app,
            get("/equipe/acervo/instancia/10/nova-obra", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(form.contains(r#"data-endpoint="/equipe/acervo/obra/1/obras" data-create="family""#));
    assert!(form.contains("How the new Work stands to <cite>Dom Casmurro</cite>"));
    assert!(form.contains(r#"<input type="radio" name="relation" value="expressionOf" checked>"#));
    for property in [
        "translationOf",
        "derivativeOf",
        "partOf",
        "supplementTo",
        "continues",
    ] {
        assert!(
            form.contains(&format!(r#"value="{property}">"#)),
            "{property}"
        );
    }
    // The creator carries over, marked; the stored title does not fill the new one.
    assert!(
        form.contains(r#"data-change="Contributions" data-error="contributions" data-inherited"#)
    );
    assert!(form.contains("Assis, Machado de"));
    assert!(form.contains(r#"<span class="inherited-mark">from the stored Work</span>"#));
    assert!(!form.contains(r#"value="Dom Casmurro""#));

    let token = page_token(&app, &ana).await;
    let translation = r#"{"relation": "translationOf", "work": [{"Title": "Dom Casmurro (English)"}], "instance": []}"#;
    let created = send(
        &app,
        post_json(
            "/equipe/acervo/obra/1/obras",
            Some(&ana),
            Some(&token),
            translation,
        ),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    // The page that starts at the Hub's family.
    assert_eq!(
        body(created).await,
        r#"{"instance":904,"family":"/equipe/acervo?after=h6.dom%20casmurro#f-h7"}"#
    );
    {
        let edits = editor.0.lock().unwrap();
        let Some((_, Edit::NewExpression(new))) = edits.last() else {
            panic!("not an expression");
        };
        assert_eq!(new.of, WorkId(1));
        assert_eq!(new.record.work_title, "Dom Casmurro (English)");
        assert_eq!(new.record.relations.len(), 1);
    }

    // A continuation is a family of its own, with no Hub.
    let continuation =
        r#"{"relation": "continues", "work": [{"Title": "Dom Casmurro II"}], "instance": []}"#;
    let created = send(
        &app,
        post_json(
            "/equipe/acervo/obra/1/obras",
            Some(&ana),
            Some(&token),
            continuation,
        ),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    assert!(matches!(
        editor.0.lock().unwrap().last(),
        Some((_, Edit::NewRelatedWork(new))) if new.record.hub.is_none() && new.record.relations.len() == 1
    ));
}

#[tokio::test]
async fn plus_work_refuses_an_unknown_relation_or_work_and_readers() {
    let app = app();
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let translation = r#"{"relation": "translationOf", "work": [{"Title": "Dom Casmurro (English)"}], "instance": []}"#;
    let unknown = r#"{"relation": "relatedTo", "work": [{"Title": "X"}], "instance": []}"#;
    let refused = send(
        &app,
        post_json(
            "/equipe/acervo/obra/1/obras",
            Some(&ana),
            Some(&token),
            unknown,
        ),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body(refused).await.contains(r#""field":"relation""#));
    let missing = send(
        &app,
        post_json(
            "/equipe/acervo/obra/404/obras",
            Some(&ana),
            Some(&token),
            translation,
        ),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let bia = signed_in_as(&app, "bia").await;
    let forbidden = send(
        &app,
        get("/equipe/acervo/instancia/10/nova-obra", Some(&bia), None),
    )
    .await;
    assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);
}

async fn page_token(app: &Router, session: &str) -> String {
    let page = body(send(app, get("/equipe/acervo", Some(session), None)).await).await;
    page.split(r#"data-csrf=""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap()
        .to_owned()
}

fn post_json(uri: &str, session: Option<&str>, token: Option<&str>, json: &str) -> Request<Body> {
    let mut builder = Request::post(uri).header(header::CONTENT_TYPE, "application/json");
    if let Some(session) = session {
        builder = builder.header(header::COOKIE, session);
    }
    if let Some(token) = token {
        builder = builder.header("x-elzevir-csrf", token);
    }
    builder.body(Body::from(json.to_owned())).unwrap()
}

#[tokio::test]
async fn an_edit_needs_a_session_its_token_and_the_cataloguing_permission() {
    let app = app();
    let edit = r#"{"version": 1, "changes": [{"Summary": "Novo."}]}"#;
    let anonymous = send(&app, post_json("/equipe/acervo/obra/1", None, None, edit)).await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let no_token = send(
        &app,
        post_json("/equipe/acervo/obra/1", Some(&ana), None, edit),
    )
    .await;
    assert_eq!(no_token.status(), StatusCode::FORBIDDEN);
    let wrong = send(
        &app,
        post_json("/equipe/acervo/obra/1", Some(&ana), Some("x"), edit),
    )
    .await;
    assert_eq!(wrong.status(), StatusCode::FORBIDDEN);

    let bia = signed_in_as(&app, "bia").await;
    let bia_token = page_token(&app, &bia).await;
    let reader = send(
        &app,
        post_json("/equipe/acervo/obra/1", Some(&bia), Some(&bia_token), edit),
    )
    .await;
    assert_eq!(reader.status(), StatusCode::FORBIDDEN);

    let accepted = send(
        &app,
        post_json("/equipe/acervo/obra/1", Some(&ana), Some(&token), edit),
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::OK);
    assert_eq!(body(accepted).await, r#"{"version":2}"#);
}

#[tokio::test]
async fn an_invalid_or_stale_edit_is_refused_field_by_field() {
    let app = app();
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let invalid = send(
        &app,
        post_json(
            "/equipe/acervo/instancia/10",
            Some(&ana),
            Some(&token),
            r#"{"version": 1, "changes": [{"Title": "  "}, {"Identifiers": [{"kind": "isbn", "value": "9788535910668", "qualifier": null}]}]}"#,
        ),
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let invalid = body(invalid).await;
    assert!(invalid.contains(r#""field":"title","key":"edit-error-title-empty""#));
    assert!(invalid.contains("This ISBN is not valid"));

    let stale = send(
        &app,
        post_json(
            "/equipe/acervo/instancia/10",
            Some(&ana),
            Some(&token),
            r#"{"version": 5, "changes": [{"Edition": "2. ed."}]}"#,
        ),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    assert_eq!(body(stale).await, r#"{"current":2}"#);
}

#[tokio::test]
async fn the_rows_of_a_property_are_read_into_its_statements_or_refused_at_its_field() {
    let app = app();
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let accepted = send(
        &app,
        post_json(
            "/equipe/acervo/obra/1",
            Some(&ana),
            Some(&token),
            r#"{"version": 1, "changes": [{"Statements": {"property": "awards", "rows": [{"text": "Jabuti", "language": null, "kept": null}]}}, {"Summary": "Novo."}]}"#,
        ),
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::OK);
    let refused = send(
        &app,
        post_json(
            "/equipe/acervo/obra/1",
            Some(&ana),
            Some(&token),
            r#"{"version": 2, "changes": [{"Statements": {"property": "content", "rows": [{"concept": "contentTypes/xyz"}]}}]}"#,
        ),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body(refused)
            .await
            .contains(r#""field":"content","key":"edit-error-statement""#)
    );
    let instance = send(
        &app,
        post_json(
            "/equipe/acervo/instancia/10",
            Some(&ana),
            Some(&token),
            r#"{"version": 1, "changes": [{"Statements": {"property": "dimensions", "rows": [{"text": "21 cm"}]}}]}"#,
        ),
    )
    .await;
    assert_eq!(instance.status(), StatusCode::OK);
    let itself = send(
        &app,
        post_json(
            "/equipe/acervo/obra/1",
            Some(&ana),
            Some(&token),
            r#"{"version": 1, "changes": [{"Relations": [{"kind": "part_of", "work": 1}]}]}"#,
        ),
    )
    .await;
    assert_eq!(itself.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body(itself).await.contains("edit-error-relation-itself"));
    let related = send(
        &app,
        post_json(
            "/equipe/acervo/obra/1",
            Some(&ana),
            Some(&token),
            r#"{"version": 1, "changes": [{"Relations": [{"kind": "part_of", "work": 7}]}]}"#,
        ),
    )
    .await;
    assert_eq!(related.status(), StatusCode::OK);
}

#[tokio::test]
async fn an_item_has_a_form_of_its_statements_that_saves_by_property() {
    let app = app();
    let ana = signed_in(&app).await;
    let form = body(
        send(
            &app,
            get("/equipe/acervo/exemplar/3/campos", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(form.contains(r#"data-endpoint="/equipe/acervo/exemplar/3" data-version="4""#));
    assert!(form.contains(r#"data-property="custodialHistory""#));
    assert!(form.contains("Doação da família Baldi"));
    // The typed parts are the grid's.
    assert!(!form.contains(r#"data-property="shelfMark""#));
    let missing = send(
        &app,
        get("/equipe/acervo/matriz/9/campos", Some(&ana), None),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let token = page_token(&app, &ana).await;
    let saved = send(
        &app,
        post_json(
            "/equipe/acervo/exemplar/3",
            Some(&ana),
            Some(&token),
            r#"{"version": 1, "changes": [{"Statements": {"property": "physicalLocation", "rows": [{"text": "Estante 4"}]}}]}"#,
        ),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let typed = send(
        &app,
        post_json(
            "/equipe/acervo/exemplar/3",
            Some(&ana),
            Some(&token),
            r#"{"version": 1, "changes": [{"Summary": "x"}]}"#,
        ),
    )
    .await;
    assert!(typed.status().is_client_error());
}

#[tokio::test]
async fn a_cataloguer_gets_the_focused_block_as_a_form_of_every_field() {
    let app = app();
    let ana = signed_in(&app).await;
    let work = body(
        send(
            &app,
            get(
                "/equipe/acervo/instancia/10/campos?level=work",
                Some(&ana),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(work.contains(r#"data-endpoint="/equipe/acervo/obra/1" data-version="1""#));
    assert!(work.contains(r#"data-change="Contributions""#));
    assert!(work.contains(r#"value="Assis, Machado de, 1839-1908""#));
    // Every field, filled or not, in fixed sections, with nothing to expand.
    assert!(!work.contains("<details"));
    let (content, rest) = work
        .split_once(r#"class="form-section-heading">Subjects<"#)
        .unwrap();
    assert!(content.contains(r#"data-change="Audience""#));
    assert!(content.contains(r#"data-property="content""#));
    assert!(rest.contains(r#"data-change="Subjects""#));
    assert!(rest.contains(r#"data-property="awards""#));

    let instance = body(
        send(
            &app,
            get(
                "/equipe/acervo/instancia/10/campos?level=instance",
                Some(&ana),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(instance.contains(r#"data-endpoint="/equipe/acervo/instancia/10" data-version="1""#));
    assert!(instance.contains(r#"value="9788535910667""#));
    // A book's new identifier starts as an ISBN.
    let identifiers = instance
        .split(r#"data-change="Identifiers""#)
        .nth(1)
        .unwrap();
    let blank = identifiers.split("<template>").nth(1).unwrap();
    let blank = blank.split("</template>").next().unwrap();
    assert!(blank.contains(r#"<option value="isbn" selected>"#));
    // Hiding from the OPAC is a check of the administrative metadata, off by default.
    let (_, admin) = instance
        .split_once(r#"class="form-section-heading">Administrative metadata<"#)
        .unwrap();
    let hidden = admin.split(r#"data-change="OpacHidden""#).nth(1).unwrap();
    assert!(hidden.contains(r#"data-shape="check"><input type="checkbox">"#));
}

#[tokio::test]
async fn suggestions_list_existing_agents_and_subjects_by_prefix() {
    let app = app();
    let anonymous = send(
        &app,
        get("/equipe/acervo/sugestoes/agentes?q=as", None, None),
    )
    .await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

    let session = signed_in(&app).await;
    let short = body(
        send(
            &app,
            get("/equipe/acervo/sugestoes/agentes?q=a", Some(&session), None),
        )
        .await,
    )
    .await;
    assert_eq!(short, "[]");
    let agents = body(
        send(
            &app,
            get(
                "/equipe/acervo/sugestoes/agentes?q=%20ass",
                Some(&session),
                None,
            ),
        )
        .await,
    )
    .await;
    assert_eq!(
        agents,
        concat!(
            r#"[{"id":1,"heading":"Assis, Machado de, 1839-1908","kind":"person","detail":"person · LCNAF, VIAF · in 3 Works"},"#,
            r#"{"id":2,"heading":"Assunção, Maria","kind":"person","detail":"person · local · in 1 Work"}]"#
        )
    );
    let subjects = body(
        send(
            &app,
            get(
                "/equipe/acervo/sugestoes/assuntos?q=rom",
                Some(&session),
                None,
            ),
        )
        .await,
    )
    .await;
    assert_eq!(
        subjects,
        r#"[{"id":5,"heading":"Romance brasileiro","kind":"topic","thesaurus":"larpcal","detail":"topic · larpcal · local · in 2 Works"}]"#
    );
}

#[path = "staff_catalog/identifiers.rs"]
mod identifiers;

#[tokio::test]
async fn the_history_of_a_block_is_shown_to_cataloguers_only() {
    let app = app();
    let uri = "/equipe/acervo/instancia/10/historico";
    assert_eq!(
        send(&app, get(uri, None, None)).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let bia = signed_in_as(&app, "bia").await;
    assert_eq!(
        send(&app, get(uri, Some(&bia), None)).await.status(),
        StatusCode::FORBIDDEN
    );

    let ana = signed_in(&app).await;
    let history = body(send(&app, get(uri, Some(&ana), None)).await).await;
    assert!(history.contains(r#"<time class="history-when" datetime="2026-11-16T15:32:22Z">2026-11-16 15:32 UTC</time> <span class="history-who">ana</span> <span class="history-what">Changed: Edition, Dimensions</span>"#), "{history}");
    assert!(history.contains(r#"<span class="history-when">before the history</span> <span class="history-who">import or command line</span> <span class="history-what">Other change</span>"#));
    let work = body(
        send(
            &app,
            get("/equipe/acervo/obra/1/historico", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(work.contains("No change recorded yet."));
    // The import origin beside it follows the same permission; no import wrote here.
    let origin = "/equipe/acervo/instancia/10/origem";
    assert_eq!(
        send(&app, get(origin, Some(&bia), None)).await.status(),
        StatusCode::FORBIDDEN
    );
    let origin = body(send(&app, get(origin, Some(&ana), None)).await).await;
    assert!(origin.contains("No import kept a source row for this Instance."));
    // The form of the block says where its history is.
    let form = body(
        send(
            &app,
            get(
                "/equipe/acervo/instancia/10/campos?level=instance",
                Some(&ana),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(form.contains(r#"data-history="/equipe/acervo/instancia/10/historico""#));
}

#[tokio::test]
async fn a_cataloguer_creates_a_family_or_an_instance_from_the_screen() {
    let app = app();
    let family = r#"{"work": [{"Title": "Quincas Borba"}, {"Classes": [{"class": "Text"}]}], "instance": []}"#;
    let anonymous = send(&app, post_json("/equipe/acervo/nova", None, None, family)).await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let bia = signed_in_as(&app, "bia").await;
    let bia_token = page_token(&app, &bia).await;
    let reader = send(
        &app,
        post_json("/equipe/acervo/nova", Some(&bia), Some(&bia_token), family),
    )
    .await;
    assert_eq!(reader.status(), StatusCode::FORBIDDEN);

    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let created = send(
        &app,
        post_json("/equipe/acervo/nova", Some(&ana), Some(&token), family),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    // The page that starts at the new family: same sort key, the Work id before.
    assert_eq!(
        body(created).await,
        r#"{"instance":901,"family":"/equipe/acervo?after=w899.quincas%20borba#f-w900"}"#
    );

    // The rows of the properties go into the new record, or are refused at their field.
    let described = r#"{"work": [{"Title": "Quincas Borba"}, {"Classes": [{"class": "Text"}]}, {"Statements": {"property": "awards", "rows": [{"text": "Jabuti"}]}}], "instance": [{"Statements": {"property": "dimensions", "rows": [{"text": "21 cm"}]}}]}"#;
    let created = send(
        &app,
        post_json("/equipe/acervo/nova", Some(&ana), Some(&token), described),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let wrong = r#"{"work": [{"Title": "Quincas Borba"}, {"Classes": [{"class": "Text"}]}], "instance": [{"Statements": {"property": "historyOfWork", "rows": [{"text": "x"}]}}]}"#;
    let refused = send(
        &app,
        post_json("/equipe/acervo/nova", Some(&ana), Some(&token), wrong),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let empty = send(
        &app,
        post_json("/equipe/acervo/nova", Some(&ana), Some(&token), "{}"),
    )
    .await;
    assert_eq!(empty.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let empty = body(empty).await;
    assert!(empty.contains(r#""field":"title","key":"edit-error-title-empty""#));
    let print = r#"{"work": [{"Title": "Quincas Borba"}, {"Classes": [{"class": "Print"}]}], "instance": []}"#;
    let print = send(
        &app,
        post_json("/equipe/acervo/nova", Some(&ana), Some(&token), print),
    )
    .await;
    assert_eq!(print.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body(print)
            .await
            .contains(r#""field":"classes","key":"edit-error-class""#)
    );

    let instance = r#"{"changes": [{"Title": "Quincas Borba"}, {"Edition": "2. ed."}]}"#;
    let added = send(
        &app,
        post_json(
            "/equipe/acervo/obra/1/instancias",
            Some(&ana),
            Some(&token),
            instance,
        ),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    assert_eq!(body(added).await, r#"{"instance":902}"#);
    let unknown = send(
        &app,
        post_json(
            "/equipe/acervo/obra/404/instancias",
            Some(&ana),
            Some(&token),
            instance,
        ),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_new_record_forms_start_blank_or_carry_over_the_previous_record() {
    let app = app();
    let bia = signed_in_as(&app, "bia").await;
    let listing = body(send(&app, get("/equipe/acervo", Some(&bia), None)).await).await;
    assert!(!listing.contains(r#"data-action="new-family""#));
    let refused = send(&app, get("/equipe/acervo/nova", Some(&bia), None)).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let ana = signed_in(&app).await;
    let listing = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(listing.contains(r#"data-action="new-family""#));
    assert!(listing.contains(r#"data-action="new-instance" data-from="10""#));

    let blank = body(send(&app, get("/equipe/acervo/nova", Some(&ana), None)).await).await;
    assert!(blank.contains(r#"data-endpoint="/equipe/acervo/nova" data-create="family""#));
    assert!(blank.contains(r#"data-part="work""#) && blank.contains(r#"data-part="instance""#));
    // A blank family starts as a printed book, each class with its icon.
    assert!(
        blank.contains(r#"<option value="Text" data-icon="content-text" selected>Text</option>"#)
    );
    assert!(
        blank.contains(
            r#"<option value="Print" data-icon="carrier-print" selected>Printed</option>"#
        )
    );
    assert!(blank.contains(r#"<svg class="select-icon" aria-hidden="true" focusable="false"><use href="/static/elzevir-icons.svg#content-text"></use></svg>"#));
    assert!(!blank.contains("data-inherited"));

    let next = body(send(&app, get("/equipe/acervo/nova?from=10", Some(&ana), None)).await).await;
    // Language and classes carry over, marked; title and contributors do not.
    assert!(next.contains(r#"data-change="Languages" data-error="languages" data-inherited"#));
    assert!(next.contains(r#"data-change="Classes" data-error="classes" data-inherited"#));
    assert!(next.contains("from the previous record"));
    assert!(!next.contains("Dom Casmurro") && !next.contains("Assis, Machado de"));

    let instance = body(
        send(
            &app,
            get("/equipe/acervo/instancia/10/nova", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(
        instance
            .contains(r#"data-endpoint="/equipe/acervo/obra/1/instancias" data-create="instance""#)
    );
    assert!(instance.contains(r#"value="Dom Casmurro""#));
    assert!(!instance.contains("9788535910667"));
    assert!(!instance.contains("256 p."));

    // "Like this" copies the Instance but its identifiers (item 22).
    assert!(listing.contains(r#"data-action="copy-instance" data-from="10""#));
    let copy = body(
        send(
            &app,
            get(
                "/equipe/acervo/instancia/10/nova?copiar=1",
                Some(&ana),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(
        copy.contains(r#"data-endpoint="/equipe/acervo/obra/1/instancias" data-create="instance""#)
    );
    assert!(copy.contains("New Instance like this one"));
    assert!(copy.contains(r#"value="Dom Casmurro""#) && copy.contains("256 p."));
    assert!(!copy.contains("9788535910667"));
}

#[tokio::test]
async fn a_batch_of_items_is_refused_cell_by_cell_or_saved_whole() {
    let app = app();
    let uri = "/equipe/acervo/instancia/10/exemplares";
    let batch = r#"{"version": 1, "rows": [{"id": 3, "barcode": "0001", "home_branch": "1", "policy": "1"}, {"barcode": "0002", "home_branch": "1", "policy": "1", "price": "12,50"}]}"#;
    let anonymous = send(&app, post_json(uri, None, None, batch)).await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let bia = signed_in_as(&app, "bia").await;
    let bia_token = page_token(&app, &bia).await;
    let reader = send(&app, post_json(uri, Some(&bia), Some(&bia_token), batch)).await;
    assert_eq!(reader.status(), StatusCode::FORBIDDEN);

    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let saved = send(&app, post_json(uri, Some(&ana), Some(&token), batch)).await;
    assert_eq!(saved.status(), StatusCode::OK);
    let answer = r#"{"version":2,"ids":[3,501],"barcodes":[null,null]}"#;
    assert_eq!(body(saved).await, answer);

    let bad = r#"{"version": 1, "rows": [{"barcode": "0001", "home_branch": "1", "policy": "1"}, {"barcode": "0001", "home_branch": "", "policy": "1", "price": "doação"}]}"#;
    let refused = send(&app, post_json(uri, Some(&ana), Some(&token), bad)).await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let refused = body(refused).await;
    assert!(refused.contains(r#"{"row":0,"field":"barcode","key":"items-error-barcode-taken""#));
    assert!(refused.contains(r#"{"row":1,"field":"home_branch","key":"items-error-required""#));
    assert!(refused.contains(r#"{"row":1,"field":"price","key":"items-error-price""#));
    assert!(refused.contains("Another item already has this barcode."));

    let stale = send(
        &app,
        post_json(
            uri,
            Some(&ana),
            Some(&token),
            &batch.replace(r#""version": 1"#, r#""version": 4"#),
        ),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_cataloguer_gets_the_item_grid_with_its_rows_and_lists() {
    let app = app();
    let bia = signed_in_as(&app, "bia").await;
    let refused = send(
        &app,
        get("/equipe/acervo/instancia/10/exemplares", Some(&bia), None),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let listing = body(send(&app, get("/equipe/acervo", Some(&bia), None)).await).await;
    assert!(!listing.contains(r#"data-action="edit-items""#));

    let ana = signed_in(&app).await;
    let listing = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(listing.contains(r#"data-action="edit-items" data-from="10""#));
    let grid = body(
        send(
            &app,
            get("/equipe/acervo/instancia/10/exemplares", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(
        grid.contains(r#"data-endpoint="/equipe/acervo/instancia/10/exemplares" data-version="1""#)
    );
    assert!(grid.contains(r#"<tr data-id="3">"#));
    for cell in ["000123", "T-77", "869.3 A848d", "45,90"] {
        assert!(
            grid.contains(&format!(r#"<td role="gridcell" tabindex="-1">{cell}</td>"#)),
            "{cell}"
        );
    }
    assert!(grid.contains(r#"<i data-col="home_branch" data-list="branches" data-inherited></i>"#));
    assert!(grid.contains(r#"<i data-col="barcode"></i>"#));
    // A coded cell shows the name and keeps the code (item 29).
    assert!(grid.contains(r#"<td role="gridcell" tabindex="-1" data-value="1">Main Library</td>"#));
    assert!(grid.contains(r#"<td role="gridcell" tabindex="-1" data-value="1">Normal loan</td>"#));
    assert!(grid.contains(r#"<datalist id="grid-list-branches"><option value="Main Library" data-code="1"></option><option value="East Branch" data-code="2"></option></datalist>"#));
    // A new Item starts with the call number of the class and the author table
    // (docs/specs/catalog/call-number.md).
    assert!(grid.contains(r#" data-suggested="869.3 A848d">"#));
    assert!(
        grid.contains("Suggested call number: <strong>869.3 A848d</strong> (table entry Assi)")
    );
}

fn post_form(uri: &str, session: Option<&str>, form: &str) -> Request<Body> {
    let mut builder =
        Request::post(uri).header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(session) = session {
        builder = builder.header(header::COOKIE, session);
    }
    builder.body(Body::from(form.to_owned())).unwrap()
}

/// docs/specs/catalog/complete-bibframe.md, item 23d.
#[tokio::test]
async fn a_cataloguer_lists_and_changes_the_registries() {
    let app = app();
    let uri = "/equipe/admin/cadastros";
    let anonymous = send(&app, get(uri, None, None)).await;
    assert_eq!(anonymous.status(), StatusCode::SEE_OTHER);
    let bia = signed_in_as(&app, "bia").await;
    assert_eq!(
        send(&app, get(uri, Some(&bia), None)).await.status(),
        StatusCode::FORBIDDEN
    );

    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let page = body(send(&app, get(uri, Some(&ana), None)).await).await;
    assert!(page.contains(r#"<article class="registry-branch" id="branch-1">"#));
    assert!(page.contains(r#"name="name" value="Main Library""#));
    assert!(page.contains(r#"name="name" value="General stacks""#));
    assert!(page.contains(r#"name="name" value="Normal loan""#));
    // No Koha code on the page: the core does not know them.
    assert!(!page.contains("STACKS"));
    assert!(!page.contains("Saved."));

    let rename = |csrf: &str, name: &str| {
        format!("csrf={csrf}&action=rename&list=sublocations&id=1&name={name}")
    };
    let unsigned = send(&app, post_form(uri, None, &rename(&token, "Estantes"))).await;
    assert_eq!(unsigned.status(), StatusCode::UNAUTHORIZED);
    let wrong_token = send(&app, post_form(uri, Some(&ana), &rename("x", "Estantes"))).await;
    assert_eq!(wrong_token.status(), StatusCode::FORBIDDEN);
    let bia_token = page_token(&app, &bia).await;
    let reader = send(
        &app,
        post_form(uri, Some(&bia), &rename(&bia_token, "Estantes")),
    )
    .await;
    assert_eq!(reader.status(), StatusCode::FORBIDDEN);
    let unknown = send(
        &app,
        post_form(
            uri,
            Some(&ana),
            &format!("csrf={token}&action=rename&list=patrons&id=1&name=B"),
        ),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::BAD_REQUEST);

    let empty = send(&app, post_form(uri, Some(&ana), &rename(&token, "+"))).await;
    assert_eq!(empty.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body(empty)
            .await
            .contains(r#"<p class="codes-alert codes-refused" role="alert">"#)
    );

    let saved = send(
        &app,
        post_form(uri, Some(&ana), &rename(&token, "Estantes+gerais")),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::SEE_OTHER);
    let location = saved.headers().get(header::LOCATION).unwrap();
    assert_eq!(
        location,
        "/equipe/admin/cadastros?saved=1#registry-branches"
    );
    let place = send(
        &app,
        post_form(
            uri,
            Some(&ana),
            &format!("csrf={token}&action=create&list=collections&branch=1&name=Infantil"),
        ),
    )
    .await;
    assert_eq!(
        place.headers().get(header::LOCATION).unwrap(),
        "/equipe/admin/cadastros?saved=1#branch-1"
    );
    let after = body(
        send(
            &app,
            get("/equipe/admin/cadastros?saved=1", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(after.contains("Saved."));
}

/// docs/specs/catalog/barcode-scan.md, items 4 to 10.
#[tokio::test]
async fn a_scanned_code_opens_its_family_and_tells_the_page_what_to_open() {
    let app = app();
    let ana = signed_in(&app).await;
    let page = |uri: &'static str, session: String| {
        let app = app.clone();
        async move { body(send(&app, get(uri, Some(&session), None)).await).await }
    };

    // A barcode: the family alone, open, with the Instance and the Item for the grid.
    let barcode = page("/equipe/acervo?q=000123", ana.clone()).await;
    assert!(barcode.contains(
        r#"<section id="families" aria-live="polite" data-scan="known" data-scan-instance="10" data-scan-item="3">"#
    ));
    assert_eq!(barcode.matches(r#"<li class="family" id="f-w"#).count(), 1);
    assert!(barcode.contains(r#"<details class="family-focus" open>"#));

    // An ISBN, as ISBN-10 with hyphens: the same Instance, no Item.
    let isbn = page("/equipe/acervo?q=85-359-1066-2", ana.clone()).await;
    assert!(isbn.contains(r#"data-scan="known" data-scan-instance="10">"#));

    // A valid ISBN nobody has: a new family with it, for a cataloguer only.
    let unknown = page("/equipe/acervo?q=9788535902778", ana.clone()).await;
    assert!(unknown.contains(r#"data-scan="new-isbn" data-scan-isbn="9788535902778">"#));
    let bia = signed_in_as(&app, "bia").await;
    let reader = page("/equipe/acervo?q=9788535902778", bia).await;
    assert!(!reader.contains("data-scan="));

    // Text, and a later page of a search, are searches.
    let text = page("/equipe/acervo?q=casmurro", ana.clone()).await;
    assert!(!text.contains("data-scan="));
    let later = page("/equipe/acervo?q=000123&from=0", ana.clone()).await;
    assert!(!later.contains("data-scan="));

    // The new family's form starts with the ISBN; an invalid one is ignored.
    let form = page("/equipe/acervo/nova?isbn=8535902775", ana.clone()).await;
    assert!(form.contains("9788535902778"));
    let invalid = page("/equipe/acervo/nova?isbn=9788535902779", ana).await;
    assert!(!invalid.contains("978853590277"));
}

/// docs/specs/catalog/authorities.md.
#[tokio::test]
async fn a_cataloguer_renames_an_agent_knowing_how_many_records_change() {
    let app = app();
    let ana = signed_in(&app).await;
    let listing = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(listing.contains(r#"data-fields="/equipe/acervo/autoridade/1/campos""#));
    let bia = signed_in_as(&app, "bia").await;
    let listing = body(send(&app, get("/equipe/acervo", Some(&bia), None)).await).await;
    // A reader opens no block: only the read-only Works dialog (authorities.md, item 28).
    assert!(!listing.contains("/equipe/acervo/autoridade/1/campos"));
    assert!(listing.contains(r#"data-works="/equipe/acervo/autoridade/1/obras""#));
    let refused = send(
        &app,
        get("/equipe/acervo/autoridade/1/campos", Some(&bia), None),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let form = body(
        send(
            &app,
            get("/equipe/acervo/autoridade/1/campos", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(form.contains(r#"data-endpoint="/equipe/acervo/autoridade/1" data-version="1""#));
    assert!(form.contains(r#"data-change="Heading""#));
    assert!(form.contains(r#"value="Assis, Machado de, 1839-1908""#));
    assert!(form.contains("Saving changes 3 Works and 4 records."));
    // Its identifiers elsewhere are chips: a web address opens under its dataset's name.
    assert!(form.contains(r#"<a class="chip chip-identifier" href="http://viaf.org/viaf/27068555" target="_blank" rel="noopener noreferrer" title="http://viaf.org/viaf/27068555">VIAF</a>"#));
    assert!(form.contains(
        r#"<span class="chip chip-identifier" title="(DLC)n  79021164">(DLC)n  79021164</span>"#
    ));
    let missing = send(
        &app,
        get("/equipe/acervo/autoridade/7/campos", Some(&ana), None),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    let token = page_token(&app, &ana).await;
    let post = |json: &'static str| {
        post_json(
            "/equipe/acervo/autoridade/1",
            Some(&ana),
            Some(&token),
            json,
        )
    };
    let empty = body(
        send(
            &app,
            post(r#"{"version": 1, "changes": [{"Heading": " "}]}"#),
        )
        .await,
    )
    .await;
    assert!(empty.contains(r#""field":"heading","key":"edit-error-heading-empty""#));
    let duplicate = body(
        send(
            &app,
            post(r#"{"version": 1, "changes": [{"Heading": "Taken"}]}"#),
        )
        .await,
    )
    .await;
    assert!(duplicate.contains(r#""key":"edit-error-heading-taken""#));
    // Merge with it… opens this agent's merge dialog with the one that has the heading
    // chosen (authority-merge.md, item 15).
    assert!(duplicate.contains(
        r#""merge":{"endpoint":"/equipe/acervo/autoridade/1/fundir","choose":"bf:Agent/2","label":"Merge with it…"}"#
    ));
    let stale = send(
        &app,
        post(r#"{"version": 7, "changes": [{"Heading": "Assis, M."}]}"#),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    let saved = send(
        &app,
        post(r#"{"version": 1, "changes": [{"Heading": " Assis, M. "}]}"#),
    )
    .await;
    assert_eq!(body(saved).await, r#"{"version":2}"#);
}

#[tokio::test]
async fn a_cataloguer_links_an_authority_by_its_role() {
    let app = app();
    let ana = signed_in(&app).await;
    let listing = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(listing.contains(r#"data-action="link-authority""#));
    let bia = signed_in_as(&app, "bia").await;
    let listing = body(send(&app, get("/equipe/acervo", Some(&bia), None)).await).await;
    assert!(!listing.contains(r#"data-action="link-authority""#));
    let refused = send(
        &app,
        get("/equipe/acervo/obra/3/autoridade/nova", Some(&bia), None),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let form = body(
        send(
            &app,
            get("/equipe/acervo/obra/3/autoridade/nova", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(
        form.contains(
            r#"data-endpoint="/equipe/acervo/obra/3/autoridades" data-create="authority""#
        )
    );
    assert!(form.contains(r#"data-change="Link""#));
    assert!(form.contains(r#"<option value="genre_form">"#));
    assert!(form.contains(r#"<option value="subject">"#));

    let token = page_token(&app, &ana).await;
    let post = |json: &'static str| {
        post_json(
            "/equipe/acervo/obra/3/autoridades",
            Some(&ana),
            Some(&token),
            json,
        )
    };
    let topic_as_author = body(
        send(
            &app,
            post(r#"{"changes": [{"Link": {"kind": "topic", "heading": "Cafe", "role": "contribution", "relator": null, "thesaurus": null}}]}"#),
        )
        .await,
    )
    .await;
    assert!(topic_as_author.contains(r#""key":"link-error-not-an-agent""#));
    let twice = body(
        send(
            &app,
            post(r#"{"changes": [{"Link": {"kind": "topic", "heading": "Linked", "role": "subject", "relator": null, "thesaurus": "lcsh"}}]}"#),
        )
        .await,
    )
    .await;
    assert!(twice.contains(r#""field":"link","key":"link-error-already-linked""#));
    let linked = send(
        &app,
        post(r#"{"changes": [{"Link": {"kind": "person", "heading": " Portinari, Candido ", "role": "contribution", "relator": "ill", "thesaurus": null}}]}"#),
    )
    .await;
    assert_eq!(body(linked).await, r#"{"version":2}"#);

    // A place of publication needs the Instance in focus, named in the address.
    let form = body(
        send(
            &app,
            get(
                "/equipe/acervo/obra/3/autoridade/nova?instancia=30",
                Some(&ana),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(form.contains(r#"data-endpoint="/equipe/acervo/obra/3/autoridades?instancia=30""#));
    let place = r#"{"changes": [{"Link": {"kind": "place", "heading": "Rio de Janeiro", "role": "place", "relator": null, "thesaurus": null}}]}"#;
    let without = body(send(&app, post(place)).await).await;
    assert!(without.contains(r#""key":"link-error-no-instance""#));
    let placed = send(
        &app,
        post_json(
            "/equipe/acervo/obra/3/autoridades?instancia=30",
            Some(&ana),
            Some(&token),
            place,
        ),
    )
    .await;
    assert_eq!(body(placed).await, r#"{"version":2}"#);
}

#[tokio::test]
async fn a_cataloguer_renames_a_subject_from_the_authorities_column() {
    let app = app();
    let ana = signed_in(&app).await;
    let listing = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(listing.contains(r#"data-fields="/equipe/acervo/assunto/1/campos""#));
    assert!(listing.contains("elzevir-icons.svg#subject-topic"));
    let bia = signed_in_as(&app, "bia").await;
    let refused = send(
        &app,
        get("/equipe/acervo/assunto/1/campos", Some(&bia), None),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let form = body(
        send(
            &app,
            get("/equipe/acervo/assunto/1/campos", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(form.contains(r#"data-endpoint="/equipe/acervo/assunto/1" data-version="1""#));
    assert!(form.contains(r#"value="Romance brasileiro""#));
    assert!(form.contains("Saving changes 2 Works and 2 records."));
    assert!(!form.contains("form-identifiers"));
    let missing = send(
        &app,
        get("/equipe/acervo/assunto/2/campos", Some(&ana), None),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    let token = page_token(&app, &ana).await;
    let post =
        |json: &'static str| post_json("/equipe/acervo/assunto/1", Some(&ana), Some(&token), json);
    let duplicate = body(
        send(
            &app,
            post(r#"{"version": 1, "changes": [{"Heading": "Taken"}]}"#),
        )
        .await,
    )
    .await;
    assert!(duplicate.contains(r#""key":"edit-error-subject-taken""#));
    assert!(
        duplicate
            .contains(r#""endpoint":"/equipe/acervo/assunto/1/fundir","choose":"bf:Subject/2""#)
    );
    let saved = send(
        &app,
        post(r#"{"version": 1, "changes": [{"Heading": "Ficcao brasileira"}]}"#),
    )
    .await;
    assert_eq!(body(saved).await, r#"{"version":2}"#);
}

/// Two made-up sources: `Exemplo` finds one draft of Instance 10's record (25 in all), and
/// `Fora` never answers.
struct Sources;

impl DraftSource for Sources {
    fn search(&self, query: &DraftQuery, page: u32) -> Vec<SourceResult> {
        (0..2)
            .filter_map(|index| self.search_one(index, query, page))
            .collect()
    }

    fn sources(&self) -> Vec<String> {
        vec!["Exemplo".to_owned(), "Fora".to_owned()]
    }

    fn search_one(&self, index: usize, _: &DraftQuery, _: u32) -> Option<SourceResult> {
        let record = bibframe_to_marc(&stored(10).record, None);
        let outcome = match index {
            0 => SourceOutcome::Found {
                total: 25,
                drafts: vec![Draft {
                    origin: "sru:Exemplo".to_owned(),
                    summary: DraftSummary::of(&record).unwrap(),
                    record,
                }],
                skipped: 0,
            },
            1 => SourceOutcome::NoResponse,
            _ => return None,
        };
        Some(SourceResult {
            source: self.sources().get(index)?.clone(),
            outcome,
        })
    }
}

fn station_app() -> (Router, Arc<common::Editor>) {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)).with_draft_sources(Arc::new(Sources)));
    (app, editor)
}

/// The key of the draft `Exemplo` finds.
async fn draft_key(app: &Router, session: &str) -> String {
    let found = body(
        send(
            app,
            get(
                "/equipe/acervo/fontes/0?isbn=9788535910667",
                Some(session),
                None,
            ),
        )
        .await,
    )
    .await;
    found
        .split(r#"data-draft=""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn the_capture_station_asks_each_source_on_its_own() {
    // Without sources there is no station.
    let plain = app();
    let ana = signed_in(&plain).await;
    let form = body(send(&plain, get("/equipe/acervo/nova", Some(&ana), None)).await).await;
    assert!(!form.contains("draft-open"));
    let none = send(
        &plain,
        get("/equipe/acervo/fontes/0?isbn=1", Some(&ana), None),
    )
    .await;
    assert_eq!(none.status(), StatusCode::NOT_FOUND);

    let (app, _) = station_app();
    let ana = signed_in(&app).await;
    let bia = signed_in_as(&app, "bia").await;
    let form = body(send(&app, get("/equipe/acervo/nova", Some(&ana), None)).await).await;
    assert!(form.contains(r#"data-action="draft-open""#));
    assert!(form.contains(r#"<h4 class="draft-source-name">Exemplo</h4>"#));
    assert!(!form.contains("data-auto"));
    // A scanned ISBN the catalog lacks opens the station and searches at once (item 6).
    let scanned = body(
        send(
            &app,
            get("/equipe/acervo/nova?isbn=85-359-0277-5", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(scanned.contains(r#"class="draft-station" data-auto hidden"#));
    assert!(scanned.contains(r#"name="isbn" value="9788535902778""#));

    let anonymous = send(&app, get("/equipe/acervo/fontes/0?isbn=1", None, None)).await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let reader = send(
        &app,
        get("/equipe/acervo/fontes/0?isbn=1", Some(&bia), None),
    )
    .await;
    assert_eq!(reader.status(), StatusCode::FORBIDDEN);
    let empty = send(
        &app,
        get("/equipe/acervo/fontes/0?title=+", Some(&ana), None),
    )
    .await;
    assert_eq!(empty.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body(empty).await, "Fill in at least one field.");

    let found = body(
        send(
            &app,
            get(
                "/equipe/acervo/fontes/0?isbn=9788535910667",
                Some(&ana),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(found.contains("25 found"), "{found}");
    assert!(found.contains(r#"<span class="draft-title">Dom Casmurro</span>"#));
    assert!(found.contains("ISBN 9788535910667"));
    assert!(found.contains(r#"data-action="draft-approve" data-draft=""#));
    assert!(found.contains(r#"data-action="draft-more" data-page="2""#));
    let silent = body(
        send(
            &app,
            get("/equipe/acervo/fontes/1?isbn=1", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(silent.contains("No response."));
    let missing = send(
        &app,
        get("/equipe/acervo/fontes/2?isbn=1", Some(&ana), None),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_approved_draft_fills_the_new_family_and_is_stored_only_on_create() {
    let (app, editor) = station_app();
    let ana = signed_in(&app).await;
    let key = draft_key(&app, &ana).await;
    // Approving fills the form; the ISBN the catalog has leads to its grid (item 12).
    let drafted = body(
        send(
            &app,
            get(
                &format!("/equipe/acervo/nova?rascunho={key}"),
                Some(&ana),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(drafted.contains(&format!(r#"class="draft-note" data-draft="{key}""#)));
    assert!(drafted.contains("Draft from Exemplo"));
    assert!(drafted.contains(
        r#"This catalog already has ISBN 9788535910667. <a href="/equipe/acervo?q=9788535910667">"#
    ));
    assert!(drafted.contains(r#"value="Dom Casmurro""#));
    let expired = send(
        &app,
        get("/equipe/acervo/nova?rascunho=nope", Some(&ana), None),
    )
    .await;
    assert_eq!(expired.status(), StatusCode::NOT_FOUND);
    assert!(
        editor.0.lock().unwrap().is_empty(),
        "nothing stored before Create"
    );

    // Creating keeps the record as received, with its origin (item 13).
    let token = page_token(&app, &ana).await;
    let family = format!(
        r#"{{"work": [{{"Title": "Dom Casmurro"}}, {{"Classes": [{{"class": "Text"}}]}}], "instance": [], "draft": "{key}"}}"#
    );
    let created = send(
        &app,
        post_json("/equipe/acervo/nova", Some(&ana), Some(&token), &family),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    {
        let edits = editor.0.lock().unwrap();
        let Some((_, Edit::NewRecord(record))) = edits.last() else {
            panic!("no new record");
        };
        assert_eq!(record.instance.origin.as_deref(), Some("sru:Exemplo"));
        assert!(
            record
                .source
                .as_ref()
                .is_some_and(|source| !source.is_empty())
        );
        assert!(record.items.is_empty());
    }
    let stale = family.replace(&key, "nope");
    let refused = send(
        &app,
        post_json("/equipe/acervo/nova", Some(&ana), Some(&token), &stale),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body(refused)
            .await
            .contains(r#""field":"draft","key":"draft-expired""#)
    );
}

/// One made-up authority source, `Nomes`, that finds one person.
struct Authorities;

impl AuthoritySource for Authorities {
    fn search_authorities(
        &self,
        query: &AuthorityQuery,
        page: u32,
    ) -> Vec<SourceResult<AuthorityDraft>> {
        self.search_one_authority(0, query, page)
            .into_iter()
            .collect()
    }

    fn authority_sources(&self) -> Vec<String> {
        vec!["Nomes".to_owned()]
    }

    fn search_one_authority(
        &self,
        index: usize,
        query: &AuthorityQuery,
        _: u32,
    ) -> Option<SourceResult<AuthorityDraft>> {
        (index == 0).then(|| SourceResult {
            source: "Nomes".to_owned(),
            outcome: SourceOutcome::Found {
                total: 1,
                drafts: vec![AuthorityDraft {
                    origin: "sru:Nomes".to_owned(),
                    heading: AuthorityHeading {
                        kind: query.kind(),
                        heading: "Portinari, Candido, 1903-1962".to_owned(),
                        subdivisions: Vec::new(),
                        dates: Some("1903-1962".to_owned()),
                        identifier: Some("(XX-Ex)n  00000003".to_owned()),
                        variants: vec!["Portinari, C.".to_owned()],
                    },
                }],
                skipped: 0,
            },
        })
    }
}

#[tokio::test]
async fn the_authority_form_searches_the_authority_sources() {
    // Without authority sources the form has no search, and the route answers 404.
    let plain = app();
    let ana = signed_in(&plain).await;
    let form = body(
        send(
            &plain,
            get("/equipe/acervo/obra/3/autoridade/nova", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(!form.contains("authority-station"));
    let none = send(
        &plain,
        get(
            "/equipe/acervo/fontes-de-autoridade/0?name=a&class=person",
            Some(&ana),
            None,
        ),
    )
    .await;
    assert_eq!(none.status(), StatusCode::NOT_FOUND);

    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)).with_authority_sources(Arc::new(Authorities)));
    let ana = signed_in(&app).await;
    let bia = signed_in_as(&app, "bia").await;
    let form = body(
        send(
            &app,
            get("/equipe/acervo/obra/3/autoridade/nova", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(form.contains(r#"data-action="authority-search""#));
    assert!(form.contains(r#"data-endpoint="/equipe/acervo/fontes-de-autoridade""#));
    assert!(form.contains(r#"<h4 class="draft-source-name">Nomes</h4>"#));
    assert!(form.contains(r#"data-name="identifier""#));

    let ask = |session: Option<&str>, query: &str| {
        get(
            &format!("/equipe/acervo/fontes-de-autoridade/{query}"),
            session,
            None,
        )
    };
    assert_eq!(
        send(&app, ask(None, "0?name=a&class=person"))
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send(&app, ask(Some(&bia), "0?name=a&class=person"))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let empty = send(&app, ask(Some(&ana), "0?name=+&class=person")).await;
    assert_eq!(empty.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let unknown = send(&app, ask(Some(&ana), "0?name=a&class=author")).await;
    assert_eq!(unknown.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body(unknown).await, "Choose a class.");
    assert_eq!(
        send(&app, ask(Some(&ana), "1?name=a&class=person"))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    let found = body(send(&app, ask(Some(&ana), "0?name=Portinari&class=person")).await).await;
    assert!(found.contains("1 found"), "{found}");
    assert!(found.contains(r#"<span class="draft-title">Portinari, Candido, 1903-1962</span>"#));
    assert!(
        found.contains("(XX-Ex)n  00000003 | See from: Portinari, C."),
        "{found}"
    );
    assert!(found.contains(
        r#"data-action="authority-approve" data-kind="person" data-heading="Portinari, Candido, 1903-1962" data-subdivisions="" data-identifier="(XX-Ex)n  00000003" data-source="Nomes""#
    ));
}

#[tokio::test]
async fn the_authority_form_links_the_approved_identifier() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)).with_authority_sources(Arc::new(Authorities)));
    let ana = signed_in(&app).await;
    // "Link" sends the approved identifier with the row; it becomes the `$0`.
    let token = page_token(&app, &ana).await;
    let post = |json: &'static str| {
        post_json(
            "/equipe/acervo/obra/3/autoridades?instancia=30",
            Some(&ana),
            Some(&token),
            json,
        )
    };
    let placed = body(
        send(
            &app,
            post(r#"{"changes": [{"Link": {"kind": "place", "heading": "Rio", "role": "place", "relator": null, "thesaurus": null, "identifier": "(XX-Ex)sh1"}}]}"#),
        )
        .await,
    )
    .await;
    assert!(
        placed.contains(r#""key":"link-error-identifier-place""#),
        "{placed}"
    );
    let linked = send(
        &app,
        post(r#"{"changes": [{"Link": {"kind": "person", "heading": "Portinari, Candido, 1903-1962", "role": "contribution", "relator": null, "thesaurus": null, "identifier": "(XX-Ex)n  00000003"}}]}"#),
    )
    .await;
    assert_eq!(body(linked).await, r#"{"version":2}"#);
    let edits = editor.0.lock().unwrap();
    let Some((_, Edit::Link(link))) = edits.last() else {
        panic!("no link");
    };
    assert_eq!(
        link.role,
        AuthorityRole::Contribution {
            kind: AgentKind::Person,
            heading: "Portinari, Candido, 1903-1962".to_owned(),
            relator: None,
            identifier: Some("(XX-Ex)n  00000003".to_owned()),
        }
    );
}

#[path = "staff_catalog/advanced_search.rs"]
mod advanced_search;
#[path = "staff_catalog/authority_review.rs"]
mod authority_review;
#[path = "staff_catalog/authority_works.rs"]
mod authority_works;
#[path = "staff_catalog/card.rs"]
mod card;
#[path = "staff_catalog/classifying.rs"]
mod classifying;
#[path = "staff_catalog/deleting_blocks.rs"]
mod deleting_blocks;
#[path = "staff_catalog/details.rs"]
mod details;
#[path = "staff_catalog/duplicates.rs"]
mod duplicates;
#[path = "staff_catalog/edition.rs"]
mod edition;
#[path = "staff_catalog/item_batches.rs"]
mod item_batches;
#[path = "staff_catalog/looking_for_covers.rs"]
mod looking_for_covers;
#[path = "staff_catalog/moving.rs"]
mod moving;

#[path = "staff_catalog/authority_linking.rs"]
mod authority_linking;
#[path = "staff_catalog/duplicate_authorities.rs"]
mod duplicate_authorities;
#[path = "staff_catalog/merging.rs"]
mod merging;
#[path = "staff_catalog/parts_and_host.rs"]
mod parts_and_host;
#[path = "staff_catalog/saved_searches.rs"]
mod saved_searches;
#[path = "staff_catalog/series.rs"]
mod series;
#[path = "staff_catalog/suggesting.rs"]
mod suggesting;
#[path = "staff_catalog/unlinking.rs"]
mod unlinking;
#[path = "staff_catalog/unused_authorities.rs"]
mod unused_authorities;
