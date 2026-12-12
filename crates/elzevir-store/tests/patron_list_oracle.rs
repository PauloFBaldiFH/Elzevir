// SPDX-License-Identifier: GPL-3.0-or-later
//! Patron lists against Koha's answers on the oracle (docs/specs/opac/lists.md, §3, part
//! b6): who may do what, passing a list on, names, invitation links, and the switch of
//! fictional lists Koha's own code made. Both recordings come from
//! `tools/koha-parity/lists_proof.pl`, inside a transaction undone on the oracle.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaListBrought, KohaListWritten, plan};
use elzevir_app::patron_lists::{
    PatronListChange, PatronListCommand, PatronListOutput, PatronListRefusal, PatronLists,
    PatronListsError,
};
use elzevir_app::record_lists::ListId;
use elzevir_domain::catalog::MatchRule;
use elzevir_domain::patron::PatronId;
use elzevir_domain::record_list::{
    LINK_SECONDS, ListAct, ListName, ListRefusal, ListSort, ListStanding, WhoMayChange, may,
};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::{Offset, TimeZone};

const RULES: &str = include_str!("data/koha-list-rules-oracle.tsv");
const LISTS: &str = include_str!("data/koha-lists-oracle.sql");
const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");

const OWNER: PatronId = PatronId(5);
const SHAREE: PatronId = PatronId(6);
const STRANGER: PatronId = PatronId(7);
/// The moment the tests start from.
const START: i64 = 1_796_000_000;

fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    // The recorder's Lia (5035) and Rui (5036), brought by an earlier step of the switch;
    // its records 1 to 3, as fictional Instances.
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'Central');
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Readers', 12);
         INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                              enrolled, expires)
             VALUES (5, 'L-5', 'Fictícia', 'Lia', 1, 1, '2026-01-01', '2027-01-01'),
                    (6, 'L-6', 'Inventada', 'Rui', 1, 1, '2026-01-01', '2027-01-01'),
                    (7, 'L-7', 'Imaginária', 'Ana', 1, 1, '2026-01-01', '2027-01-01');
         INSERT INTO koha_keys (kind, koha_key, local_id) VALUES (2, '5035', 5), (2, '5036', 6);
         INSERT INTO works (id, title) VALUES (1, 'A fictional novel'), (2, 'A fictional atlas'),
                                              (3, 'A fictional songbook');
         INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'A fictional novel'),
                                                           (20, 2, 'A fictional atlas'),
                                                           (30, 3, 'A fictional songbook');",
    )
    .unwrap();
    db.execute(
        "INSERT INTO match_keys (rule, key, instance_id)
         VALUES (?1, '1', 10), (?1, '2', 20), (?1, '3', 30)",
        [MatchRule::KohaBiblionumber.code()],
    )
    .unwrap();
    (dir, store, db)
}

/// The recorded lines of `kind`, each split on tabs after the kind.
fn recorded(kind: &str) -> Vec<Vec<&'static str>> {
    RULES
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            (fields.next() == Some(kind)).then(|| fields.collect())
        })
        .collect()
}

fn moment(after: i64) -> Timestamp {
    Timestamp::from_second(START + after).unwrap()
}

fn change(
    store: &ElzevirStore,
    patron: PatronId,
    change: PatronListChange,
    after: i64,
) -> Result<PatronListOutput, PatronListsError> {
    store.change_patron_list(PatronListCommand {
        patron,
        change,
        at: moment(after),
    })
}

