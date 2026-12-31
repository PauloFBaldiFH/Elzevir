// SPDX-License-Identifier: GPL-3.0-or-later
//! The authorities of a harvest against the database and through the import they enter by
//! (docs/specs/catalog/oai-harvesting.md, section 5).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::harvest_sources::{
    HarvestEnd, HarvestSourceCommand, HarvestSourceFields, HarvestSourceId, HarvestSources, Holds,
    SeenRecord, seen,
};
use elzevir_app::import::authority::{Command, Plan, digest, document};
use elzevir_app::import::harvest::{
    Content, Every, HarvestRequest, Harvested, LeftOut, Page, PageError, Repository, Sent,
    authorities, harvest,
};
use elzevir_app::staff::StaffId;
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{AuthoritiesKept, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;

const CHIEF: StaffId = StaffId(1);
const HOST: &str = "nomes.example";

struct One(Vec<Sent>);

impl Repository for One {
    fn page(&self, _: &HarvestRequest, _: Option<&str>) -> Result<Page, PageError> {
        Ok(Page {
            records: self.0.clone(),
            token: None,
        })
    }
}

/// A person of that number and name, that leads to `leads`.
fn person(number: &str, name: &str, leads: Option<&str>) -> Sent {
    let control = |tag: [u8; 3], value: &str| Field::Control {
        tag: Tag::new(tag),
        value: value.as_bytes().to_vec(),
    };
    let data = |tag: [u8; 3], subfields: Vec<(u8, String)>| Field::Data {
        tag: Tag::new(tag),
        indicators: *b"1 ",
        subfields: subfields
            .into_iter()
            .map(|(code, value)| Subfield {
                code,
                value: value.into_bytes(),
            })
            .collect(),
    };
    let mut fields = vec![
        control(*b"001", number),
        data(*b"100", vec![(b'a', name.to_owned())]),
    ];
    if let Some(target) = leads {
        let target = format!("({HOST}){target}");
        fields.push(data(
            *b"500",
            vec![(b'a', "Outra".to_owned()), (b'0', target)],
        ));
    }
    Sent {
        identifier: Some(format!("oai:nomes:{number}")),
        deleted: false,
        content: Content::Marc(Record {
            leader: *b"00000nz  a2200000n  4500",
            fields,
        }),
    }
}

fn at() -> Timestamp {
    "2026-12-20T10:00:00Z".parse().unwrap()
}

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    source: HarvestSourceId,
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        rusqlite::Connection::open(path)
            .unwrap()
            .execute_batch(
                "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'chefe', 'x');
                 INSERT INTO staff_permissions
                 VALUES (1, 'staff_interface'), (1, 'cataloguing'), (1, 'catalog_servers');",
            )
            .unwrap();
        let fields = HarvestSourceFields {
            name: "Nomes".to_owned(),
            address: format!("https://{HOST}/oai"),
            holds: Holds::Authorities,
            format: "marcxml".to_owned(),
            set: None,
            own_network: false,
            paused: false,
            daily: true,
            report_to: None,
        };
        let source = store
            .change_harvest(Some(CHIEF), HarvestSourceCommand::Add(fields))
            .unwrap();
        Self { dir, store, source }
    }

    /// The harvest of the day that brings `records`: what came of them, and the files.
    fn day(&self, records: Vec<Sent>) -> (Harvested, Vec<String>) {
        let server = |command| self.store.change_harvest(None, command).unwrap();
        server(HarvestSourceCommand::Daily {
            source: self.source,
            from: None,
            at: at(),
        });
        let run = self.store.open_harvest().unwrap().unwrap();
        assert_eq!(run.holds, Holds::Authorities);
        let kept = self.store.harvest_sources().unwrap().remove(0);
        let request = kept.fields.request(None).unwrap();
        let mut harvested = harvest(&One(records), &request, &mut Every(|| ())).unwrap();
        let files = authorities::sort(HOST, &mut harvested, &self.store).unwrap();
        for records in seen(&mut harvested) {
            server(HarvestSourceCommand::Seen {
                run: run.id,
                records,
                at: at(),
            });
        }
        let batch = (!files.is_empty()).then(|| "lote".to_owned());
        let digests = files.iter().map(|file| digest(file.as_bytes())).collect();
        server(HarvestSourceCommand::End {
            end: HarvestEnd {
                files: digests,
                ..HarvestEnd::done(run.id, harvested.clone(), batch)
            },
            at: at(),
        });
        (harvested, files)
    }

    /// Reviews and confirms a file, as the page of the batch does.
    fn confirm(&self, file: &str) {
        let sha = digest(file.as_bytes());
        let plan = format!(r#"{{"version":1,"source_sha256":"{sha}","reader":"marcxml"}}"#);
        let plan = Plan::parse(plan.as_bytes()).unwrap();
        let document = document(file.as_bytes().to_vec(), plan).unwrap();
        let review = self
            .store
            .readers()
            .review_authorities(CHIEF.0, HOST, &document)
            .unwrap();
        let command = Command {
            origin: HOST.to_owned(),
            document,
            stamp: review.stamp,
        };
        let done = self
            .store
            .submit_as(CHIEF.0, WriteCommand::ImportAuthorities(Box::new(command)))
            .unwrap()
            .wait()
            .unwrap();
        assert!(matches!(done, WriteOutput::AuthoritiesImported(_)));
    }

    /// The authorities to look at: the heading here and the one there.
    fn to_look(&self) -> Vec<(String, Option<String>)> {
        let (rows, total) = self.store.authorities_there(self.source, HOST).unwrap();
        assert_eq!(rows.len(), total);
        assert!(rows.iter().all(|row| row.agent && row.works == 0));
        rows.into_iter()
            .map(|row| (row.heading, row.there))
            .collect()
    }

    fn keep(&self, number: &str) {
        let keep = HarvestSourceCommand::Keep {
            source: self.source,
            name: "Nomes".to_owned(),
            identifier: format!("oai:nomes:{number}"),
        };
        self.store.change_harvest(Some(CHIEF), keep).unwrap();
    }

    fn waiting(&self) -> usize {
        self.store.daily_results(CHIEF).unwrap().authorities.len()
    }
}

