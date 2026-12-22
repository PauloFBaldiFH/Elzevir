// SPDX-License-Identifier: GPL-3.0-or-later
//! "You searched for X; see Y" in the OPAC (docs/specs/opac/search-and-record.md, items 26
//! to 30; evolution roadmap item `W2-31`): the store, both indexes and the page. Every name
//! is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::num::NonZeroUsize;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use elzevir_app::authority_merge::{AuthorityMerge, MergedPair};
use elzevir_app::authority_search::{IndexedSuggestions, index_authorities_until};
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, InstanceChange, InstanceUpdate, NewContribution,
    NewInstance, NewRecord, NewSubject, RecordItems,
};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::memory::{MemoryProbe, MemoryReport};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{IndexOptions, index_pending};
use elzevir_domain::catalog::{AgentId, AgentKind, InstanceId, SubjectId, SubjectKind};
use elzevir_search::{TantivyAuthorities, TantivyIndex};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use elzevir_web::{AppState, OpacPorts, StaffPorts, WebConfig, router};
use elzevir_web_templates::I18n;
use http_body_util::BodyExt;
use tower::ServiceExt;

struct NoCounters;

impl MemoryProbe for NoCounters {
    fn report(&self) -> MemoryReport {
        MemoryReport {
            allocator: "system",
            counters: None,
        }
    }
}

struct Library {
    dir: tempfile::TempDir,
    store: Arc<ElzevirStore>,
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        Self {
            dir,
            store: Arc::new(store),
        }
    }

    fn submit(&self, command: CatalogCommand) -> WriteOutput {
        self.store
            .submit(WriteCommand::Catalog(command))
            .unwrap()
            .wait()
            .unwrap()
    }

    fn add(&self, title: &str, authors: &[&str], subjects: &[&str]) -> InstanceId {
        let record = NewRecord {
            work_title: title.to_owned(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: authors
                .iter()
                .map(|heading| NewContribution {
                    kind: AgentKind::Person,
                    heading: (*heading).to_owned(),
                    role: Some("aut".to_owned()),
                    role_term: None,
                    primary: false,
                    name_parts: Vec::new(),
                    identifiers: Vec::new(),
                    authority: None,
                })
                .collect(),
            subjects: subjects
                .iter()
                .map(|heading| NewSubject {
                    kind: SubjectKind::Topic,
                    heading: (*heading).to_owned(),
                    thesaurus: Some("lcsh".to_owned()),
                    uncontrolled: false,
                    subdivisions: Vec::new(),
                    name_parts: Vec::new(),
                    identifiers: Vec::new(),
                    authority: None,
                })
                .collect(),
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: title.to_owned(),
                ..NewInstance::default()
            },
        };
        match self.submit(CatalogCommand::AddRecord(Box::new(record))) {
            WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) => instance,
            other => panic!("{other:?}"),
        }
    }

    fn row(&self, sql: &str, value: &str) -> (i64, i64) {
        self.store
            .readers()
            .read(|c| c.query_row(sql, [value], |row| Ok((row.get(0)?, row.get(1)?))))
            .unwrap()
    }

    /// An imported authority record with its `4XX` forms, as the authority import writes
    /// it, that the catalog's `heading` is then linked to.
    fn record(&self, heading: &str, forms: &[&str]) {
        let c = rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        c.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
        c.execute(
            "INSERT INTO subjects (kind, heading, identity) VALUES (1, ?1, ?1)",
            [heading],
        )
        .unwrap();
        let subject = c.last_insert_rowid();
        c.execute(
            "INSERT INTO agents (kind, heading, identity) VALUES (1, ?1, ?1)",
            [heading],
        )
        .unwrap();
        let agent = c.last_insert_rowid();
        c.execute(
            "INSERT INTO authority_nodes (origin, agency, external_id, subject_id, agent_id,
                                          projection, subject_version, agent_version)
             VALUES ('marc21', 'FICTIONAL', ?1, ?2, ?3, '{}', 1, 1)",
            rusqlite::params![heading, subject, agent],
        )
        .unwrap();
        let node = c.last_insert_rowid();
        for (position, form) in (0_i64..).zip(forms) {
            c.execute(
                "INSERT INTO authority_variants (node_id, position, kind, heading, form)
                 VALUES (?1, ?2, 1, ?3, '{}')",
                rusqlite::params![node, position, form],
            )
            .unwrap();
        }
        drop(c);
        let (from, from_version) = self.row(
            "SELECT id, row_version FROM agents WHERE heading = ?1 AND identity = ''",
            heading,
        );
        self.merge(
            MergedPair::Agents {
                from: AgentId(from),
                into: AgentId(agent),
            },
            from_version,
        );
    }

    fn merge(&self, pair: MergedPair, from_version: i64) {
        self.submit(CatalogCommand::MergeAuthorities(Box::new(AuthorityMerge {
            pair,
            from_version,
            into_version: 1,
        })));
    }

    fn hide(&self, instance: InstanceId) {
        let row_version = self.store.instance(instance).unwrap().unwrap().version;
        self.submit(CatalogCommand::UpdateInstance(Box::new(InstanceUpdate {
            instance,
            row_version,
            changes: vec![InstanceChange::OpacHidden(true)],
        })));
    }

    /// The OPAC, after both indexers caught up; without the authorities' index when
    /// `named` is false.
    fn opac(&self, named: bool) -> Opac {
        let batch = NonZeroUsize::new(64).unwrap();
        let mut index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
        index.follow_visibility(Arc::clone(&self.store) as _);
        let index = Arc::new(index);
        let options = IndexOptions {
            parallelism: Parallelism::Serial,
            batch,
        };
        index_pending(&*self.store, &*self.store, &*index, &options).unwrap();
        let state = AppState::new(
            Arc::clone(&self.store) as _,
            Arc::new(NoCounters),
            OpacPorts {
                catalog: Arc::clone(&self.store) as _,
                index: index as _,
            },
            StaffPorts {
                listing: Arc::clone(&self.store) as _,
                records: Arc::clone(&self.store) as _,
                editor: Arc::clone(&self.store) as _,
                suggestions: Arc::clone(&self.store) as _,
                items: Arc::clone(&self.store) as _,
                statements: Arc::clone(&self.store) as _,
                history: Arc::clone(&self.store) as _,
                authorities: Arc::clone(&self.store) as _,
                work_lists: Arc::clone(&self.store) as _,
            },
            I18n::english().unwrap(),
            WebConfig::default(),
        );
        if !named {
            return Opac(router(state));
        }
        let authorities = Arc::new(TantivyAuthorities::in_memory().unwrap());
        index_authorities_until(&*self.store, &*self.store, &*authorities, batch, || false)
            .unwrap();
        Opac(router(state.with_authority_lookup(Arc::new(
            IndexedSuggestions {
                index: authorities,
                rows: Arc::clone(&self.store),
            },
        ))))
    }
}

