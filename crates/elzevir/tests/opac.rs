// SPDX-License-Identifier: GPL-3.0-or-later
//! The OPAC over the real store and index, with the 200 records of the staff export
//! (docs/specs/opac/search-and-record.md).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

mod common;

use std::num::NonZeroUsize;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, InstanceChange, InstanceUpdate, ItemData,
    ItemNotes, ItemStatus, NewIdentifier, NewInstance, NewItem, NewRecord, RecordItems,
};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::export::{RecordFormat, export_record};
use elzevir_app::memory::{MemoryProbe, MemoryReport};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{IndexOptions, SearchIndex, SearchQuery, SearchScope, index_pending};
use elzevir_domain::catalog::IdentifierKind;
use elzevir_marc::{Limits, MarcReader};
use elzevir_search::TantivyIndex;
use elzevir_store::ElzevirStore;
use elzevir_web::{AppState, OpacPorts, StaffPorts, WebConfig, router};
use elzevir_web_templates::I18n;
use http_body_util::BodyExt;
use tower::ServiceExt;

use common::imported;

struct NoCounters;

impl MemoryProbe for NoCounters {
    fn report(&self) -> MemoryReport {
        MemoryReport {
            allocator: "system",
            counters: None,
        }
    }
}

fn options() -> IndexOptions {
    IndexOptions {
        parallelism: Parallelism::Serial,
        batch: NonZeroUsize::new(1024).unwrap(),
    }
}

fn app(store: &Arc<ElzevirStore>, index: &Arc<TantivyIndex>) -> Router {
    router(AppState::new(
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
        I18n::english().unwrap(),
        WebConfig::default(),
    ))
}

/// One request, on a runtime of its own: the store's writer is waited for synchronously,
/// which cannot happen inside a runtime, so the tests stay synchronous.
fn get(app: &Router, uri: &str) -> (StatusCode, String) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(async {
        let response = app
            .clone()
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    })
}

#[test]
fn search_then_record_then_a_new_item_shows_up() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = Arc::new(TantivyIndex::in_memory(Parallelism::Serial).unwrap());
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let app = app(&store, &index);

    let (status, results) = get(&app, "/search?q=anuario+estatistico");
    assert_eq!(status, StatusCode::OK);
    assert!(results.contains("Perfil - Anuário Estatístico"));
    assert!(results.contains("available"));
    let instance = index
        .search(
            &SearchQuery::words("anuario estatistico"),
            SearchScope::Staff,
            0,
            1,
        )
        .unwrap()
        .hits[0]
        .instance;

    let uri = format!("/record/{}", instance.0);
    let (status, record) = get(&app, &uri);
    assert_eq!(status, StatusCode::OK);
    assert!(record.contains("310.62 P94"));
    let copies = record.matches("<li class=\"item-pill signal-").count();
    assert!(copies > 0, "{record}");

    // The edge codes of a branch and a policy: AddItem carries Items as MARC does.
    let edge = store.codes().unwrap().edge;
    let code_of = |table| {
        edge.iter()
            .find(|entry| entry.table == table)
            .unwrap()
            .code
            .clone()
    };
    let branch = code_of(elzevir_app::codes::CodeTable::Branch);
    let item_type = code_of(elzevir_app::codes::CodeTable::ItemType);
    store
        .submit(WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(
            NewItem {
                instance,
                item: ItemData {
                    issue_statement: None,
                    enumeration: None,
                    chronology: None,
                    barcode: Some("OPAC-TEST-1".to_owned()),
                    inventory_number: None,
                    home_branch: branch.clone(),
                    holding_branch: branch,
                    item_type,
                    call_number: Some("310.62 P94 ex.9".to_owned()),
                    location: None,
                    collection: None,
                    price: None,
                    replacement_price: None,
                    copy_number: None,
                    status: ItemStatus {
                        lost: 1,
                        ..ItemStatus::default()
                    },
                    acquired_on: None,
                    notes: ItemNotes::default(),
                },
            },
        ))))
        .unwrap()
        .wait()
        .unwrap();
    let (_, after) = get(&app, &uri);
    assert_eq!(
        after.matches("<li class=\"item-pill signal-").count(),
        copies + 1
    );
    assert!(after.contains("310.62 P94 ex.9"));
    assert!(after.contains("Lost"));
}

