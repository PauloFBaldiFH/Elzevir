// SPDX-License-Identifier: GPL-3.0-or-later
//! The acceptance proof of W3-13: a term marked "search only" finds the Work and shows
//! nowhere as a heading, on the 200 imported records
//! (docs/specs/catalog/authorities.md, items 56 to 64).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

mod common;

use std::num::NonZeroUsize;

use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_export::{
    AuthorityExportOptions, AuthorityFormat, AuthoritySelection, DEFAULT_AGENCY, export_authorities,
};
use elzevir_app::catalog::{AgentChange, AgentUpdate, SubjectUpdate};
use elzevir_app::editing::{CatalogEditor, Edit};
use elzevir_app::export::{RecordFormat, export_record};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::rdf::{IriBase, RdfFormat, export_rdf};
use elzevir_app::search::{IndexOptions, SearchIndex, SearchQuery, SearchScope, index_pending};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{AgentId, InstanceId, SubjectId};
use elzevir_marc::Limits;
use elzevir_search::TantivyIndex;
use elzevir_store::ElzevirStore;

use common::imported;

/// Words no record of the sample has.
const AUTHOR_TERM: &str = "Zebrulino";
const SUBJECT_TERM: &str = "Xilofagia";

/// An Instance the OPAC shows, its main agent and one of its topics.
fn record(store: &ElzevirStore) -> (InstanceId, AgentId, SubjectId) {
    store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT i.id, k.agent_id, s.id FROM instances i
                 JOIN contributions k ON k.work_id = i.work_id AND k.is_primary = 1
                 JOIN work_subjects ws ON ws.work_id = i.work_id
                 JOIN subjects s ON s.id = ws.subject_id AND s.kind = 1
                 WHERE i.opac_hidden = 0 ORDER BY i.id LIMIT 1",
                [],
                |row| {
                    Ok((
                        InstanceId(row.get(0)?),
                        AgentId(row.get(1)?),
                        SubjectId(row.get(2)?),
                    ))
                },
            )
        })
        .unwrap()
}

/// All that leaves the library about the record and its authorities.
fn exports(store: &ElzevirStore, instance: InstanceId) -> String {
    let marc = export_record(store, instance, RecordFormat::MarcXml, &Limits::default())
        .unwrap()
        .unwrap();
    let rdf = export_rdf(
        store,
        instance,
        RdfFormat::Turtle,
        &IriBase::new("https://library.example/"),
    )
    .unwrap()
    .unwrap();
    let mut authorities = Vec::new();
    let formats = [
        AuthorityFormat::MarcXml,
        AuthorityFormat::Rdf {
            syntax: RdfFormat::Turtle,
            base: IriBase::new("https://library.example/"),
        },
    ];
    for format in formats {
        export_authorities(
            store,
            &mut authorities,
            &AuthorityExportOptions {
                selection: AuthoritySelection {
                    kinds: Vec::new(),
                    agency: DEFAULT_AGENCY.into(),
                },
                only: None,
                format,
                today: jiff::civil::date(2026, 12, 21),
                batch: NonZeroUsize::new(1024).unwrap(),
            },
        )
        .unwrap();
    }
    [
        String::from_utf8_lossy(&marc).into_owned(),
        rdf,
        String::from_utf8_lossy(&authorities).into_owned(),
    ]
    .concat()
}

fn index(store: &ElzevirStore, index: &TantivyIndex) {
    let options = IndexOptions {
        parallelism: Parallelism::Serial,
        batch: NonZeroUsize::new(1024).unwrap(),
    };
    index_pending(store, store, index, &options).unwrap();
}

fn found(index: &TantivyIndex, words: &str, scope: SearchScope) -> Vec<InstanceId> {
    index
        .search(&SearchQuery::words(words), scope, 0, 200)
        .unwrap()
        .hits
        .into_iter()
        .map(|hit| hit.instance)
        .collect()
}

#[test]
fn a_search_only_term_finds_the_work_and_is_no_heading() {
    let (_dir, store) = imported();
    let (instance, agent, subject) = record(&store);
    let tantivy = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    index(&store, &tantivy);
    for term in [AUTHOR_TERM, SUBJECT_TERM] {
        assert!(found(&tantivy, term, SearchScope::Staff).is_empty());
    }

    let agent_version = store.agent(agent).unwrap().unwrap().version;
    store
        .apply(
            StaffId(7),
            Edit::Agent(Box::new(AgentUpdate {
                agent,
                row_version: agent_version,
                changes: vec![AgentChange::SearchTerms(vec![AUTHOR_TERM.to_owned()])],
                works: None,
            })),
        )
        .unwrap();
    let subject_version = store.subject(subject).unwrap().unwrap().version;
    store
        .apply(
            StaffId(7),
            Edit::Subject(Box::new(SubjectUpdate {
                subject,
                row_version: subject_version,
                changes: vec![AgentChange::SearchTerms(vec![SUBJECT_TERM.to_owned()])],
                works: None,
            })),
        )
        .unwrap();
    index(&store, &tantivy);

    // The desk and the OPAC find the Work by either term, written with or without case.
    for scope in [SearchScope::Staff, SearchScope::Public] {
        for term in [AUTHOR_TERM, SUBJECT_TERM, "zebrulino", "XILOFAGIA"] {
            assert!(
                found(&tantivy, term, scope).contains(&instance),
                "{term} in {scope:?}"
            );
        }
    }
    // Neither is a value of a facet, nor in what is exported.
    let facets = tantivy
        .facets(&SearchQuery::words(AUTHOR_TERM), SearchScope::Staff)
        .unwrap();
    let shown = format!("{facets:?}");
    assert!(shown.contains(&store.agent(agent).unwrap().unwrap().heading));
    let out = exports(&store, instance);
    for term in [AUTHOR_TERM, SUBJECT_TERM] {
        assert!(!shown.contains(term));
        assert!(!out.contains(term), "{term} was exported");
    }
}