/// Items 18c and 18e, with a file that enters through the import of authorities.
#[test]
fn a_new_authority_enters_once_and_a_changed_one_waits_for_a_person() {
    let library = Library::new();
    let first = || {
        vec![
            person("1", "Lima, Ana", Some("2")),
            person("2", "Souza, Rui", Some("1")),
            person("3", "Sem par", Some("8")),
        ]
    };
    let (harvested, files) = library.day(first());
    assert_eq!((harvested.brought, files.len()), (2, 1));
    assert_eq!(
        harvested.left_out,
        [("oai:nomes:3".to_owned(), LeftOut::Unresolved)]
    );
    assert_eq!(library.waiting(), 1);
    library.confirm(files.first().unwrap());
    assert_eq!(library.waiting(), 0);

    let (harvested, files) = library.day(first());
    assert_eq!((harvested.unchanged, files.len()), (2, 0));
    assert!(library.to_look().is_empty());

    // An edit made here is of the library: what the repository says is still the same.
    rusqlite::Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "UPDATE agents SET row_version = row_version + 1;
             UPDATE subjects SET row_version = row_version + 1;",
        )
        .unwrap();
    let (harvested, _) = library.day(first());
    assert_eq!(harvested.unchanged, 2);

    let change = |name: &str| library.day(vec![person("1", name, Some("2"))]).0;
    let look = |there: &str| vec![("Lima, Ana".to_owned(), Some(there.to_owned()))];
    assert_eq!(change("Lima, Ana Maria").changed.len(), 1);
    assert_eq!(library.to_look(), look("Lima, Ana Maria"));
    library.keep("1");
    // The same change again is not another word; a further one is.
    change("Lima, Ana Maria");
    assert!(library.to_look().is_empty());
    change("Lima, Ana M.");
    assert_eq!(library.to_look(), look("Lima, Ana M."));

    let gone = Sent {
        deleted: true,
        ..person("2", "", None)
    };
    library.day(vec![person("1", "Lima, Ana", Some("2")), gone]);
    assert_eq!(library.to_look(), [("Souza, Rui".to_owned(), None)]);
}

/// The command line tells the authorities apart as the server does, and works before the
/// institution has a database.
#[test]
fn the_command_line_reads_what_is_kept() {
    let library = Library::new();
    let ana = || vec![person("1", "Lima, Ana", None)];
    let (_, files) = library.day(ana());
    library.confirm(files.first().unwrap());

    let asked = |database: &str| {
        let kept = AuthoritiesKept::open(&library.dir.path().join(database)).unwrap();
        let request = HarvestRequest::new(&format!("https://{HOST}/oai"), "marcxml", None, None);
        let mut harvested = harvest(&One(ana()), &request.unwrap(), &mut Every(|| ())).unwrap();
        let files = authorities::sort(HOST, &mut harvested, &kept).unwrap();
        (harvested.brought, harvested.unchanged, files.len())
    };
    assert_eq!(asked("elzevir.db"), (0, 1, 0));
    assert_eq!(asked("none.db"), (1, 0, 1));
    assert!(!library.dir.path().join("none.db").exists());
}

/// The steps of the schema that brought the repositories may run again: the repository
/// stays as it is, of authorities and harvested every day.
#[test]
fn the_steps_of_the_schema_run_again() {
    let library = Library::new();
    library.day(vec![person("1", "Lima, Ana", None)]);
    let kept = |store: &ElzevirStore| {
        (
            store.harvest_sources().unwrap(),
            store.harvest_runs(library.source).unwrap(),
        )
    };
    let before = kept(&library.store);
    let path = library.dir.path().join("elzevir.db");
    library.store.shutdown().unwrap();
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("PRAGMA user_version = 493;")
        .unwrap();
    let again = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    assert_eq!(kept(&again), before);
}

/// The steps the server records carry headings, which the audit does not keep.
#[test]
fn the_audit_keeps_no_heading_of_a_change() {
    let library = Library::new();
    let (_, files) = library.day(vec![person("1", "Lima, Ana", None)]);
    library.confirm(files.first().unwrap());
    let (mut harvested, _) = library.day(vec![person("1", "Lima, Ana Maria", None)]);
    assert!(matches!(
        seen(&mut harvested).concat().as_slice(),
        [SeenRecord::Changed(_)]
    ));
    let told: i64 = rusqlite::Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT count(*) FROM audit_log WHERE command LIKE '%Ana%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(told, 0);
}