/// docs/specs/opac/search-and-record.md, item 1a.
#[test]
fn an_isbn_alone_opens_the_only_record_that_has_it() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let mut records = Vec::new();
    for title in [
        "Livro inventado",
        "Volume um",
        "Volume dois",
        "Livro escondido",
    ] {
        let isbn = match title {
            "Livro inventado" => "0-8044-2957-X",
            "Livro escondido" => "978-85-359-0277-8",
            _ => "978-3-16-148410-0",
        };
        let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = store
            .submit(WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(
                numbered(title, isbn),
            ))))
            .unwrap()
            .wait()
            .unwrap()
        else {
            panic!("no record");
        };
        records.push(instance);
    }
    let hidden = store.instance(records[3]).unwrap().unwrap();
    store
        .submit(WriteCommand::Catalog(CatalogCommand::UpdateInstance(
            Box::new(InstanceUpdate {
                instance: hidden.id,
                row_version: hidden.version,
                changes: vec![InstanceChange::OpacHidden(true)],
            }),
        )))
        .unwrap()
        .wait()
        .unwrap();
    let index = Arc::new(TantivyIndex::in_memory(Parallelism::Serial).unwrap());
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let app = app(&store, &index);

    // Either form, with or without hyphens and spaces.
    for typed in [
        "080442957x",
        "0-8044-2957-X",
        "9780804429573",
        "+978+0804429573+",
    ] {
        assert_eq!(
            get(&app, &format!("/search?q={typed}")).0,
            StatusCode::SEE_OTHER,
            "{typed}"
        );
    }
    // Two volumes, a hidden record, a wrong digit, another page and the title: the list.
    for listed in [
        "q=9783161484100",
        "q=9788535902778",
        "q=9780804429574",
        "q=9780804429573&page=2",
        "q=9780804429573&sort=title",
        "q=livro+inventado",
    ] {
        assert_eq!(
            get(&app, &format!("/search?{listed}")).0,
            StatusCode::OK,
            "{listed}"
        );
    }
    assert!(
        get(&app, "/search?q=9783161484100")
            .1
            .contains("Volume dois")
    );
    assert!(!get(&app, "/search?q=9788535902778").1.contains("escondido"));
}

/// A record of one title and one ISBN.
fn numbered(title: &str, isbn: &str) -> NewRecord {
    NewRecord {
        work_title: title.to_owned(),
        work_description: elzevir_domain::statement::Description::default(),
        hub: None,
        relations: Vec::new(),
        classification: None,
        classification_scheme: None,
        summary: None,
        audience: None,
        languages: Vec::new(),
        contributions: Vec::new(),
        subjects: Vec::new(),
        items: RecordItems::default(),
        source: None,
        instance: NewInstance {
            title: title.to_owned(),
            identifiers: vec![NewIdentifier {
                kind: IdentifierKind::Isbn,
                value: isbn.to_owned(),
                qualifier: None,
            }],
            ..NewInstance::default()
        },
    }
}

