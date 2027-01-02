// SPDX-License-Identifier: GPL-3.0-or-later
//! HTTP-level tests of the OPAC search and record pages over fakes
//! (docs/specs/opac/search-and-record.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

mod common;
mod contract;

use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use elzevir_app::catalog::{
    Contributor, InstanceView, ItemStatus, ItemView, LoanedUntil, Movement,
};
use elzevir_app::listing::{
    Family, FamilyCursor, FamilyHead, FamilyInstance, FamilyWork, ShownSubject,
};
use elzevir_app::material::{CarrierKind, ContentKind, Material};
use elzevir_app::memory::{MemoryProbe, MemoryReport};
use elzevir_app::search::SearchHit;
use elzevir_app::staff::{StaffAccount, StaffDirectory, StaffDirectoryError};
use elzevir_domain::catalog::{
    AgentKind, BranchId, HubId, IdentifierKind, InstanceId, ItemId, NoteKind, PolicyId, SubjectId,
    SubjectKind, SublocationId, WorkId,
};
use elzevir_web::{AppState, OpacPorts, StaffPorts, WebConfig, router};
use elzevir_web_templates::I18n;
use http_body_util::BodyExt;
use tower::ServiceExt;

use common::{Catalog, Index};

struct NoStaff;

impl StaffDirectory for NoStaff {
    fn by_login(&self, _: &str) -> Result<Option<StaffAccount>, StaffDirectoryError> {
        Ok(None)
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

fn view(id: i64, title: &str) -> InstanceView {
    InstanceView {
        id: InstanceId(id),
        version: 1,
        work: WorkId(id),
        work_version: 1,
        work_title: title.to_owned(),
        title_key: title.to_lowercase(),
        hub: None,
        material: Material {
            content: Some(ContentKind::Text),
            carrier: Some(CarrierKind::Print),
        },
        relations: Vec::new(),
        title: title.to_owned(),
        other_titles: Vec::new(),
        chain_titles: Vec::new(),
        series: None,
        series_titles: Vec::new(),
        edition: None,
        extent: None,
        place: None,
        typed_notes: Vec::new(),
        content_warnings: Vec::new(),
        other_summaries: Vec::new(),
        physical: None,
        details: Vec::new(),
        publisher: Some("Editora".to_owned()),
        date: Some("1995".to_owned()),
        classification: Some("310.62".to_owned()),
        summary: None,
        audience: Some("Ensino médio.".to_owned()),
        genres: vec!["Romances".to_owned()],
        audience_codes: Vec::new(),
        supplements: Vec::new(),
        original_languages: Vec::new(),
        contributors: vec![
            Contributor::new(AgentKind::Person, "Silva, Ana".to_owned()),
            Contributor {
                role: Some("trl".to_owned()),
                role_term: Some("trad.".to_owned()),
                ..Contributor::new(AgentKind::Person, "Souza, Rui".to_owned())
            },
            Contributor {
                role: Some("ths".to_owned()),
                ..Contributor::new(AgentKind::Person, "Prado, Inês".to_owned())
            },
        ],
        subjects: Vec::new(),
        contributor_variants: Vec::new(),
        subject_variants: Vec::new(),
        cancelled_numbers: Vec::new(),
        identifiers: Vec::new(),
        notes: vec![
            (NoteKind::General, "Inclui índice.".to_owned()),
            (NoteKind::Contents, "Parte 1 -- Parte 2.".to_owned()),
        ],
        languages: vec!["por".to_owned()],
        hosts: elzevir_app::host_view::IndexedHosts::default(),
        electronic_locations: Vec::new(),
        opac_hidden: false,
        hidden_by_rule: false,
        cover: None,
    }
}

fn item(id: i64, status: ItemStatus) -> ItemView {
    ItemView {
        id: ItemId(id),
        barcode: Some(format!("B{id}")),
        inventory_number: None,
        home_branch: BranchId(1),
        holding_branch: BranchId(1),
        policy: PolicyId(1),
        call_number: Some("310.62 P94".to_owned()),
        location: Some(SublocationId(1)),
        collection: None,
        status,
        due: None,
        movement: Movement::Shelved,
        acquired_on: None,
        source: None,
        opac_hidden: false,
        courses: Vec::new(),
        taken: Vec::new(),
    }
}

fn hit(id: i64, title: &str) -> SearchHit {
    SearchHit {
        instance: InstanceId(id),
        work: WorkId(id),
        hub: None,
        score: 1.0,
        title: title.to_owned(),
        main_contributor: Some("Prefeitura".to_owned()),
        date: Some("1995".to_owned()),
        material: Material {
            content: Some(ContentKind::Text),
            carrier: Some(CarrierKind::Print),
        },
        call_number: Some("310.62 P94".to_owned()),
    }
}

const LOST: ItemStatus = ItemStatus {
    not_for_loan: 0,
    damaged: 0,
    lost: 1,
    withdrawn: 0,
    restricted: 0,
};

fn app(catalog: Arc<Catalog>, hits: Vec<SearchHit>) -> Router {
    app_with(catalog, hits, Vec::new())
}

fn app_with(catalog: Arc<Catalog>, hits: Vec<SearchHit>, families: Vec<Family>) -> Router {
    router(state_with(catalog, hits, families))
}

fn state_with(catalog: Arc<Catalog>, hits: Vec<SearchHit>, families: Vec<Family>) -> AppState {
    AppState::new(
        Arc::new(NoStaff),
        Arc::new(NoCounters),
        OpacPorts {
            catalog,
            index: Arc::new(Index(hits)),
        },
        StaffPorts {
            listing: Arc::new(common::Families(families)),
            records: Arc::new(common::Records(Vec::new())),
            editor: Arc::new(common::Editor::default()),
            suggestions: Arc::new(common::Suggestions),
            items: Arc::new(common::ItemGrid),
            statements: Arc::new(common::Statements),
            history: Arc::new(common::History),
            authorities: Arc::new(common::Authorities),
            work_lists: Arc::new(common::WorkLists),
        },
        I18n::english().unwrap(),
        WebConfig::default(),
    )
}

fn catalog() -> Catalog {
    let catalog = Catalog::default();
    let mut records = catalog.records.lock().unwrap();
    records.insert(
        1,
        (
            1,
            view(1, "Perfil <Anuário>"),
            vec![item(1, ItemStatus::default()), item(2, LOST)],
        ),
    );
    records.insert(2, (1, view(2, "Sem exemplares"), Vec::new()));
    drop(records);
    catalog
}

async fn get(app: &Router, uri: &str, htmx: bool) -> (StatusCode, String) {
    let mut request = Request::get(uri);
    if htmx {
        request = request.header("HX-Request", "true");
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

#[tokio::test]
async fn results_show_availability_and_escape_titles() {
    let app = app(
        Arc::new(catalog()),
        vec![hit(1, "Perfil <Anuário>"), hit(2, "Sem exemplares")],
    );
    let (status, html) = get(&app, "/search?q=perfil", false).await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("<html"));
    assert!(html.contains("2 results"));
    assert!(html.contains(r#"href="/record/1""#));
    assert!(html.contains("Perfil &#60;Anuário&#62;") || html.contains("Perfil &lt;Anuário&gt;"));
    assert!(html.contains("1 of 2 available"));
    assert!(html.contains("No copies"));
    assert!(
        html.contains(
            r#"<use href="/static/elzevir-icons.svg#content-text"></use></svg>Text</span>"#
        )
    );
    assert!(html.contains("#carrier-print"));
    // The staff card's visual language (docs/specs/opac/search-and-record.md, item 16).
    assert!(html.contains(r#"<li class="result opac-hit">"#));
    assert!(html.contains(r#"<span class="authority-chip">Prefeitura</span>"#));
    // The drawn cover (covers.md, item 29).
    assert!(html.contains(r#"<span class="cover-stack opac-hit-cover result-cover"><span class="book-cover" aria-hidden="true"><svg class="drawn-cover""#));
    assert!(html.contains(r#"<span class="opac-call-pill signal-available">310.62 P94</span>"#));
    assert!(html.contains(r#"<span class="opac-call-pill ">310.62 P94</span>"#));
}

/// The fixture library marks status 2 as read there (search-and-record.md, item 4a).
#[tokio::test]
async fn what_is_not_lent_but_read_at_the_library_is_said_apart() {
    let kept = |not_for_loan| ItemStatus {
        not_for_loan,
        ..ItemStatus::default()
    };
    let catalog = catalog();
    for (id, items) in [
        (
            3,
            vec![item(1, kept(0)), item(2, kept(2)), item(3, kept(1))],
        ),
        (4, vec![item(4, kept(2))]),
        (5, vec![item(5, kept(1))]),
    ] {
        let mut records = catalog.records.lock().unwrap();
        records.insert(id, (1, view(id, "Dicionario"), items));
    }
    let hits = (3..=5).map(|id| hit(id, "Dicionario")).collect();
    let app = app(Arc::new(catalog), hits);
    let (_, results) = get(&app, "/search?q=dicionario", false).await;
    for text in [
        "1 of 3 available, 1 to read at the library",
        "To read at the library",
        "No copies available",
    ] {
        assert!(results.contains(text), "{text}: {results}");
    }
    let (_, record) = get(&app, "/record/3", false).await;
    assert!(record.contains("To read at the library"), "{record}");
    assert!(record.contains("Not for loan"), "{record}");
    let (_, api) = checked(&app, "/api/v1/search?q=dicionario", "/api/v1/search").await;
    let counts: Vec<_> = api["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["available"].as_u64(), row["read_here"].as_u64()))
        .collect();
    assert_eq!(
        counts,
        [(Some(1), Some(1)), (Some(0), Some(1)), (Some(0), Some(0))]
    );
}

#[tokio::test]
async fn an_htmx_request_gets_only_the_result_list() {
    let app = app(Arc::new(catalog()), vec![hit(1, "Perfil")]);
    let (status, html) = get(&app, "/search?q=perfil", true).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!html.contains("<html"));
    assert!(html.trim_start().starts_with(r#"<section id="results""#));
    assert!(html.contains("1 result"));
}

/// The list an HTMX request gets is the whole page's, chips and page links included,
/// without counting a facet value (docs/specs/catalog/advanced-search.md, item 38).
#[tokio::test]
async fn the_list_alone_is_the_page_s_list_and_counts_no_facet() {
    let hits: Vec<SearchHit> = (1..=45).map(|id| hit(id, "Livro")).collect();
    let app = app(Arc::new(catalog()), hits);
    let list_of = |html: &str| {
        let (_, from_list) = html.split_once(r#"<section id="results""#).unwrap();
        let (list, _) = from_list.split_once("</section>").unwrap();
        format!(r#"<section id="results"{list}</section>"#)
    };
    for uri in [
        "/search?q=livro",
        "/search?q=livro&f=language:por&year_from=1990&year_to=2000&page=2",
        "/search?q=livro&sort=title_az",
    ] {
        let (_, page) = get(&app, uri, false).await;
        let (status, list) = get(&app, uri, true).await;
        assert_eq!(status, StatusCode::OK, "{uri}");
        assert_eq!(list.trim(), list_of(&page), "{uri}");
        assert!(page.contains(r#"id="advanced-form""#), "{uri}");
        assert!(!list.contains(r#"id="advanced-form""#), "{uri}");
    }
    let (_, filtered) = get(&app, "/search?q=livro&f=language:por", true).await;
    assert!(filtered.contains("chip-filter"));
    assert!(filtered.contains("advanced-stale"));
    // Counting fails for this search: the whole page needs the counts, the list does not.
    let (whole, _) = get(&app, "/search?q=uncountedfixture", false).await;
    assert_eq!(whole, StatusCode::SERVICE_UNAVAILABLE);
    let (list, html) = get(&app, "/search?q=uncountedfixture", true).await;
    assert_eq!(list, StatusCode::OK);
    assert!(html.contains("45 results"));
}

#[tokio::test]
async fn pages_link_with_the_query_encoded() {
    let hits = (1..=45).map(|id| hit(id, "Livro")).collect();
    let app = app(Arc::new(Catalog::default()), hits);
    let (_, first) = get(&app, "/search?q=caf%C3%A9+%26+p%C3%A3o", false).await;
    assert!(first.contains("45 results"));
    assert!(first.contains("/search?q=caf%C3%A9%20%26%20p%C3%A3o&amp;page=2"));
    assert!(!first.contains("rel=\"prev\""));
    let (_, last) = get(&app, "/search?q=livro&page=3", false).await;
    assert!(last.contains("rel=\"prev\""));
    assert!(!last.contains("rel=\"next\""));
    // A page that is not a number is the first one.
    let (status, _) = get(&app, "/search?q=livro&page=abc", false).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn an_empty_query_shows_no_list() {
    let app = app(Arc::new(catalog()), vec![hit(1, "Perfil")]);
    let (status, html) = get(&app, "/search?q=+++", false).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!html.contains(r#"class="results""#));
    assert!(!html.contains("Nothing found"));
}

#[tokio::test]
async fn a_record_shows_its_items_and_is_rendered_once_per_version() {
    let catalog = Arc::new(catalog());
    let app = app(Arc::clone(&catalog), Vec::new());
    let (status, html) = get(&app, "/record/1", false).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        html.contains("<title>Perfil &#60;Anuário&#62;")
            || html.contains("<title>Perfil &lt;Anuário&gt;")
    );
    assert!(html.contains("Editora, 1995"));
    assert!(html.contains("Available"));
    assert!(html.contains("Lost"));
    // Names in place of codes (docs/specs/catalog/items.md, item 29).
    assert!(html.contains(
        r#"<span class="item-pill-text">Main Library | General stacks | 310.62 P94</span>"#
    ));
    assert!(html.contains("General stacks"));
    assert!(!html.contains(">1<"));
    assert!(html.contains(
        "<span class=\"field-label\">Contents</span>\n  <span class=\"field-value\">Parte 1 -- Parte 2.</span>"
    ));
    // Audience, genre, agents and item status each carry their icon (bibframe-completo.md,
    // item 17b).
    assert!(html.contains(
        r#"<span class="field-label">Audience</span>
  <span class="field-value chips"><span class="chip"><svg class="badge-icon" aria-hidden="true" focusable="false"><use href="/static/elzevir-icons.svg#audience"></use></svg>Ensino médio.</span></span>"#
    ));
    assert!(html.contains(r#"<span class="field-label">Genre and form</span>"#));
    assert!(html.contains(r#"elzevir-icons.svg#genre"></use></svg>Romances</span>"#));
    assert!(html.contains("elzevir-icons.svg#agent-person"));
    assert!(html.contains("elzevir-icons.svg#status-available"));
    assert!(html.contains("elzevir-icons.svg#status-unavailable"));
    assert!(html.contains(
        "<span class=\"field-label\">Notes</span>\n  <span class=\"field-value\">Inclui índice.</span>"
    ));
    assert!(!html.contains("<Anuário>"));
    // The four citation formats (docs/specs/catalog/citation-and-interchange.md, item 2).
    assert!(html.contains(r#"<summary class="tool-btn">Save record</summary>"#));
    for format in ["ris", "bibtex", "mods", "dc"] {
        assert!(html.contains(&format!(r#"href="/record/1/export?format={format}""#)));
    }
    assert_eq!(catalog.reads.load(Ordering::SeqCst), 1);
    let (_, again) = get(&app, "/record/1", false).await;
    assert_eq!(again, html);
    assert_eq!(catalog.reads.load(Ordering::SeqCst), 1);
    let (_, empty) = get(&app, "/record/2", false).await;
    assert!(empty.contains("This record has no copies."));
}

#[tokio::test]
async fn a_record_reads_as_the_staff_card() {
    let catalog = catalog();
    {
        let mut records = catalog.records.lock().unwrap();
        let view = &mut records.get_mut(&1).unwrap().1;
        view.place = Some("Curitiba".to_owned());
        view.series = Some("Pesquisa ; 103".to_owned());
        view.subjects = vec![(SubjectKind::Topic, "Democracia -- Paraná".to_owned())];
        view.identifiers = vec![
            (IdentifierKind::Lccn, "2005112813".to_owned()),
            (IdentifierKind::Isbn, "8570414560".to_owned()),
        ];
    }
    let app = app(Arc::new(catalog), Vec::new());
    let (status, html) = get(&app, "/record/1", false).await;
    assert_eq!(status, StatusCode::OK);
    // No family in the listing: the Work and the Instance still read as canvas blocks,
    // with the record's own fields (docs/specs/opac/search-and-record.md, items 17 to 19).
    assert!(html.contains(
        r#"<article class="card card-work" data-level="work" tabindex="0" data-node="w1">"#
    ));
    assert!(html.contains(r#"<article class="card card-instance found" data-level="instance" tabindex="0" data-node="i1" data-parent="w1""#));
    assert!(html.contains(r#"<h1 class="record-crumb">"#));
    assert!(html.contains("<span class=\"field-value\">Curitiba : Editora, 1995</span>"));
    assert!(html.contains("<span class=\"field-label\">Series</span>\n  <span class=\"field-value\">Pesquisa ; 103</span>"));
    assert!(html.contains(r#"<span class="chip mono">8570414560</span>"#));
    assert!(html.contains(
        r#"<span class="chip authority-chip"><svg class="badge-icon" aria-hidden="true" focusable="false"><use href="/static/elzevir-icons.svg#subject-topic"></use></svg>Democracia -- Paraná</span>"#
    ), "{html}");
    assert!(html.contains(r#"<span class="chip authority-chip"><svg class="badge-icon" aria-hidden="true" focusable="false"><use href="/static/elzevir-icons.svg#agent-person"></use></svg>Silva, Ana</span>"#));
    // What each other person did is beside the name (search-and-record.md, item 7a).
    assert!(
        html.contains(r#"Souza, Rui <small class="muted">(translator)</small></span>"#),
        "{html}"
    );
    assert!(
        html.contains(r#"Prado, Inês <small class="muted">(thesis advisor)</small></span>"#),
        "{html}"
    );
    assert!(html.contains("Authors and contributors"));
    assert!(html.contains(
        r#"<li class="item-pill signal-available" data-parent="i1" data-cord-label="items">"#
    ));
    // Nothing of the earlier two-pane card is left.
    for gone in ["opac-work", "opac-edition", "opac-copy", "<table"] {
        assert!(!html.contains(gone), "{gone}");
    }
}

fn canvas_instance(id: i64, title: &str, hidden: bool) -> FamilyInstance {
    FamilyInstance {
        id: InstanceId(id),
        version: 1,
        title: title.to_owned(),
        edition: None,
        place: Some("Curitiba".to_owned()),
        publisher: Some("Editora".to_owned()),
        date: Some("1995".to_owned()),
        extent: None,
        responsibility: None,
        series: None,
        isbn: None,
        material: Material::default(),
        items: vec![ItemView {
            inventory_number: Some(format!("TOMBO{id}")),
            barcode: Some(format!("BARRA{id}")),
            ..item(id, ItemStatus::default())
        }],
        opac_hidden: hidden,
        agents: Vec::new(),
        places: Vec::new(),
        elsewhere: 0,
        hidden_by_rule: false,
    }
}

fn canvas_work(id: i64, title: &str, instances: Vec<FamilyInstance>) -> FamilyWork {
    FamilyWork {
        id: WorkId(id),
        title: title.to_owned(),
        main_contributor: Some((AgentKind::Person, "Silva, Ana".to_owned())),
        main_agent: None,
        main_entry: true,
        main_roles: vec!["author".to_owned()],
        other_agents: Vec::new(),
        classification: Some("310.62".to_owned()),
        languages: vec!["por".to_owned()],
        other_titles: Vec::new(),
        genres: Vec::new(),
        audience: None,
        summary: None,
        coverage: Vec::new(),
        subjects: vec![ShownSubject {
            id: SubjectId(1),
            kind: SubjectKind::Topic,
            heading: "Estatística & censo".to_owned(),
        }],
        instances,
    }
}

/// Record 1 in Hub 5, beside a hidden edition and a Work whose only edition is hidden.
fn hub_family() -> Family {
    Family {
        cursor: FamilyCursor {
            sort_key: "perfil".to_owned(),
            head: FamilyHead::Hub(HubId(5)),
        },
        hub_title: Some("Perfil estatístico".to_owned()),
        works: vec![
            canvas_work(
                1,
                "Perfil",
                vec![
                    canvas_instance(1, "Perfil 1995", false),
                    canvas_instance(3, "Edição oculta", true),
                ],
            ),
            canvas_work(
                7,
                "Obra só oculta",
                vec![canvas_instance(8, "Também oculta", true)],
            ),
            canvas_work(9, "Tradução", vec![canvas_instance(10, "Profile", false)]),
        ],
    }
}

#[tokio::test]
async fn a_record_draws_its_family_canvas_without_what_the_opac_hides() {
    let catalog = catalog();
    catalog.records.lock().unwrap().get_mut(&1).unwrap().1.hub = Some(HubId(5));
    let app = app_with(Arc::new(catalog), Vec::new(), vec![hub_family()]);
    let (status, html) = get(&app, "/record/1", false).await;
    assert_eq!(status, StatusCode::OK);
    // The staff canvas's columns and cords (docs/specs/opac/search-and-record.md, item 21).
    assert!(html.contains(r#"<script type="module" src="/static/elzevir-cords.js"></script>"#));
    assert!(html.contains(r#"<article class="record opac-canvas opac-cards">"#));
    assert!(html.contains(r#"data-node="h5""#) && html.contains("Perfil estatístico"));
    assert!(html.contains(r#"data-node="w1""#) && html.contains(r#"data-node="w9""#));
    assert!(html.contains(r#"data-node="i10""#));
    assert!(html.contains(r#"href="/record/10""#));
    // The visited edition is marked; the authorities lead to a search.
    assert!(
        html.contains(r#"data-parent="w1" data-cord-label="edition" aria-current="page""#),
        "{html}"
    );
    assert!(html.contains("You are here"));
    assert!(
        !html.contains("canvas-more"),
        "a small family is drawn whole"
    );
    assert!(
        html.contains(r#"href="/search?q=Estat%C3%ADstica%20%26%20censo""#),
        "{html}"
    );
    // Hidden editions, and a Work left with none, are not drawn.
    for hidden in [
        "Edição oculta",
        "Também oculta",
        "Obra só oculta",
        r#"data-node="i3""#,
    ] {
        assert!(!html.contains(hidden), "{hidden}");
    }
    // No barcode, no inventory number, no staff action.
    for staff in ["BARRA", "TOMBO", "/equipe/", "data-action", "draggable"] {
        assert!(!html.contains(staff), "{staff}");
    }
    assert!(
        html.contains(
            r#"<span class="item-pill-text">Main Library | General stacks | 310.62 P94</span>"#
        ),
        "{html}"
    );
}

#[tokio::test]
async fn a_large_family_draws_the_works_around_the_record_and_counts_the_rest() {
    let catalog = catalog();
    catalog.records.lock().unwrap().get_mut(&1).unwrap().1.hub = Some(HubId(5));
    let mut family = hub_family();
    // Twenty Works; the record's own is the sixteenth.
    family.works = (0..20)
        .map(|n| {
            let instance = if n == 15 { 1 } else { 200 + n };
            canvas_work(
                100 + n,
                &format!("Obra {n}"),
                vec![canvas_instance(instance, &format!("Edição {n}"), false)],
            )
        })
        .collect();
    let app = app_with(Arc::new(catalog), Vec::new(), vec![family]);
    let (status, html) = get(&app, "/record/1", false).await;
    assert_eq!(status, StatusCode::OK);
    // The twelve Works up to the end of the family, the record's own among them
    // (docs/specs/opac/search-and-record.md, item 21).
    for drawn in 108..120 {
        assert!(
            html.contains(&format!(r#"data-node="w{drawn}""#)),
            "w{drawn}"
        );
    }
    for left in 100..108 {
        assert!(
            !html.contains(&format!(r#"data-node="w{left}""#)),
            "w{left}"
        );
    }
    assert!(html.contains(r#"aria-current="page""#));
    assert!(
        html.contains(
            r#"<a class="canvas-more" href="/search?q=Perfil%20estat%C3%ADstico">8 more works in this family</a>"#
        ),
        "{html}"
    );
}

#[tokio::test]
async fn a_record_outside_any_listed_family_keeps_its_own_blocks() {
    let app = app(Arc::new(catalog()), Vec::new());
    let (status, html) = get(&app, "/record/1", false).await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains(r#"data-node="w1""#) && html.contains(r#"data-node="i1""#));
    assert!(!html.contains("track-auth\"><div"), "no authority blocks");
    assert!(!html.contains(r#"data-node="a"#));
}

#[tokio::test]
async fn a_new_version_is_rendered_again() {
    let catalog = Arc::new(catalog());
    let app = app(Arc::clone(&catalog), Vec::new());
    let (_, before) = get(&app, "/record/1", false).await;
    {
        let mut records = catalog.records.lock().unwrap();
        let record = records.get_mut(&1).unwrap();
        record.0 = 2;
        record.2.push(item(3, ItemStatus::default()));
    }
    let (_, after) = get(&app, "/record/1", false).await;
    assert_eq!(catalog.reads.load(Ordering::SeqCst), 2);
    assert_ne!(before, after);
    assert_eq!(after.matches(">Available<").count(), 2);
}

#[tokio::test]
async fn loans_transfers_and_holds_show_at_once_without_a_new_version() {
    let catalog = Arc::new(catalog());
    let app = app(Arc::clone(&catalog), vec![hit(1, "Perfil")]);
    let (_, before) = get(&app, "/record/1", false).await;
    assert!(before.contains(">Available<"));
    {
        let mut records = catalog.records.lock().unwrap();
        let items = &mut records.get_mut(&1).unwrap().2;
        items[0].due = Some(LoanedUntil::Day(jiff::civil::date(2026, 12, 4)));
        items.push(ItemView {
            movement: Movement::InTransit,
            ..item(3, ItemStatus::default())
        });
        items.push(ItemView {
            movement: Movement::OnHoldShelf,
            ..item(4, ItemStatus::default())
        });
    }
    let (_, after) = get(&app, "/record/1", false).await;
    // The body comes from the cache; only the Items are read again.
    assert_eq!(catalog.reads.load(Ordering::SeqCst), 1);
    assert!(after.contains("On loan, due 2026-12-04"), "{after}");
    assert!(after.contains("In transit") && after.contains("On hold for a patron"));
    assert!(!after.contains(">Available<"));
    assert!(after.contains("elzevir-icons.svg#status-on-loan"));
    // Each copy pill takes the colour of its shelf signal, as on the staff card.
    for signal in ["on-loan", "in-transit", "on-hold", "out-of-circulation"] {
        assert!(
            after.contains(&format!(
                r#"<li class="item-pill signal-{signal}" data-parent="i1""#
            )),
            "{signal}: {after}"
        );
    }
    let (_, results) = get(&app, "/search?q=perfil", false).await;
    assert!(results.contains("No copies available"), "{results}");
}

#[tokio::test]
async fn unknown_records_are_404() {
    let app = app(Arc::new(catalog()), Vec::new());
    for uri in ["/record/99", "/record/abc", "/record/-1"] {
        let (status, html) = get(&app, uri, false).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        assert!(html.contains("Record not found"));
        assert!(html.contains("/static/elzevir-searching-crab.svg"));
    }
}

/// A browser gets a page with a way back; a script keeps the empty answer
/// (docs/specs/opac/search-and-record.md, item 8).
#[tokio::test]
async fn an_address_nothing_answers_leads_a_browser_back_to_the_catalog() {
    let app = app(Arc::new(catalog()), Vec::new());
    for (accept, page) in [("text/html,*/*;q=0.8", true), ("*/*", false)] {
        let request = Request::builder()
            .uri("/no-such-page")
            .header("accept", accept)
            .body(Body::empty())
            .unwrap();
        let answer = app.clone().oneshot(request).await.unwrap();
        assert_eq!(answer.status(), StatusCode::NOT_FOUND, "{accept}");
        let bytes = axum::body::to_bytes(answer.into_body(), usize::MAX)
            .await
            .unwrap();
        let html = String::from_utf8(bytes.to_vec()).unwrap();
        assert_eq!(html.is_empty(), !page, "{accept}: {html}");
        if page {
            assert!(html.contains("Page not found"), "{html}");
            assert!(html.contains("/static/elzevir-searching-crab.svg"));
            assert!(html.contains(r#"<a href="/">Back to the catalog</a>"#));
        }
    }
}

// The REST API (docs/specs/opac/api.md).

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
) -> (StatusCode, Option<String>, serde_json::Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let content_type = response
        .headers()
        .get("content-type")
        .map(|value| value.to_str().unwrap().to_owned());
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        content_type,
        serde_json::from_slice(&bytes).unwrap(),
    )
}

/// Calls `uri` and checks the answer against the response schema the document gives for
/// `path` and the status.
async fn checked(app: &Router, uri: &str, path: &str) -> (StatusCode, serde_json::Value) {
    let (status, content_type, body) = call(app, "GET", uri).await;
    assert_eq!(content_type.as_deref(), Some("application/json"), "{uri}");
    contract::check(path, "get", status.as_u16(), &body);
    (status, body)
}

#[tokio::test]
async fn the_api_publishes_its_contract() {
    let state = state_with(Arc::new(catalog()), Vec::new(), Vec::new());
    // A module that is off has no routes, so the one with operations of the API is on.
    let switches = state.module_switches();
    switches.set(elzevir_data::module::Module::CourseReserves, true);
    let app = router(state);
    let (status, content_type, document) = call(&app, "GET", "/api/v1/openapi.json").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        content_type.as_deref(),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(document["openapi"], "3.0.3");
    assert_eq!(document, contract::document());
    // Every documented operation is routed: none falls to the unknown-route answer.
    for (path, operations) in document["paths"].as_object().unwrap() {
        for method in operations.as_object().unwrap().keys() {
            let uri = path.replace("{id}", "1").replace("{item}", "1");
            let (status, _, body) = call(&app, &method.to_uppercase(), &uri).await;
            assert_ne!(status, StatusCode::METHOD_NOT_ALLOWED, "{method} {uri}");
            // This server has no patrons, no reports and no courses, so there a route may find
            // nothing.
            assert!(
                status != StatusCode::NOT_FOUND
                    || path.contains("/patron/")
                    || path.starts_with("/api/v1/reading-lists")
                    || path == "/api/v1/reports/{id}",
                "{method} {uri}: {body}"
            );
            // A route refuses a method it lacks, and the unknown-route answer refuses none.
            let (status, _, body) = call(&app, "PATCH", &uri).await;
            assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{uri}: {body}");
        }
    }
}

#[tokio::test]
async fn the_api_searches_like_the_opac() {
    let app = app(
        Arc::new(catalog()),
        vec![hit(1, "Perfil <Anuário>"), hit(2, "Sem exemplares")],
    );
    let (status, body) = checked(&app, "/api/v1/search?q=perfil&page=x", "/api/v1/search").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (body["total"].as_u64(), body["page"].as_u64()),
        (Some(2), Some(1))
    );
    let first = &body["results"][0];
    assert_eq!(first["title"], "Perfil <Anuário>");
    assert_eq!(
        (first["items"].as_u64(), first["available"].as_u64()),
        (Some(2), Some(1))
    );
    assert_eq!(
        (&first["content"], &first["carrier"]),
        (&"text".into(), &"print".into())
    );
    let (_, empty) = checked(&app, "/api/v1/search?q=+", "/api/v1/search").await;
    assert_eq!(empty["results"], serde_json::json!([]));
}

#[tokio::test]
async fn the_api_gives_a_record_without_who_has_its_items() {
    let catalog = Arc::new(catalog());
    {
        let mut records = catalog.records.lock().unwrap();
        let items = &mut records.get_mut(&1).unwrap().2;
        items[0].due = Some(LoanedUntil::Day(jiff::civil::date(2026, 12, 4)));
        items.push(ItemView {
            movement: Movement::InTransit,
            location: None,
            collection: None,
            ..item(3, ItemStatus::default())
        });
        let mut hidden = view(3, "Oculto");
        hidden.opac_hidden = true;
        records.insert(3, (1, hidden, vec![item(5, ItemStatus::default())]));
    }
    let app = app(catalog, Vec::new());
    let path = "/api/v1/instances/{id}";
    let (status, body) = checked(&app, "/api/v1/instances/1", path).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["contributors"][0],
        serde_json::json!({"kind": "person", "name": "Silva, Ana", "role": null, "role_term": null})
    );
    assert_eq!(
        body["notes"][1],
        serde_json::json!({"kind": "contents", "value": "Parte 1 -- Parte 2."})
    );
    let items = &body["items"];
    assert_eq!(items[0]["status"], "on_loan");
    assert_eq!(items[0]["due"], "2026-12-04");
    assert_eq!(items[0]["branch"], "Main Library");
    assert_eq!(items[0]["location"], "General stacks");
    assert_eq!(items[1]["status"], "lost");
    assert_eq!(
        (&items[2]["status"], &items[2]["location"]),
        (&"in_transit".into(), &serde_json::Value::Null)
    );
    assert!(!body.to_string().contains("B1"), "no barcode: {body}");
    for uri in [
        "/api/v1/instances/3",
        "/api/v1/instances/99",
        "/api/v1/instances/abc",
    ] {
        let (status, body) = checked(&app, uri, path).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(body, serde_json::json!({"error": "not_found"}));
    }
}

#[tokio::test]
async fn unknown_api_routes_and_methods_answer_in_json() {
    let app = app(Arc::new(catalog()), Vec::new());
    let (status, _, body) = call(&app, "GET", "/api/v1/biblios/1").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body, serde_json::json!({"error": "not_found"}));
    let (status, _, body) = call(&app, "POST", "/api/v1/search").await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(body, serde_json::json!({"error": "method_not_allowed"}));
}

/// An Instance with only electronic locations: the resource twice, a related resource with
/// its notes, and an address that must not become a link (search-and-record.md, items 22
/// to 24).
fn online_only() -> Catalog {
    use elzevir_app::description::{ElectronicLocation, LocationKind};
    let at = |address: &str, kind| ElectronicLocation {
        address: address.to_owned(),
        kind,
    };
    let catalog = Catalog::default();
    catalog.records.lock().unwrap().insert(
        3,
        (
            1,
            InstanceView {
                electronic_locations: vec![
                    at("javascript:alert(1)", LocationKind::Resource),
                    at("https://example.org/book?a=1&b=2", LocationKind::Resource),
                    at(
                        "https://example.org/contents",
                        LocationKind::Related {
                            notes: vec!["Table of contents".to_owned()],
                        },
                    ),
                    at("https://mirror.example.org/book", LocationKind::Resource),
                ],
                ..view(3, "Only online")
            },
            Vec::new(),
        ),
    );
    catalog
}

#[tokio::test]
async fn a_record_with_online_access_links_it_and_reads_as_available() {
    let app = app(Arc::new(online_only()), vec![hit(3, "Only online")]);
    let (status, page) = get(&app, "/record/3", false).await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("Online access"), "{page}");
    // Every location is a link, in order, escaped, and leaks nothing to the outside site.
    let book = r#"<a class="online-link" href="https://example.org/book?a=1&#38;b=2" rel="noopener noreferrer">"#;
    let book_amp = r#"<a class="online-link" href="https://example.org/book?a=1&amp;b=2" rel="noopener noreferrer">"#;
    let first = page
        .find(book)
        .or_else(|| page.find(book_amp))
        .expect(&page);
    let mirror = page
        .find(r#"href="https://mirror.example.org/book" rel="noopener noreferrer""#)
        .unwrap();
    assert!(first < mirror);
    // An address that is not a web address stays text.
    assert!(!page.contains(r#"href="javascript"#));
    assert!(page.contains("javascript:alert(1)"));
    // The related resource has its own row, with its note, and is not online access.
    assert!(page.contains("Related resources"));
    assert!(page.contains(
        r#"<a class="online-link" href="https://example.org/contents" rel="noopener noreferrer">https://example.org/contents</a> · Table of contents"#
    ));
    // The copies area says it is available online instead of "no copies".
    assert!(page.contains("Available online: see"));
    assert!(!page.contains("This record has no copies."));

    let (_, results) = get(&app, "/search?q=online", false).await;
    assert!(
        results.contains(r#"<span class="availability available">Available online</span>"#),
        "{results}"
    );
    assert!(results.contains(r#"<a class="opac-hit-online" href="https://example.org/book?a=1&#38;b=2" rel="noopener noreferrer">Open online</a>"#)
        || results.contains(r#"<a class="opac-hit-online" href="https://example.org/book?a=1&amp;b=2" rel="noopener noreferrer">Open online</a>"#), "{results}");
}

#[tokio::test]
async fn a_related_resource_alone_is_not_online_access() {
    use elzevir_app::description::{ElectronicLocation, LocationKind};
    let catalog = Catalog::default();
    catalog.records.lock().unwrap().insert(
        4,
        (
            1,
            InstanceView {
                electronic_locations: vec![ElectronicLocation {
                    address: "https://example.org/review".to_owned(),
                    kind: LocationKind::Related { notes: Vec::new() },
                }],
                ..view(4, "Printed")
            },
            Vec::new(),
        ),
    );
    let app = app(Arc::new(catalog), vec![hit(4, "Printed")]);
    let (_, page) = get(&app, "/record/4", false).await;
    assert!(page.contains("Related resources"));
    assert!(!page.contains("Online access"));
    assert!(page.contains("This record has no copies."));
    let (_, results) = get(&app, "/search?q=printed", false).await;
    assert!(results.contains("No copies"));
    assert!(!results.contains("opac-hit-online"));
}

/// A record that says more than the fields of the page (docs/specs/opac/
/// search-and-record.md, item 7b).
fn detailed() -> InstanceView {
    use elzevir_app::description::{TypedNote, public_details};
    use elzevir_domain::statement::{Description, Resource, Statement, Value};
    let literal = |property: &str, text: &str| Statement {
        property: property.to_owned(),
        value: Value::Literal {
            text: text.to_owned(),
            language: None,
        },
    };
    let thesis = Statement {
        property: "dissertation".to_owned(),
        value: Value::Resource(Resource {
            class: "Dissertation".to_owned(),
            label: None,
            statements: vec![literal("degree", "Doutorado"), literal("date", "2009")],
        }),
    };
    let work = Description {
        classes: Vec::new(),
        statements: vec![literal("duration", "80 min <b>"), thesis],
    };
    let instance = Description {
        classes: Vec::new(),
        statements: vec![
            literal("duration", "80 min <b>"),
            literal("custodialHistory", "Doação de Bruno."),
            literal("acquisitionTerms", "R$ 90"),
        ],
    };
    let note = |kind, text: &str| TypedNote {
        kind: Some(kind),
        text: text.to_owned(),
    };
    InstanceView {
        edition: Some("2. ed.".to_owned()),
        physical: Some("1 disco".to_owned()),
        summary: Some("O primeiro.".to_owned()),
        other_summaries: vec!["O segundo.".to_owned()],
        typed_notes: vec![
            note("participants", "Ana Exemplo, piano."),
            note("biblio", "Inclui bibliografia."),
            note("award", "Prêmio Fictício."),
        ],
        details: public_details(&[&work, &instance]),
        ..view(5, "Um disco")
    }
}

#[tokio::test]
async fn more_details_name_what_the_record_says_and_leave_out_what_is_the_staffs() {
    let catalog = Catalog::default();
    catalog
        .records
        .lock()
        .unwrap()
        .insert(5, (1, detailed(), Vec::new()));
    let app = app(Arc::new(catalog), Vec::new());
    let (_, page) = get(&app, "/record/5", false).await;
    let details = page
        .split_once(r#"<details class="more-details">"#)
        .expect(&page)
        .1
        .split_once("</details>")
        .unwrap()
        .0;
    let line = |label: &str, value: &str| {
        format!(
            "<span class=\"field-label\">{label}</span>\n    <span class=\"field-value\">{value}</span>"
        )
    };
    let mut rest = details;
    for said in [
        line("Edition", "2. ed."),
        line("Physical description", "1 disco"),
        line("Dissertation Information", "Doutorado, 2009"),
        line("Duration", "80 min &#60;b&#62;"),
        line("Cast or performers", "Ana Exemplo, piano."),
        line("Awards", "Prêmio Fictício."),
    ] {
        let after = rest.split_once(&said);
        assert!(after.is_some(), "{said}: {details}");
        rest = after.unwrap().1;
    }
    // Said by the Work and by the Instance, once on the page.
    assert_eq!(details.matches("80 min").count(), 1);
    for staff in ["Doação de Bruno", "R$ 90"] {
        assert!(!page.contains(staff), "{staff}");
    }
    // The other notes stay among the notes, and both summaries are in theirs.
    assert!(!details.contains("Inclui bibliografia."));
    assert_eq!(page.matches("Inclui bibliografia.").count(), 1);
    assert!(
        page.contains(
            r#"<span class="field-value">O primeiro.</span><span class="field-value">O segundo.</span>"#
        ),
        "{page}"
    );
}

#[tokio::test]
async fn a_record_that_says_nothing_more_has_no_more_details() {
    let catalog = Catalog::default();
    catalog
        .records
        .lock()
        .unwrap()
        .insert(6, (1, view(6, "Um livro"), Vec::new()));
    let app = app(Arc::new(catalog), Vec::new());
    let (_, page) = get(&app, "/record/6", false).await;
    assert!(!page.contains("more-details"), "{page}");
}
