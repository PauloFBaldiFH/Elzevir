// SPDX-License-Identifier: GPL-3.0-or-later
//! The sets of the OAI-PMH repository over the real store and index
//! (docs/specs/opac/oai-pmh.md, items 11 to 11h): what the public finds is in them, what
//! leaves is told as deleted, and the protocol's rules hold all along.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration test: helper functions fail the test on error"
)]

#[path = "common/bin.rs"]
#[expect(dead_code, reason = "nothing comes back in these tests")]
mod bin;
mod common;
mod oai_client;
mod oai_validator;

use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use elzevir_app::catalog::{CatalogCommand, CatalogReader, InstanceChange, InstanceUpdate};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::oai::{
    OaiSet, OaiSetCommand, OaiSetFields, OaiSetId, OaiSetRefresh, OaiSetStore, OaiUnavailable,
};
use elzevir_app::opac_rules::{ItemRule, OpacRulesCommand, OpacRulesStore};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{
    Facet, IndexOptions, SearchIndex, SearchQuery, SearchScope, index_pending,
};
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_search::TantivyIndex;
use elzevir_store::ElzevirStore;
use elzevir_web::{OaiRepository, router};

use common::imported;
use oai_client::{Events, app, empty_index, encode, get, send, settings, state, token};
use oai_validator::{Header, Validator};

/// A library with the 200 records indexed, and its `/oai`.
struct Library {
    dir: tempfile::TempDir,
    store: Arc<ElzevirStore>,
    index: Arc<TantivyIndex>,
    app: Router,
    events: Events,
}

impl Library {
    fn new(max_count: usize) -> Self {
        let (dir, store) = imported();
        let store = Arc::new(store);
        let index = empty_index();
        let (app, events) = app(&store, Arc::clone(&index), max_count);
        let library = Self {
            dir,
            store,
            index,
            app,
            events,
        };
        library.index();
        library
    }

    fn index(&self) {
        let options = IndexOptions {
            parallelism: Parallelism::Serial,
            batch: NonZeroUsize::new(1024).unwrap(),
        };
        index_pending(&*self.store, &*self.store, &*self.index, &options).unwrap();
    }

    fn submit(&self, command: WriteCommand) -> WriteOutput {
        self.store.submit(command).unwrap().wait().unwrap()
    }

    fn add(&self, spec: &str, search: &str) -> OaiSetId {
        let added = self.submit(WriteCommand::OaiSets(OaiSetCommand::Add(fields(
            spec, search,
        ))));
        let WriteOutput::OaiSets(set) = added else {
            panic!("no set: {added:?}");
        };
        set
    }

    fn delete(&self, set: OaiSetId) {
        let row_version = self.version(set);
        self.submit(WriteCommand::OaiSets(OaiSetCommand::Delete {
            set,
            row_version,
            name: "gone".to_owned(),
        }));
    }

    fn version(&self, set: OaiSetId) -> i64 {
        let sets = self.store.sets().unwrap();
        sets.iter().find(|one| one.id == set).unwrap().row_version
    }

    /// What `search` finds for the public, as the OPAC would list it.
    fn found(&self, facet: Facet, value: &str) -> Vec<i64> {
        let filters = [elzevir_app::search::Filter {
            facet,
            value: value.to_owned(),
        }];
        let query = SearchQuery {
            filters: &filters,
            ..SearchQuery::words("")
        };
        let mut found: Vec<i64> = self
            .index
            .matching(&query, SearchScope::Public)
            .unwrap()
            .iter()
            .map(|instance| instance.0)
            .collect();
        found.sort_unstable();
        found
    }

    /// The commonest value of `facet` that not every record has.
    fn value(&self, facet: Facet) -> String {
        let counts = self
            .index
            .facets(&SearchQuery::words(""), SearchScope::Public)
            .unwrap();
        let (_, values) = counts.facets.iter().find(|(of, _)| *of == facet).unwrap();
        values
            .iter()
            .find(|value| (2..200).contains(&self.found(facet, &value.value).len()))
            .unwrap()
            .value
            .clone()
    }

    fn harvester(&self) -> Validator {
        let app = self.app.clone();
        Validator::new(move |arguments| get(&app, arguments))
    }

    /// The headers of the set `spec`.
    fn set(&self, spec: &str) -> Vec<Header> {
        self.harvester().headers("oai_dc", &[("set", spec)])
    }

    fn change(&self, instance: InstanceId, change: InstanceChange) {
        let row_version = self.store.instance(instance).unwrap().unwrap().version;
        self.submit(WriteCommand::Catalog(CatalogCommand::UpdateInstance(
            Box::new(InstanceUpdate {
                instance,
                row_version,
                changes: vec![change],
            }),
        )));
    }

    /// Dates everything a harvester already has in the past.
    fn harvested_long_ago(&self) {
        let connection = rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        connection
            .execute_batch(
                "UPDATE instance_datestamps SET changed_at = '2020-01-02T03:04:05Z';
                 UPDATE oai_set_records SET changed_at = '2020-01-02T03:04:05Z';",
            )
            .unwrap();
    }
}

