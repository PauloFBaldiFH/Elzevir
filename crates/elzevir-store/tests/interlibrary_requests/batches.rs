// SPDX-License-Identifier: GPL-3.0-or-later
//! Batches of requests (docs/specs/circulation/interlibrary-loan.md, section 13).

use elzevir_app::interlibrary::batches::{
    BatchCommand, BatchDetails, BatchError, BatchId, BatchRefusal, Batches as _, Filling, MAX_WORKS,
};
use elzevir_domain::interlibrary_limits::{LimitOf, LimitReached, LimitSpan};

use super::*;

fn batch(name: &str, branch: BranchId) -> BatchDetails {
    BatchDetails {
        name: name.to_owned(),
        branch,
        note: String::new(),
    }
}

fn work(title: &str) -> WorkAsked {
    WorkAsked {
        title: title.to_owned(),
        ..WorkAsked::default()
    }
}

impl Library {
    fn batch(&self, command: BatchCommand) -> Result<BatchId, BatchRefusal> {
        match self.store.change_batch(self.desk, command) {
            Ok(done) => Ok(done),
            Err(BatchError::Refused(refusal)) => Err(refusal),
            Err(failed) => panic!("the store failed: {failed:?}"),
        }
    }

    fn add(&self, name: &str) -> Result<BatchId, BatchRefusal> {
        self.batch(BatchCommand::Add(batch(name, self.central)))
    }

    fn rename(&self, batch: BatchId, name: &str) -> Result<BatchId, BatchRefusal> {
        let kept = self.store.batch(self.desk, batch).unwrap().unwrap();
        self.batch(BatchCommand::Change {
            batch,
            row_version: kept.row_version,
            details: BatchDetails {
                name: name.to_owned(),
                ..kept.details
            },
        })
    }

    fn delete(&self, batch: BatchId) -> Result<BatchId, BatchRefusal> {
        let kept = self.store.batch(self.desk, batch).unwrap().unwrap();
        self.batch(BatchCommand::Delete {
            batch,
            row_version: kept.row_version,
        })
    }

    fn fill(&self, batch: BatchId, asker: Asker, titles: &[&str]) -> Result<BatchId, BatchRefusal> {
        self.batch(BatchCommand::Fill {
            batch,
            filling: Filling {
                asker,
                kind: RequestKind::Loan,
                works: titles.iter().map(|title| work(title)).collect(),
                needed_by: Some(date(2027, 1, 31)),
                on: TODAY,
                past_limit: false,
                terms: None,
            },
        })
    }

    fn put(&self, request: RequestId, batch: Option<BatchId>) -> Result<RequestId, RequestRefusal> {
        self.send(RequestCommand::Place {
            request,
            row_version: self.read(request).row_version,
            batch,
        })
    }

    /// Those of the batch, in the queue.
    fn of(&self, batch: BatchId, next: Option<Next>) -> Queue {
        let query = QueueQuery {
            asked_by: self.desk,
            next,
            words: String::new(),
            branch: None,
            batch: Some(batch),
            news: false,
            offset: 0,
        };
        self.store.queue(&query).unwrap()
    }
}

/// A name of the recording: between brackets, or so many letters.
fn name(cell: &str) -> String {
    if let Some(name) = cell.strip_prefix('[') {
        return name.strip_suffix(']').unwrap().to_owned();
    }
    let count = cell.strip_suffix(" letters").unwrap();
    "x".repeat(count.parse().unwrap())
}

#[test]
fn the_names_are_told_apart_as_koha_does() {
    let recorded =
        include_str!("../../../elzevir-domain/tests/data/koha-interlibrary-batches-oracle.tsv");
    let library = library();
    let mut names = 0;
    for line in recorded.lines() {
        let cells: Vec<&str> = line.split('\t').collect();
        let [what @ ("name" | "rename"), first, second, koha, ..] = cells[..] else {
            continue;
        };
        names += 1;
        let (first, second) = (name(first), name(second));
        let own = library.add(&first).unwrap();
        let done = if what == "name" {
            library.add(&second)
        } else {
            let other = library.add("Outro").unwrap();
            library.rename(other, &second)
        };
        // Koha takes an empty name, and cuts a long one: here both are refused (item 102).
        let expected = match second.chars().count() {
            0 => Some(BatchRefusal::NoName),
            101.. => Some(BatchRefusal::BadName),
            _ => (koha == "refused").then(|| BatchRefusal::Repeated(first.clone())),
        };
        assert_eq!(done.err(), expected, "{line}");
        // Its own name is no other's.
        if what == "name" {
            library.rename(own, &first.to_uppercase()).unwrap();
        }
        for row in library.store.batches(library.desk, "", 0).unwrap().rows {
            library.delete(row.id).unwrap();
        }
    }
    assert_eq!(names, 16);
}