#[test]
fn a_record_shows_its_other_titles() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = Arc::new(TantivyIndex::in_memory(Parallelism::Serial).unwrap());
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let app = app(&store, &index);
    let instance = index
        .search(
            &SearchQuery::words("textos perdidos"),
            SearchScope::Staff,
            0,
            1,
        )
        .unwrap()
        .hits[0]
        .instance;
    let (status, record) = get(&app, &format!("/record/{}", instance.0));
    assert_eq!(status, StatusCode::OK);
    assert!(record.contains("Other titles"));
    assert!(record.contains(r#"<span class="field-value">Textos perdidos</span>"#));
}

#[test]
fn a_record_shows_its_typed_notes() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = Arc::new(TantivyIndex::in_memory(Parallelism::Serial).unwrap());
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let app = app(&store, &index);
    // Only the index note (555) of the record says this.
    let instance = index
        .search(
            &SearchQuery::words("nao publica indice"),
            SearchScope::Staff,
            0,
            1,
        )
        .unwrap()
        .hits[0]
        .instance;
    let (status, record) = get(&app, &format!("/record/{}", instance.0));
    assert_eq!(status, StatusCode::OK);
    assert!(record.contains(r#"<span class="field-value">Não publica índice</span>"#));
}

#[test]
fn a_missing_record_is_404() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = Arc::new(TantivyIndex::in_memory(Parallelism::Serial).unwrap());
    let (status, _) = get(&app(&store, &index), "/record/999999");
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[test]
fn an_instance_hidden_from_the_opac_is_found_only_by_the_staff() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = Arc::new(TantivyIndex::in_memory(Parallelism::Serial).unwrap());
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let app = app(&store, &index);
    let instance = index
        .search(
            &SearchQuery::words("anuario estatistico"),
            SearchScope::Staff,
            0,
            1,
        )
        .unwrap()
        .hits[0]
        .instance;
    let clues = || {
        elzevir_app::discovery::clues::candidates(&*index, &*store, "anuario estatistico").unwrap()
    };
    assert!(clues().iter().any(|hit| hit.instance == instance));
    let version = store.instance(instance).unwrap().unwrap().version;
    store
        .submit(WriteCommand::Catalog(CatalogCommand::UpdateInstance(
            Box::new(InstanceUpdate {
                instance,
                row_version: version,
                changes: vec![InstanceChange::OpacHidden(true)],
            }),
        )))
        .unwrap()
        .wait()
        .unwrap();
    // The search index still says the Instance is public.
    assert!(clues().iter().all(|hit| hit.instance != instance));
    index_pending(&*store, &*store, &*index, &options()).unwrap();

    let (status, results) = get(&app, "/search?q=anuario+estatistico");
    assert_eq!(status, StatusCode::OK);
    assert!(!results.contains("Perfil - Anuário Estatístico"));
    let (status, _) = get(&app, &format!("/record/{}", instance.0));
    assert_eq!(status, StatusCode::NOT_FOUND);
    let public = index
        .search(
            &SearchQuery::words("anuario estatistico"),
            SearchScope::Public,
            0,
            10,
        )
        .unwrap();
    assert!(public.hits.iter().all(|hit| hit.instance != instance));
    let staff = index
        .search(
            &SearchQuery::words("anuario estatistico"),
            SearchScope::Staff,
            0,
            10,
        )
        .unwrap();
    assert!(staff.hits.iter().any(|hit| hit.instance == instance));

    // The export carries the mark at the edge, as Koha keeps it.
    let bytes = export_record(&*store, instance, RecordFormat::Marc21, &Limits::default())
        .unwrap()
        .unwrap();
    let mut reader = MarcReader::new(bytes.as_slice(), Limits::default());
    let record = reader.next_record().unwrap().unwrap();
    let local = record
        .fields()
        .find(|field| field.tag().to_string() == "942")
        .unwrap();
    assert!(String::from_utf8_lossy(local.raw()).contains("\x1fn1"));
}

/// docs/specs/catalog/authorities.md: a renamed agent shows in the OPAC, the search and
/// the exported MARC of every record that names it.
#[test]
fn the_home_shows_the_newest_public_instances_first() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = Arc::new(TantivyIndex::in_memory(Parallelism::Serial).unwrap());
    let app = app(&store, &index);
    let recent = store.recent_instances(12).unwrap();
    assert_eq!(recent.len(), 12);
    assert!(recent.windows(2).all(|pair| pair[0].id.0 > pair[1].id.0));
    // Every record of the export has items, so each card has a call number.
    assert!(recent.iter().all(|card| card.call_number.is_some()));
    let newest = recent[0].id;
    let (status, home) = get(&app, "/");
    assert_eq!(status, StatusCode::OK);
    assert!(home.contains(&format!("href=\"/record/{}\"", newest.0)));

    let version = store.instance(newest).unwrap().unwrap().version;
    store
        .submit(WriteCommand::Catalog(CatalogCommand::UpdateInstance(
            Box::new(InstanceUpdate {
                instance: newest,
                row_version: version,
                changes: vec![InstanceChange::OpacHidden(true)],
            }),
        )))
        .unwrap()
        .wait()
        .unwrap();
    let after = store.recent_instances(12).unwrap();
    assert_eq!(after.len(), 12);
    assert!(after.iter().all(|card| card.id != newest));
    assert_eq!(after[0].id, recent[1].id);
    let (_, home) = get(&app, "/");
    assert!(!home.contains(&format!("href=\"/record/{}\"", newest.0)));
}