fn fields(spec: &str, search: &str) -> OaiSetFields {
    OaiSetFields {
        spec: spec.to_owned(),
        name: format!("Set {spec}"),
        description: "What it holds & why.\n\nWhom to ask.".to_owned(),
        search: search.to_owned(),
    }
}

/// `f=facet:value`, as an address carries it.
fn filter(facet: Facet, value: &str) -> String {
    format!("f={}", encode(&format!("{}:{value}", facet.name())))
}

fn numbers(headers: &[Header], deleted: bool) -> Vec<i64> {
    headers
        .iter()
        .filter(|header| header.deleted == deleted)
        .map(|header| {
            header
                .identifier
                .rsplit(':')
                .next()
                .unwrap()
                .parse()
                .unwrap()
        })
        .collect()
}

#[test]
fn the_repository_follows_the_protocol_without_sets_and_with_them() {
    let library = Library::new(60);
    library.harvester().validate();

    let branch = library.value(Facet::Branch);
    let content = library.value(Facet::Content);
    library.add("place:one", &filter(Facet::Branch, &branch));
    library.add("content", &filter(Facet::Content, &content));
    library.add("nothing", "q=nobodywrotethisword");
    // One record hidden, one deleted and one merged, each seen first in its sets.
    let _seen = library.set("content");
    let hidden = InstanceId(library.found(Facet::Content, &content)[0]);
    library.change(hidden, InstanceChange::OpacHidden(true));
    bin::delete_one(&library.store);
    let shown = library.found(Facet::Content, &content);
    bin::merge(&library.store, InstanceId(shown[2]), InstanceId(shown[3]));
    library.index();
    library.harvester().validate();
    assert_eq!(
        library.harvester().sets().into_iter().collect::<Vec<_>>(),
        ["content", "nothing", "place:one"]
    );

    // A form asks as an address does.
    let form = Request::post("/oai")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Body::from("verb=ListSets"))
        .unwrap();
    let (_, _, posted) = send(&library.app, form);
    let sets = |xml: &str| xml.split("<ListSets>").nth(1).unwrap().to_owned();
    assert_eq!(
        sets(&posted),
        sets(&get(&library.app, &[("verb", "ListSets")]))
    );
    assert!(posted.contains("<dc:description>What it holds &amp; why.</dc:description>"));
    let events = library.events.lock().unwrap();
    assert!(events.iter().all(|event| event.sets_unread.is_none()));
}

/// Each source of the plan is a search of the OPAC (item 11b), and `set=a` has the sets
/// below `a` too (item 11c).
#[test]
fn a_set_holds_what_the_public_finds() {
    let library = Library::new(500);
    let branch = library.value(Facet::Branch);
    let content = library.value(Facet::Content);
    library.add("by:branch", &filter(Facet::Branch, &branch));
    library.add("by:content", &filter(Facet::Content, &content));
    library.add("words", "q=historia&sort=newest");
    let in_branch = library.found(Facet::Branch, &branch);
    let in_content = library.found(Facet::Content, &content);
    assert_eq!(numbers(&library.set("by:branch"), false), in_branch);
    assert_eq!(numbers(&library.set("by:content"), false), in_content);
    let mut either = [in_branch, in_content].concat();
    either.sort_unstable();
    either.dedup();
    assert_eq!(numbers(&library.set("by"), false), either);
    assert!(!library.set("words").is_empty());
}

/// The criterion of the task: a record hidden by rule is in no set, and one that leaves a
/// set is told as deleted from it, though it stays in the repository.
#[test]
fn what_leaves_a_set_is_told_as_deleted_from_it() {
    let library = Library::new(500);
    let branch = library.value(Facet::Branch);
    library.add("word", "q=nobodywrotethisword");
    library.add("branch", &filter(Facet::Branch, &branch));
    let title = |text: &str| InstanceChange::Title(text.to_owned());
    let moving = InstanceId(1);
    library.change(moving, title("nobodywrotethisword"));
    library.index();
    assert_eq!(numbers(&library.set("word"), false), [1]);
    library.harvested_long_ago();

    // It leaves a set: deleted there since now, and changed in the whole repository.
    library.change(moving, title("Another title"));
    library.index();
    let since = |more: &[(&str, &str)]| {
        let mut arguments = vec![("from", "2020-01-03")];
        arguments.extend(more);
        library.harvester().headers("oai_dc", &arguments)
    };
    let left = since(&[("set", "word")]);
    assert_eq!((numbers(&left, true), left[0].sets.len()), (vec![1], 1));
    let everywhere = since(&[]);
    assert_eq!(numbers(&everywhere, false), [1]);
    assert!(!everywhere[0].sets.contains(&"word".to_owned()));

    // It comes back.
    library.change(moving, title("nobodywrotethisword"));
    library.index();
    assert_eq!(numbers(&library.set("word"), false), [1]);

    // A rule hides every copy of the branch: its records with no other copy leave, before
    // the index knows it and after.
    let shown = library.found(Facet::Branch, &branch);
    assert_eq!(numbers(&library.set("branch"), false), shown);
    let rules = library.store.opac_rules().unwrap();
    let home = BranchId(branch.parse().unwrap());
    library.submit(WriteCommand::OpacRules(OpacRulesCommand::Save {
        rules: vec![ItemRule::HomeBranch(home), ItemRule::HoldingBranch(home)],
        hide_emptied_records: None,
        exempt_categories: Vec::new(),
        row_version: rules.row_version,
    }));
    let hidden: Vec<i64> = {
        let all = library.harvester().headers("oai_dc", &[]);
        assert!(all.iter().all(|one| !one.deleted || one.sets.is_empty()));
        numbers(&all, true)
    };
    assert!(!hidden.is_empty());
    for _ in 0..2 {
        let set = library.set("branch");
        assert!(
            hidden.iter().all(|id| !numbers(&set, false).contains(id)),
            "{set:?}"
        );
        assert!(hidden.iter().any(|id| numbers(&set, true).contains(id)));
        library.index();
    }
    library.harvester().validate();
}