struct Opac(Router);

impl Opac {
    fn get(&self, uri: &str) -> String {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        runtime.block_on(async {
            let request = Request::get(uri).body(Body::empty()).unwrap();
            let response = self.0.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK, "{uri}");
            let bytes = response.into_body().collect().await.unwrap().to_bytes();
            String::from_utf8(bytes.to_vec()).unwrap()
        })
    }

    /// The titles found and the lines above them, as text.
    fn search(&self, query: &str) -> (Vec<String>, Vec<String>) {
        let page = self.get(&format!("/search?{query}"));
        let mut titles: Vec<String> = page
            .split("href=\"/record/")
            .skip(1)
            .filter_map(|rest| rest.split_once('>')?.1.split_once('<'))
            .map(|(title, _)| title.trim().to_owned())
            .filter(|title| !title.is_empty())
            .collect();
        titles.sort();
        titles.dedup();
        let lines = page
            .split("<p class=\"see-reference\">")
            .skip(1)
            .map(|rest| {
                let line = rest.split("</p>").next().unwrap();
                let mut text = String::new();
                let mut tag = false;
                for c in line.chars() {
                    match c {
                        '<' => tag = true,
                        '>' => tag = false,
                        c if !tag => text.push(c),
                        _ => {}
                    }
                }
                text
            })
            .collect();
        (titles, lines)
    }
}

fn plus(text: &str) -> String {
    format!("q={}", text.replace(' ', "+").replace(',', "%2C"))
}