#[test]
fn the_requests_stay_when_the_batch_goes() {
    let library = library();
    let batch = library.add("Lote fictício").unwrap();
    let asker = Asker::Patron(Some(library.ana));
    library.fill(batch, asker, &["Um", "Dois", "Três"]).unwrap();
    let kept = library.of(batch, None);
    assert_eq!(kept.total(None), 3);
    assert!(kept.rows.iter().all(|row| {
        row.batch == Some((batch, "Lote fictício".to_owned())) && row.needed_by.is_some()
    }));

    // Koha: `requests`, "the batch is deleted": 3 requests, none of them in it.
    let read = library.read(RequestId(1));
    library.delete(batch).unwrap();
    assert_eq!(library.queue(None, "").total(None), 3);
    assert_eq!(library.of(batch, None).total(None), 0);
    assert_eq!(library.read(RequestId(1)).row.batch, None);
    // Whoever had one of them open reads it again.
    let stale = library.send(RequestCommand::Place {
        request: RequestId(1),
        row_version: read.row_version,
        batch: None,
    });
    assert_eq!(stale, Err(RequestRefusal::Stale));
    assert_eq!(library.store.batch(library.desk, batch), Ok(None));
    // The next one has another number: the History of this one is its own.
    assert_ne!(library.add("Lote fictício").unwrap(), batch);
}

#[test]
fn where_it_stands_is_counted_from_its_requests() {
    let library = library();
    let batch = library.add("Lote").unwrap();
    let asker = Asker::Patron(Some(library.ana));
    library.fill(batch, asker, &["Um", "Dois"]).unwrap();
    // One of a partner, that existed before.
    let theirs = library
        .create(
            Asker::Partner(library.first),
            RequestKind::Loan,
            details("Nosso", library.central),
        )
        .unwrap();
    library.put(theirs, Some(batch)).unwrap();
    let cancel = || Act::Cancel {
        reason: why("Achado aqui"),
    };
    library.act(RequestId(2), cancel()).unwrap();
    let counts = library
        .store
        .batch(library.desk, batch)
        .unwrap()
        .unwrap()
        .counts;
    // To decide, to ask of a partner, and ended.
    assert_eq!(counts, [1, 1, 0, 0, 0, 0, 0, 0, 0, 1]);
    let row = &library.store.batches(library.desk, "LÓTE", 0).unwrap().rows[0];
    assert_eq!((row.open, row.ended), (2, 1));

    // Koha leaves it NEW with every request completed; here nothing is left to say so.
    for request in [RequestId(1), theirs] {
        library.act(request, cancel()).unwrap();
    }
    let row = &library.store.batches(library.desk, "", 0).unwrap().rows[0];
    assert_eq!((row.open, row.ended), (0, 3));
    // One that ended may still leave it.
    library.put(theirs, None).unwrap();
    assert_eq!(library.of(batch, Some(Next::Finished)).rows.len(), 2);
}

#[test]
fn a_line_that_is_not_taken_undoes_them_all() {
    let library = library();
    let batch = library.add("Lote").unwrap();
    let asker = Asker::Patron(Some(library.ana));
    let refusal = library.fill(batch, asker, &["Um", "", "Três"]);
    let missing = RequestRefusal::Missing(RequestField::Title);
    assert_eq!(
        refusal,
        Err(BatchRefusal::Line {
            line: 2,
            why: Box::new(missing)
        })
    );
    assert_eq!(library.queue(None, "").total(None), 0);

    let many = vec!["Livro"; MAX_WORKS + 1];
    let other = |refusal: RequestRefusal| Err(BatchRefusal::Asked(Box::new(refusal)));
    for (asker, titles, expected) in [
        (asker, &many[..], Err(BatchRefusal::TooMany(MAX_WORKS + 1))),
        (asker, &[][..], Err(BatchRefusal::NoWork)),
        (
            Asker::Patron(None),
            &["Um"][..],
            other(RequestRefusal::UnknownPatron),
        ),
        (
            Asker::Partner(PartnerId(99)),
            &["Um"][..],
            other(RequestRefusal::UnknownPartner),
        ),
    ] {
        assert_eq!(library.fill(batch, asker, titles), expected);
    }
    assert_eq!(
        library.fill(BatchId(99), asker, &["Um"]),
        Err(BatchRefusal::Unknown)
    );
    library.fill(batch, asker, &many[1..]).unwrap();
    assert_eq!(library.queue(None, "").total(None), 100);
}