/// A set deleted during a harvest makes its token invalid; the last one deleted leaves a
/// repository without sets, whose records are told as changed (item 11g).
#[test]
fn a_set_deleted_during_a_harvest_ends_it() {
    let library = Library::new(1);
    let content = library.value(Facet::Content);
    let set = library.add("content", &filter(Facet::Content, &content));
    let list = [
        ("verb", "ListRecords"),
        ("metadataPrefix", "oai_dc"),
        ("set", "content"),
    ];
    let next = token(&get(&library.app, &list)).unwrap();
    assert!(!next.is_empty());
    let resumed = [list[0], ("resumptionToken", next.as_str())];
    assert!(get(&library.app, &resumed).contains("<setSpec>content</setSpec>"));
    library.harvested_long_ago();
    library.delete(set);
    let harvester = library.harvester();
    assert_eq!(harvester.errors(&resumed), ["badResumptionToken"]);
    assert_eq!(harvester.errors(&list), ["noSetHierarchy"]);
    let changed = harvester.headers("oai_dc", &[("from", "2020-01-03")]);
    assert_eq!(
        numbers(&changed, false),
        library.found(Facet::Content, &content)
    );
}

/// A search the OPAC would read only in part leaves the set as it was: it never holds more
/// than the library chose (item 11b).
#[test]
fn a_search_not_wholly_understood_puts_nothing_in_the_set() {
    let library = Library::new(500);
    for (at, search) in [
        "f=no_such_facet:1",
        "f=item_status:lost",
        "f=digital_collection:0000000000000000000000000000002a",
        "escopo=repositorios&q=historia",
        "in=barcode&q=historia",
        "q=historia&year_from=soon",
        "sort=newest",
        "nothing",
    ]
    .iter()
    .enumerate()
    {
        let spec = format!("s{at}");
        library.add(&spec, search);
        let asked = [
            ("verb", "ListIdentifiers"),
            ("metadataPrefix", "oai_dc"),
            ("set", spec.as_str()),
        ];
        let errors = library.harvester().errors(&asked);
        assert_eq!(errors, ["noRecordsMatch"], "{search}");
    }
}

/// Sets that cannot be read again stop no harvest: the answer is given and the log told
/// (item 11e).
#[test]
fn a_harvest_goes_on_when_the_sets_cannot_be_read_again() {
    struct Failing;
    impl OaiSetStore for Failing {
        fn sets(&self) -> Result<Vec<OaiSet>, OaiUnavailable> {
            Err(OaiUnavailable("no sets today".to_owned()))
        }
        fn records_of(&self, _: OaiSetId) -> Result<BTreeSet<InstanceId>, OaiUnavailable> {
            Ok(BTreeSet::new())
        }
        fn read_up_to(&self) -> Result<i64, OaiUnavailable> {
            Ok(0)
        }
        fn refresh(&self, _: OaiSetRefresh) -> Result<(), OaiUnavailable> {
            Ok(())
        }
    }
    let library = Library::new(500);
    let log = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&log);
    let repository = OaiRepository {
        catalog: Arc::clone(&library.store) as _,
        sets: Arc::new(Failing),
        reader: Arc::default(),
        settings: Arc::new(settings(500)),
        log: Arc::new(move |event| sink.lock().unwrap().push(event.sets_unread)),
    };
    let state = state(&library.store, Arc::clone(&library.index)).with_oai(repository);
    let harvester = {
        let app = router(state);
        Validator::new(move |arguments| get(&app, arguments))
    };
    assert_eq!(harvester.headers("oai_dc", &[]).len(), 200);
    let problem = log.lock().unwrap().remove(0).unwrap();
    assert!(problem.contains("no sets today"), "{problem}");
}