#[test]
fn a_renamed_agent_changes_every_record_that_names_it() {
    use elzevir_app::authorities::AuthorityReader;
    use elzevir_app::catalog::{AgentChange, AgentUpdate, CatalogRefusal};
    use elzevir_app::commands::WriteRefusal;
    use elzevir_domain::catalog::AgentId;
    use elzevir_store::CommandFailed;

    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = Arc::new(TantivyIndex::in_memory(Parallelism::Serial).unwrap());
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let app = app(&store, &index);
    let instance = index
        .search(
            &SearchQuery::words("anuario estatistico"),
            SearchScope::Staff,
            0,
            1,
        )
        .unwrap()
        .hits[0]
        .instance;
    let agent: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT c.agent_id FROM contributions c JOIN instances i ON i.work_id = c.work_id
                 WHERE i.id = ?1 AND c.is_primary = 1",
                [instance.0],
                |row| row.get(0),
            )
        })
        .unwrap();
    let view = store.agent(AgentId(agent)).unwrap().unwrap();
    assert_eq!(view.heading, "PREFEITURA MUNICIPAL DE FOZ DO IGUACU");
    assert!(view.instances >= 1);
    let before = store.instance(instance).unwrap().unwrap().version;
    let rename = |row_version, heading: &str| {
        store
            .submit(WriteCommand::Catalog(CatalogCommand::UpdateAgent(
                Box::new(AgentUpdate {
                    agent: AgentId(agent),
                    row_version,
                    changes: vec![AgentChange::Heading(heading.to_owned())],
                    works: None,
                }),
            )))
            .unwrap()
            .wait()
    };
    rename(1, "Foz do Iguaçu (PR). Prefeitura Municipal").unwrap();
    assert_eq!(store.agent(AgentId(agent)).unwrap().unwrap().version, 2);
    assert!(store.instance(instance).unwrap().unwrap().version > before);
    // An edit read before the rename is refused, and so is the heading of another agent.
    assert!(matches!(
        rename(1, "Outro"),
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(
            CatalogRefusal::Stale { .. }
        )))
    ));
    let other: String = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT heading FROM agents WHERE kind = 2 AND id <> ?1 LIMIT 1",
                [agent],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert!(matches!(
        rename(2, &other),
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(
            CatalogRefusal::AgentHeadingTaken { .. }
        )))
    ));
    index_pending(&*store, &*store, &*index, &options()).unwrap();

    let (_, record) = get(&app, &format!("/record/{}", instance.0));
    assert!(record.contains("Foz do Iguaçu (PR). Prefeitura Municipal"));
    assert!(!record.contains("PREFEITURA MUNICIPAL DE FOZ DO IGUACU"));
    let found = index
        .search(
            &SearchQuery::words("foz iguacu prefeitura"),
            SearchScope::Staff,
            0,
            50,
        )
        .unwrap();
    assert!(found.hits.iter().any(|hit| hit.instance == instance
        && hit.main_contributor.as_deref() == Some("Foz do Iguaçu (PR). Prefeitura Municipal")));
    let bytes = export_record(&*store, instance, RecordFormat::Marc21, &Limits::default())
        .unwrap()
        .unwrap();
    let mut reader = MarcReader::new(bytes.as_slice(), Limits::default());
    let exported = reader.next_record().unwrap().unwrap();
    let main = exported
        .fields()
        .find(|field| field.tag().to_string() == "110")
        .unwrap();
    assert!(
        String::from_utf8_lossy(main.raw()).contains("Foz do Iguaçu (PR). Prefeitura Municipal")
    );
}

/// The Instance of the statistical yearbook and its Work.
fn yearbook(
    store: &ElzevirStore,
    index: &TantivyIndex,
) -> (elzevir_domain::catalog::InstanceId, i64) {
    let instance = index
        .search(
            &SearchQuery::words("anuario estatistico"),
            SearchScope::Staff,
            0,
            1,
        )
        .unwrap()
        .hits
        .first()
        .unwrap()
        .instance;
    let work = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT work_id FROM instances WHERE id = ?1",
                [instance.0],
                |row| row.get(0),
            )
        })
        .unwrap();
    (instance, work)
}