/// An authority with two variant forms, one imported in its record and one left by a
/// merge: the three forms find the same titles, and only the variant forms show the line.
#[test]
fn every_form_finds_the_same_titles_and_a_variant_form_names_the_heading() {
    let library = Library::new();
    library.add("Contos da serra", &["Serrana, Alba, 1901-1977"], &[]);
    library.add("Cartas do rio", &["Serrana, Alba, 1901-1977"], &[]);
    library.add("Diário da lagoa", &["Peixoto, Zulmira"], &[]);
    library.add("Notas soltas", &["Lima, Teodoro"], &[]);
    library.record("Serrana, Alba, 1901-1977", &["Montanhesa, Dalva, 1901-"]);
    let sql = "SELECT id, row_version FROM agents WHERE heading = ?1";
    let (from, version) = library.row(sql, "Peixoto, Zulmira");
    let (into, into_version) = library.row(sql, "Serrana, Alba, 1901-1977");
    library.submit(CatalogCommand::MergeAuthorities(Box::new(AuthorityMerge {
        pair: MergedPair::Agents {
            from: AgentId(from),
            into: AgentId(into),
        },
        from_version: version,
        into_version,
    })));
    let opac = library.opac(true);

    let every = ["Cartas do rio", "Contos da serra", "Diário da lagoa"].map(str::to_owned);
    for heading in ["Serrana, Alba", "alba serrana", "Serrana, Alba, 1901-1977"] {
        assert_eq!(
            opac.search(&plus(heading)),
            (every.to_vec(), vec![]),
            "{heading}"
        );
    }
    for form in ["Montanhesa, Dalva", "dalva montanhesa", "Zulmira Peixoto"] {
        let (titles, lines) = opac.search(&plus(form));
        assert_eq!(titles, every, "{form}");
        assert_eq!(
            lines,
            [format!(
                "You searched for “{form}”; see Serrana, Alba, 1901-1977 (author, 3 titles)"
            )]
        );
    }
    // The link lists the heading's titles.
    let page = opac.get("/search?q=Zulmira+Peixoto");
    let line = page.split("<p class=\"see-reference\">").nth(1).unwrap();
    let href = line.split("href=\"").nth(1).unwrap();
    let href = href.split('"').next().unwrap();
    let address = href.strip_prefix("/search?").unwrap();
    assert_eq!(opac.search(address), (every.to_vec(), vec![]));

    // Part of a form, another page, and the subject field say nothing; the author field does.
    for quiet in [
        "q=Zulmira",
        "q=Zulmira+Peixoto&page=2",
        "q=Zulmira+Peixoto&in=subject",
    ] {
        assert_eq!(opac.search(quiet).1, Vec::<String>::new(), "{quiet}");
    }
    assert_eq!(opac.search("q=Zulmira+Peixoto&in=author").1.len(), 1);
    // Without the authorities' index the search answers as before.
    assert_eq!(
        library.opac(false).search("q=Zulmira+Peixoto"),
        (every.to_vec(), vec![])
    );
}

/// A form that is also another authority's heading shows two lines, the heading's own
/// first; an authority without titles, or only with hidden ones, shows none (item 28).
#[test]
fn a_shared_form_shows_both_headings_and_one_without_public_titles_none() {
    let library = Library::new();
    library.add("Contos da serra", &["Serrana, Alba"], &[]);
    library.add("Outra voz", &["Peixoto, Zulmira"], &[]);
    library.add("Caderno guardado", &["Lagoa, Iara"], &[]);
    library.record("Serrana, Alba", &["Peixoto, Zulmira"]);
    library.record("Lagoa, Iara", &["Ribeira, Nair"]);
    let hidden = library.add("Segunda parte guardada", &["Lagoa, Iara"], &[]);
    let opac = library.opac(true);
    assert_eq!(
        opac.search("q=Zulmira+Peixoto").1,
        [
            "“Zulmira Peixoto” is also a heading of its own: Peixoto, Zulmira (author, 1 title)",
            "You searched for “Zulmira Peixoto”; see Serrana, Alba (author, 1 title)",
        ]
    );
    assert_eq!(opac.search("q=Nair+Ribeira").1.len(), 1);

    let first: i64 = library
        .store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT id FROM instances WHERE title = 'Caderno guardado'",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    library.hide(InstanceId(first));
    library.hide(hidden);
    assert_eq!(
        library.opac(true).search("q=Nair+Ribeira"),
        (vec![], vec![]),
        "the notice would tell of a hidden title"
    );
}

/// A subject's variant form leads to its titles by the Subject facet, and what was typed is
/// shown as text.
#[test]
fn a_subject_form_names_the_subject_and_the_text_is_escaped() {
    let library = Library::new();
    library.add("Plantar em casa", &[], &["Hortas urbanas"]);
    library.add("Colher em casa", &[], &["Quintais produtivos"]);
    let sql = "SELECT id, row_version FROM subjects WHERE heading = ?1";
    let (from, version) = library.row(sql, "Quintais produtivos");
    let (into, _) = library.row(sql, "Hortas urbanas");
    library.merge(
        MergedPair::Subjects {
            from: SubjectId(from),
            into: SubjectId(into),
        },
        version,
    );
    let opac = library.opac(true);
    let (titles, lines) = opac.search("q=quintais+produtivos");
    assert_eq!(titles, ["Colher em casa", "Plantar em casa"]);
    assert_eq!(
        lines,
        ["You searched for “quintais produtivos”; see Hortas urbanas (subject, 2 titles)"]
    );
    let page = opac.get("/search?q=%3Cquintais%3E+produtivos");
    assert!(page.contains("see-reference"), "{page}");
    assert!(!page.contains("<quintais>"), "{page}");
}