fn refusal(result: Result<PatronListOutput, PatronListsError>) -> PatronListRefusal {
    match result {
        Err(PatronListsError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn create(
    store: &ElzevirStore,
    patron: PatronId,
    name: &str,
) -> Result<PatronListOutput, PatronListsError> {
    change(
        store,
        patron,
        PatronListChange::Create {
            name: ListName::parse(name).unwrap(),
            sort: ListSort::Title,
            instances: Vec::new(),
        },
        0,
    )
}

fn list(store: &ElzevirStore, patron: PatronId, name: &str) -> ListId {
    match create(store, patron, name).unwrap() {
        PatronListOutput::Saved(list) => list,
        other @ PatronListOutput::Deleted(_) => panic!("expected a list, got {other:?}"),
    }
}

/// A hash of the right shape, different for each `n`.
fn key(n: usize) -> String {
    format!("{n:064x}")
}

fn invite(store: &ElzevirStore, owner: PatronId, list: ListId, n: usize, after: i64) {
    change(
        store,
        owner,
        PatronListChange::Invite {
            list,
            key_hash: key(n),
        },
        after,
    )
    .unwrap();
}

fn share(store: &ElzevirStore, owner: PatronId, list: ListId, sharee: PatronId, n: usize) {
    invite(store, owner, list, n, 0);
    change(
        store,
        sharee,
        PatronListChange::Accept { key_hash: key(n) },
        1,
    )
    .unwrap();
}

#[test]
fn koha_answers_who_may_do_what_as_elzevir_does_but_for_strangers_adding() {
    let rows = recorded("may");
    assert_eq!(rows.len(), 40);
    let mut strangers_adding = 0;
    for row in rows {
        let [others, standing, method, answer] = row[..] else {
            panic!("a line of four fields: {row:?}");
        };
        let who = WhoMayChange::from_sharees_change(others == "others=1");
        // A visitor has no account, so no patron list is there for them (item 17).
        let standing = match standing {
            "owner" => ListStanding::Owner,
            "sharee" => ListStanding::Sharee,
            "stranger" | "visitor" => ListStanding::Stranger,
            other => panic!("standing {other}"),
        };
        let act = match method {
            "can_be_viewed" => ListAct::See,
            "can_biblios_be_added" | "can_biblios_be_removed" => ListAct::ChangeEntries,
            "can_be_managed" | "can_be_deleted" => ListAct::Manage,
            other => panic!("method {other}"),
        };
        let koha = answer == "1";
        if koha != may(standing, who, act) {
            // Deviation 3 (§5): Koha's `allow_change_from_others` lets any patron add and
            // remove titles of a list they cannot see; here it reaches sharees only.
            assert!(koha && standing == ListStanding::Stranger && act == ListAct::ChangeEntries);
            assert_eq!(who, WhoMayChange::from_sharees_change(true));
            strangers_adding += 1;
        }
    }
    assert_eq!(strangers_adding, 2, "adding and removing, for one stranger");
}

#[test]
fn passing_a_list_on_goes_as_koha_lets_it_from_the_opac() {
    let (_dir, store, _db) = institution();
    let kept = list(&store, OWNER, "Passada");
    share(&store, OWNER, kept, SHAREE, 1);
    let alone = list(&store, OWNER, "Sem pessoas");
    let transfer = |by: PatronId, list: ListId, to: PatronId| {
        change(&store, by, PatronListChange::Transfer { list, to }, 2)
    };
    for row in recorded("transfer") {
        let [case, koha] = row[..] else {
            panic!("a line of two fields: {row:?}");
        };
        match case {
            "to stranger by owner" => {
                assert_eq!(koha, "new_owner_has_no_share");
                assert_eq!(
                    refusal(transfer(OWNER, kept, STRANGER)),
                    PatronListRefusal::NotSharee(STRANGER)
                );
            }
            "unshared list" => {
                assert_eq!(koha, "unauthorized_transfer");
                assert_eq!(
                    refusal(transfer(OWNER, alone, SHAREE)),
                    PatronListRefusal::NotSharee(SHAREE)
                );
            }
            "to sharee by sharee" => {
                assert_eq!(koha, "unauthorized_transfer");
                assert_eq!(
                    refusal(transfer(SHAREE, kept, SHAREE)),
                    PatronListRefusal::OwnerOnly(kept)
                );
            }
            // Last, since the list then changes hands.
            "to sharee by owner" => assert_eq!(koha, "ok"),
            other => panic!("case {other}"),
        }
    }
    transfer(OWNER, kept, SHAREE).unwrap();
    let line = store
        .patron_lists(SHAREE)
        .unwrap()
        .into_iter()
        .find(|line| line.id == kept)
        .unwrap();
    assert_eq!(line.standing, ListStanding::Owner);
}

#[test]
fn names_are_free_or_taken_as_koha_answers() {
    let (_dir, store, _db) = institution();
    list(&store, OWNER, "Poesia");
    let tales = list(&store, SHAREE, "Contos");
    share(&store, SHAREE, tales, OWNER, 1);
    let rows = recorded("name");
    assert_eq!(rows.len(), 6);
    for row in rows {
        let [case, koha] = row[..] else {
            panic!("a line of two fields: {row:?}");
        };
        let (patron, name) = match case {
            "same account, other case" => (OWNER, "POESIA"),
            "same account, other accent" => (OWNER, "Poésia"),
            "same account, other name" => (OWNER, "Poemas"),
            "another account" => (STRANGER, "Poesia"),
            "list shared with the patron" => (OWNER, "Contos"),
            // Library lists are a group of their own (item 2); staff name them.
            "public list" => {
                assert_eq!(koha, "1");
                continue;
            }
            other => panic!("case {other}"),
        };
        match create(&store, patron, name) {
            Ok(_) => assert_eq!(koha, "1", "{case}: Elzevir took {name}"),
            Err(PatronListsError::Refused(PatronListRefusal::Invalid(ListRefusal::NameTaken))) => {
                assert_eq!(koha, "0", "{case}: Elzevir refused {name}");
            }
            Err(other) => panic!("{case}: {other:?}"),
        }
    }
}

#[test]
fn an_invitation_link_lasts_as_koha_lets_a_share_wait() {
    let (_dir, store, _db) = institution();
    let club = list(&store, OWNER, "Convite");
    invite(&store, OWNER, club, 1, 0);
    for row in recorded("expired") {
        let [case, koha] = row[..] else {
            panic!("a line of two fields: {row:?}");
        };
        let after = match case {
            "a minute before 14 days" => LINK_SECONDS - 60,
            "a minute after 14 days" => LINK_SECONDS + 60,
            other => panic!("case {other}"),
        };
        let gone = store.invitation(&key(1), moment(after)).unwrap().is_none();
        assert_eq!(gone, koha == "1", "{case}");
    }
}

fn switch(store: &ElzevirStore) -> Vec<KohaListWritten> {
    // The oracle's library is three hours behind UTC, which its `DATETIME` columns keep.
    let zone = TimeZone::fixed(Offset::constant(-3));
    let plan = plan(
        format!("{PATRONS}\n{LISTS}").as_bytes(),
        date(2026, 12, 11),
        &zone,
    )
    .unwrap();
    let read = &plan.lists_read;
    assert_eq!((read.lists, read.public, read.ownerless), (6, 1, 1));
    assert_eq!(
        (read.nameless, read.names_cut, read.sorts_unknown),
        (0, 1, 0)
    );
    assert_eq!((read.entries, read.entries_left), (6, 0));
    assert_eq!(read.shares, 4);
    assert_eq!(read.invitations + read.public_shares + read.shares_left, 2);
    plan.lists
        .iter()
        .map(|list| {
            let answer = store
                .submit(WriteCommand::MigrateKohaList(Box::new(list.clone())))
                .unwrap()
                .wait()
                .unwrap();
            let WriteOutput::KohaListMigrated(written) = answer else {
                panic!("unexpected answer {answer:?}");
            };
            written
        })
        .collect()
}

/// Each list brought: its name, owner, published, sort and who may change it.
type Row = (String, Option<i64>, bool, String, bool);

#[test]
fn the_lists_koha_made_on_the_oracle_switch_as_specified() {
    let (_dir, store, db) = institution();
    let brought = |entries, shares, renamed| {
        KohaListWritten::Brought(KohaListBrought {
            renamed,
            entries,
            shares,
            ..KohaListBrought::default()
        })
    };
    // In `shelfnumber` order: the club, the news, Rui's POESIA, Lia's Poesia, the long
    // name; the ownerless list was left out when read.
    assert_eq!(
        switch(&store),
        [
            brought(2, 1, false),
            brought(3, 0, false),
            brought(0, 1, false),
            brought(1, 0, true),
            brought(0, 0, false),
        ]
    );
    let mut statement = db
        .prepare(
            "SELECT name, patron_id, published, sort, sharees_change FROM record_lists
             ORDER BY id",
        )
        .unwrap();
    let rows: Vec<Row> = statement
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let long = format!("Muito longo {}", "x".repeat(88));
    assert_eq!(
        rows,
        [
            (
                "Clube de leitura".to_owned(),
                Some(5),
                false,
                "author".to_owned(),
                true
            ),
            (
                "Novidades".to_owned(),
                None,
                true,
                "added".to_owned(),
                false
            ),
            (
                "POESIA".to_owned(),
                Some(6),
                false,
                "call_number".to_owned(),
                false
            ),
            (
                "Poesia (2)".to_owned(),
                Some(5),
                false,
                "date".to_owned(),
                false
            ),
            (long, Some(6), false, "title".to_owned(), false),
        ]
    );
    // Rui added the club's second title; he shares the club, Lia shares his POESIA.
    let club = store.patron_list(SHAREE, ListId(1)).unwrap().unwrap();
    assert_eq!(club.entries.len(), 2);
    let added_by: Vec<Option<i64>> = db
        .prepare("SELECT added_by FROM record_list_entries WHERE list_id = 1 ORDER BY instance_id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(added_by, [Some(5), Some(6)]);
    let lia: Vec<(String, ListStanding)> = store
        .patron_lists(OWNER)
        .unwrap()
        .into_iter()
        .map(|line| (line.name, line.standing))
        .collect();
    assert!(lia.contains(&("POESIA".to_owned(), ListStanding::Sharee)));
    assert!(lia.contains(&("Poesia (2)".to_owned(), ListStanding::Owner)));

    // A second run leaves every list as it is.
    assert_eq!(switch(&store), [KohaListWritten::Again; 5]);
}