/// Links `role` to `work` through the writer.
fn link(
    store: &ElzevirStore,
    work: i64,
    role: elzevir_app::catalog::AuthorityRole,
) -> Result<WriteOutput, elzevir_store::CommandFailed<elzevir_app::commands::WriteRefusal>> {
    store
        .submit(WriteCommand::Catalog(CatalogCommand::LinkAuthority(
            Box::new(elzevir_app::catalog::WorkAuthority {
                work: elzevir_domain::catalog::WorkId(work),
                role,
            }),
        )))
        .unwrap()
        .wait()
}

#[test]
fn a_linked_authority_joins_the_work_in_its_role() {
    use elzevir_app::catalog::{AuthorityRole, CatalogRefusal};
    use elzevir_app::commands::WriteRefusal;
    use elzevir_domain::catalog::{AgentKind, SubjectKind};
    use elzevir_store::CommandFailed;

    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = Arc::new(TantivyIndex::in_memory(Parallelism::Serial).unwrap());
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let app = app(&store, &index);
    let (instance, work) = yearbook(&store, &index);
    let before = store.instance(instance).unwrap().unwrap().version;
    let link = |work, role| link(&store, work, role);
    let illustrator = || AuthorityRole::Contribution {
        kind: AgentKind::Person,
        heading: "Portinari, Candido".to_owned(),
        relator: Some("ill".to_owned()),
        identifier: None,
    };
    link(work, illustrator()).unwrap();
    link(
        work,
        AuthorityRole::Subject {
            kind: SubjectKind::Topic,
            heading: "Estatistica municipal".to_owned(),
            thesaurus: None,
            // Approved from an authority source (fontes-de-autoridade.md, item 20).
            identifier: Some("(XX-Ex)sh00000009".to_owned()),
        },
    )
    .unwrap();
    assert!(store.instance(instance).unwrap().unwrap().version > before);
    // The new contributor comes last and is not the main one.
    let (last, primary): (String, bool) = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT a.heading, c.is_primary FROM contributions c
                 JOIN agents a ON a.id = c.agent_id
                 WHERE c.work_id = ?1 ORDER BY c.position DESC LIMIT 1",
                [work],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .unwrap();
    assert_eq!((last.as_str(), primary), ("Portinari, Candido", false));
    assert!(matches!(
        link(work, illustrator()),
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(
            CatalogRefusal::AlreadyLinked(_)
        )))
    ));
    assert!(matches!(
        link(999_999, illustrator()),
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(
            CatalogRefusal::UnknownWork(_)
        )))
    ));
    index_pending(&*store, &*store, &*index, &options()).unwrap();

    let (_, record) = get(&app, &format!("/record/{}", instance.0));
    assert!(record.contains("Portinari, Candido"));
    assert!(record.contains("Estatistica municipal"));
    let bytes = export_record(&*store, instance, RecordFormat::Marc21, &Limits::default())
        .unwrap()
        .unwrap();
    let mut reader = MarcReader::new(bytes.as_slice(), Limits::default());
    let exported = reader.next_record().unwrap().unwrap();
    let field = |tag: &str, text: &str| {
        exported.fields().any(|field| {
            field.tag().to_string() == tag && String::from_utf8_lossy(field.raw()).contains(text)
        })
    };
    assert!(field("700", "Portinari, Candido"));
    assert!(field("650", "Estatistica municipal"));
    assert!(field("650", "\u{1f}0(XX-Ex)sh00000009"));
}

/// Empties the place of publication in the Instance's form; the version after it.
fn clear_place(
    store: &ElzevirStore,
    instance: elzevir_domain::catalog::InstanceId,
    row_version: i64,
) -> i64 {
    use elzevir_app::catalog::{InstanceChange, InstanceUpdate};

    store
        .submit(WriteCommand::Catalog(CatalogCommand::UpdateInstance(
            Box::new(InstanceUpdate {
                instance,
                row_version,
                changes: vec![InstanceChange::Place(None)],
            }),
        )))
        .unwrap()
        .wait()
        .unwrap();
    store.instance(instance).unwrap().unwrap().version
}