#[test]
fn each_line_counts_for_the_limit_and_the_staff_goes_past_it() {
    let library = library();
    let batch = library.add("Lote").unwrap();
    library.rule("interlibrary_patron_open", "2");
    let asker = Asker::Patron(Some(library.ana));
    let Err(BatchRefusal::Line { line: 3, why }) = library.fill(batch, asker, &["1", "2", "3"])
    else {
        panic!("not refused at the third line")
    };
    assert_eq!(
        *why,
        RequestRefusal::OverLimit(LimitReached {
            of: LimitOf::Patron,
            span: LimitSpan::Open,
            limit: 2
        })
    );
    let past = BatchCommand::Fill {
        batch,
        filling: Filling {
            asker,
            kind: RequestKind::Loan,
            works: ["1", "2", "3"].map(work).to_vec(),
            needed_by: None,
            on: TODAY,
            past_limit: true,
            terms: None,
        },
    };
    library.batch(past).unwrap();
    assert_eq!(library.of(batch, None).total(None), 3);
}

#[test]
fn a_branch_kept_apart_sees_and_fills_only_its_own() {
    let library = library();
    let here = library.add("Da central").unwrap();
    let there = library
        .batch(BatchCommand::Add(batch("Do anexo", library.annex)))
        .unwrap();
    let request = library.loan("Um livro");
    library.put(request, Some(there)).unwrap();
    let elsewhere = library
        .create(
            Asker::Partner(library.first),
            RequestKind::Loan,
            details("Do anexo", library.annex),
        )
        .unwrap();
    library.put(elsewhere, Some(here)).unwrap();
    assert_eq!(library.read(request).batches.len(), 2);

    library.sql(&format!(
        "{APART};
         INSERT INTO staff_reach (staff_id) VALUES ({desk});
         INSERT INTO staff_reach_branches (staff_id, branch_id) VALUES ({desk}, {central});",
        desk = library.desk.0,
        central = library.central.0
    ));
    let page = library.store.batches(library.desk, "", 0).unwrap();
    assert_eq!((page.total, page.rows[0].id), (1, here));
    // The request of the annex is not counted for who does not work there (item 107).
    assert_eq!((page.rows[0].open, page.rows[0].ended), (0, 0));
    assert_eq!(library.of(here, None).total(None), 0);
    assert_eq!(
        library.store.batch(library.desk, there),
        Err(BatchError::Elsewhere)
    );
    let asker = Asker::Patron(Some(library.ana));
    assert_eq!(
        library.fill(there, asker, &["Um"]),
        Err(BatchRefusal::Unknown)
    );
    assert_eq!(
        library.batch(BatchCommand::Add(batch("Novo", library.annex))),
        Err(BatchRefusal::OtherBranch)
    );
    // It leaves the batch of the annex, and does not go back to it.
    library.put(request, None).unwrap();
    assert_eq!(
        library.put(request, Some(there)),
        Err(RequestRefusal::UnknownBatch)
    );
}

#[test]
fn a_batch_forgets_who_asked_and_keeps_its_history() {
    let library = library();
    let batch = library.add("Lote").unwrap();
    let asker = Asker::Patron(Some(library.ana));
    library.fill(batch, asker, &["Um", "Dois"]).unwrap();
    library.put(RequestId(1), None).unwrap();
    let ana = format!("\"Patron\":{}", library.ana.0);
    assert!(library.log().contains(&ana));
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(library.ana)),
    );
    let log = library.log();
    assert!(!log.contains(&ana), "{log}");
    assert!(log.contains("\"Dois\""), "{log}");

    library.delete(batch).unwrap();
    let kinds = |entity, id| {
        let page = library.store.trail(entity, id, 0, 50).unwrap();
        page.entries
            .iter()
            .map(|entry| entry.kind.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        kinds(AuditEntity::InterlibraryBatch, batch.0),
        [
            "interlibrary.delete_batch",
            "interlibrary.place_request",
            "interlibrary.fill_batch",
            "interlibrary.add_batch",
        ]
    );
    assert_eq!(
        kinds(AuditEntity::InterlibraryRequest, 2),
        ["interlibrary.delete_batch", "interlibrary.fill_batch"]
    );
}

#[test]
fn a_branch_with_a_batch_is_not_deleted() {
    use elzevir_app::registries::{RegistryChange, RegistryEntry};
    let library = library();
    library
        .batch(BatchCommand::Add(batch("Lote", library.annex)))
        .unwrap();
    let command = CatalogCommand::ChangeRegistry(RegistryChange::Delete(RegistryEntry::Branch(
        library.annex,
    )));
    let answer = library
        .store
        .submit(WriteCommand::Catalog(command))
        .unwrap()
        .wait();
    let said = format!("{:?}", answer.unwrap_err());
    assert!(said.contains("InUse"), "{said}");
}