#[test]
fn a_place_of_publication_goes_to_one_instance_of_the_work() {
    use elzevir_app::catalog::{AuthorityRole, CatalogRefusal};
    use elzevir_app::commands::WriteRefusal;
    use elzevir_store::CommandFailed;

    let (_dir, store) = imported();
    let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    index_pending(&store, &store, &index, &options()).unwrap();
    let (instance, work) = yearbook(&store, &index);
    let link = |work, role| link(&store, work, role);

    let place = |instance| AuthorityRole::PublicationPlace {
        instance,
        heading: "Foz do Iguaçu, PR".to_owned(),
    };
    // What the publication says is never replaced by a link: nothing is written.
    let before = store.instance(instance).unwrap().unwrap();
    let stated = before.place.clone().unwrap();
    assert_ne!(stated, "Foz do Iguaçu, PR");
    assert!(matches!(
        link(work, place(instance)),
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(
            CatalogRefusal::PlaceAlreadyStated(text)
        ))) if text == stated
    ));
    let after = store.instance(instance).unwrap().unwrap();
    assert_eq!((after.place, after.version), (before.place, before.version));
    // Without a place, the link fills it.
    let version = clear_place(&store, instance, before.version);
    link(work, place(instance)).unwrap();
    assert!(store.instance(instance).unwrap().unwrap().version > version);
    assert!(matches!(
        link(work, place(instance)),
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(
            CatalogRefusal::AlreadyLinked(_)
        )))
    ));
    assert!(matches!(
        link(work + 1, place(instance)),
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(
            CatalogRefusal::UnknownInstance(_)
        )))
    ));
    // The OPAC page does not show the place yet; the MARC export writes it.
    let bytes = export_record(&store, instance, RecordFormat::Marc21, &Limits::default())
        .unwrap()
        .unwrap();
    let mut reader = MarcReader::new(bytes.as_slice(), Limits::default());
    let exported = reader.next_record().unwrap().unwrap();
    assert!(exported.fields().any(|field| {
        ["260", "264"].contains(&field.tag().to_string().as_str())
            && String::from_utf8_lossy(field.raw()).contains("Foz do Iguaçu, PR")
    }));
}

#[test]
fn a_renamed_subject_changes_every_record_that_has_it() {
    use elzevir_app::authorities::AuthorityReader;
    use elzevir_app::catalog::{AgentChange, CatalogRefusal, SubjectUpdate};
    use elzevir_app::commands::WriteRefusal;
    use elzevir_domain::catalog::SubjectId;
    use elzevir_store::CommandFailed;

    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = Arc::new(TantivyIndex::in_memory(Parallelism::Serial).unwrap());
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let app = app(&store, &index);
    // A topical subject without typed subdivisions, and one with them.
    let (subject, instance, heading): (i64, i64, String) = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT s.id, i.id, s.heading FROM subjects s
                 JOIN work_subjects w ON w.subject_id = s.id
                 JOIN instances i ON i.work_id = w.work_id
                 WHERE s.kind = 1 AND s.subdivisions = '' ORDER BY s.id, i.id LIMIT 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
        })
        .unwrap();
    let divided: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT id FROM subjects WHERE subdivisions <> '' LIMIT 1",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    let view = store.subject(SubjectId(subject)).unwrap().unwrap();
    assert_eq!(view.heading, heading);
    assert!(view.instances >= 1);
    let instance = elzevir_domain::catalog::InstanceId(instance);
    let before = store.instance(instance).unwrap().unwrap().version;
    let rename = |subject: i64, row_version, heading: &str| {
        store
            .submit(WriteCommand::Catalog(CatalogCommand::UpdateSubject(
                Box::new(SubjectUpdate {
                    subject: SubjectId(subject),
                    row_version,
                    changes: vec![AgentChange::Heading(heading.to_owned())],
                    works: None,
                }),
            )))
            .unwrap()
            .wait()
    };
    rename(subject, 1, "Assunto renomeado no Elzevir").unwrap();
    assert_eq!(
        store.subject(SubjectId(subject)).unwrap().unwrap().version,
        2
    );
    assert!(store.instance(instance).unwrap().unwrap().version > before);
    assert!(matches!(
        rename(subject, 1, "Outro"),
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(
            CatalogRefusal::Stale { .. }
        )))
    ));
    // A subject with typed subdivisions keeps as many parts after ` -- `.
    assert!(matches!(
        rename(divided, 1, "Sem subdivisoes"),
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(
            CatalogRefusal::SubdivisionsChanged(_)
        )))
    ));
    index_pending(&*store, &*store, &*index, &options()).unwrap();

    let (_, record) = get(&app, &format!("/record/{}", instance.0));
    assert!(record.contains("Assunto renomeado no Elzevir"));
    let bytes = export_record(&*store, instance, RecordFormat::Marc21, &Limits::default())
        .unwrap()
        .unwrap();
    let mut reader = MarcReader::new(bytes.as_slice(), Limits::default());
    let exported = reader.next_record().unwrap().unwrap();
    assert!(exported.fields().any(|field| {
        field.tag().to_string() == "650"
            && String::from_utf8_lossy(field.raw()).contains("Assunto renomeado no Elzevir")
    }));
}

#[test]
fn an_authority_lists_its_identifiers_elsewhere_once() {
    use elzevir_app::authorities::AuthorityReader;
    use elzevir_domain::catalog::{AgentId, SubjectId};

    let (_dir, store) = imported();
    let (agent, value): (i64, String) = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT c.agent_id, i.value FROM contribution_identifiers i
                 JOIN contributions c ON c.work_id = i.work_id AND c.position = i.contribution
                 ORDER BY c.agent_id LIMIT 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .unwrap();
    let view = store.agent(AgentId(agent)).unwrap().unwrap();
    assert_eq!(
        view.identifiers
            .iter()
            .filter(|link| link.value == value)
            .count(),
        1
    );
    let (subject, value): (i64, String) = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT w.subject_id, i.value FROM subject_identifiers i
                 JOIN work_subjects w ON w.work_id = i.work_id AND w.position = i.subject
                 ORDER BY w.subject_id LIMIT 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .unwrap();
    let view = store.subject(SubjectId(subject)).unwrap().unwrap();
    assert!(view.identifiers.iter().any(|link| link.value == value));
}

#[test]
fn an_lcgft_genre_shows_its_label_on_the_record() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = Arc::new(TantivyIndex::in_memory(Parallelism::Serial).unwrap());
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let app = app(&store, &index);
    // A novel: its 008/33 `f` becomes the LCGFT term by IRI, and the OPAC shows the
    // Library of Congress's label for it.
    let instance: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT i.id FROM statements s JOIN instances i ON i.work_id = s.subject_id
                 WHERE s.subject_kind = 2 AND s.parent IS NULL AND s.iri = ?1
                 ORDER BY i.id LIMIT 1",
                ["http://id.loc.gov/authorities/genreForms/gf2015026020"],
                |row| row.get(0),
            )
        })
        .unwrap();
    let (status, record) = get(&app, &format!("/record/{instance}"));
    assert_eq!(status, StatusCode::OK);
    assert!(record.contains("Novels"));
    assert!(!record.contains("gf2015026020"));
}

/// What "More details" shows is found, after the titles that say the same word; what the
/// staff alone reads, and the number of an edition, are not (docs/specs/catalog/search.md,
/// item 2a).
#[test]
fn the_search_finds_the_thesis_and_the_other_details() {
    use elzevir_app::import::{ImportOptions, import_marc_text};
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let input = concat!(
        "=LDR  00000nam a2200000 a 4500\n",
        "=245  00$aMarés e portos\n",
        "=250  \\\\$a74747. ed. comemorativissima\n",
        "=300  \\\\$a86868 p.\n",
        "=502  \\\\$bDoutoradoficticio$cUniversidade Ventaniense$d2009\n",
        "=561  1\\$aPertenceu a Zarquilonex\n",
        "\n",
        "=LDR  00000nam a2200000 a 4500\n",
        "=245  00$aA escola ventaniense\n",
    );
    let result = import_marc_text(input.as_bytes(), &*store, &ImportOptions::default()).unwrap();
    assert_eq!(result.imported, 2);
    let index = Arc::new(TantivyIndex::in_memory(Parallelism::Serial).unwrap());
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let found = |text: &str| -> Vec<String> {
        index
            .search(&SearchQuery::words(text), SearchScope::Public, 0, 10)
            .unwrap()
            .hits
            .into_iter()
            .map(|hit| hit.title)
            .collect()
    };
    assert_eq!(found("doutoradoficticio"), ["Marés e portos"]);
    assert_eq!(found("comemorativissima marés"), ["Marés e portos"]);
    assert_eq!(
        found("ventaniense"),
        ["A escola ventaniense", "Marés e portos"]
    );
    for none in ["74747", "86868", "zarquilonex"] {
        assert_eq!(found(none), Vec::<String>::new(), "{none}");
    }
}

#[test]
fn local_notes_require_explicit_visibility_for_opac_search_and_rdf() {
    use elzevir_app::import::{ImportOptions, import_marc_text};
    use elzevir_app::rdf::{IriBase, RdfFormat, export_rdf};
    let (_dir, store) = imported();
    let store = Arc::new(store);
    for (keyword, visibility) in [
        ("staffonlyword", None),
        (
            "publicnoteword",
            Some(elzevir_app::catalog::NoteVisibility::Public),
        ),
    ] {
        let input = format!(
            "=LDR  00000nam a2200000 a 4500\n=245  00$aVisibility test\n=590  \\\\$a{keyword}\n"
        );
        let options = ImportOptions {
            local_note_visibility: visibility,
            ..ImportOptions::default()
        };
        let result = import_marc_text(input.as_bytes(), &*store, &options).unwrap();
        assert_eq!(result.imported, 1);
        let id = store
            .readers()
            .read(|c| c.query_row("SELECT max(id) FROM instances", [], |r| r.get::<_, i64>(0)))
            .unwrap();
        let index = Arc::new(TantivyIndex::in_memory(Parallelism::Serial).unwrap());
        index_pending(&*store, &*store, &*index, &self::options()).unwrap();
        let app = app(&store, &index);
        let (status, html) = get(&app, &format!("/record/{id}"));
        assert_eq!(status, StatusCode::OK);
        assert_eq!(html.contains(keyword), visibility.is_some());
        let rdf = export_rdf(
            &*store,
            elzevir_domain::catalog::InstanceId(id),
            RdfFormat::Turtle,
            &IriBase::new("https://example.org"),
        )
        .unwrap()
        .unwrap();
        assert_eq!(rdf.contains(keyword), visibility.is_some());
        let hits = index
            .search(&SearchQuery::words(keyword), SearchScope::Public, 0, 10)
            .unwrap()
            .hits;
        assert_eq!(
            hits.iter().any(|h| h.instance.0 == id),
            visibility.is_some()
        );
    }
}

/// The public note of an Item shows on the record page and in the API; the staff note
/// never does (docs/specs/catalog/item-batches.md, item 19).
#[test]
fn an_items_public_note_is_public_and_its_staff_note_is_not() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = Arc::new(TantivyIndex::in_memory(Parallelism::Serial).unwrap());
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let app = app(&store, &index);
    let instance = index
        .search(
            &SearchQuery::words("anuario estatistico"),
            SearchScope::Staff,
            0,
            1,
        )
        .unwrap()
        .hits[0]
        .instance;
    let edge = store.codes().unwrap().edge;
    let code_of = |table| {
        edge.iter()
            .find(|entry| entry.table == table)
            .unwrap()
            .code
            .clone()
    };
    let item = ItemData {
        barcode: Some("OPAC-NOTE-1".to_owned()),
        notes: ItemNotes {
            public: Some("Exemplar com dedicatória".to_owned()),
            staff: Some("Conferir lombada solta".to_owned()),
            parts: None,
        },
        ..ItemData::new(
            &code_of(elzevir_app::codes::CodeTable::Branch),
            &code_of(elzevir_app::codes::CodeTable::ItemType),
        )
    };
    store
        .submit(WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(
            NewItem { instance, item },
        ))))
        .unwrap()
        .wait()
        .unwrap();

    let (status, record) = get(&app, &format!("/record/{}", instance.0));
    assert_eq!(status, StatusCode::OK);
    assert_eq!(record.matches(" has-note\"").count(), 1, "{record}");
    assert!(record.contains("<span class=\"item-pill-note\">Exemplar com dedicatória</span>"));
    assert!(!record.contains("Conferir lombada"));

    let (status, json) = get(&app, &format!("/api/v1/instances/{}", instance.0));
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json.matches("\"note\":").count(), 1, "{json}");
    assert!(json.contains("\"note\":\"Exemplar com dedicatória\""));
    assert!(!json.contains("Conferir lombada"));
}
