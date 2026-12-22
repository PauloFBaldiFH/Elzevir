// SPDX-License-Identifier: GPL-3.0-or-later

use elzevir_app::listing::sort_key;
use elzevir_app::subscription_search::Ending;
use elzevir_app::vendors::VendorId;
use elzevir_domain::catalog::{BranchId, InstanceId};
use jiff::civil::{Date, date};

use super::*;

const TODAY: Date = date(2026, 12, 6);

fn subscription(id: i64, title: &str) -> SubscriptionDocument {
    SubscriptionDocument {
        id: SubscriptionId(id),
        instance: InstanceId(id * 10),
        title: title.to_owned(),
        title_key: sort_key(title),
        issns: Vec::new(),
        call_number: None,
        branch: BranchId(1),
        vendor: None,
        closed: false,
        end_date: None,
    }
}

fn library() -> TantivySubscriptions {
    let index = TantivySubscriptions::in_memory().unwrap();
    let mut journal = subscription(1, "Revista Fictícia de História");
    journal.issns = vec!["0034-7280".to_owned()];
    journal.call_number = Some("905 R454".to_owned());
    journal.end_date = Some(date(2027, 1, 15));
    let mut bulletin = subscription(2, "Boletim do Bairro");
    bulletin.branch = BranchId(2);
    bulletin.end_date = Some(date(2026, 12, 5));
    let mut gazette = subscription(3, "A Gazeta Imaginária");
    gazette.closed = true;
    gazette.end_date = Some(date(2025, 1, 1));
    // Same title as the journal: the number breaks the tie.
    let mut second = subscription(4, "Revista fictícia de história");
    second.end_date = Some(TODAY);
    index
        .apply(SubscriptionBatch {
            upserts: vec![second, gazette, bulletin, journal],
            removals: Vec::new(),
            cursor: 12,
        })
        .unwrap();
    index
}

fn found(index: &TantivySubscriptions, asked: SubscriptionQuery<'_>) -> Vec<i64> {
    let results = index.search(&asked, 0, 10).unwrap();
    let ids: Vec<i64> = results.subscriptions.iter().map(|id| id.0).collect();
    assert_eq!(results.total, ids.len());
    ids
}

fn words(typed: &str) -> SubscriptionQuery<'_> {
    SubscriptionQuery {
        words: typed,
        branch: None,
        vendor: None,
        state: None,
        ending: None,
        today: TODAY,
    }
}

#[test]
fn every_subscription_is_listed_by_title_then_number() {
    let index = library();
    assert_eq!(index.cursor().unwrap(), 12);
    assert_eq!(found(&index, words("")), vec![3, 2, 1, 4]);
    let page = index.search(&words(""), 1, 2).unwrap();
    assert_eq!(page.total, 4);
    assert_eq!(
        page.subscriptions,
        vec![SubscriptionId(2), SubscriptionId(1)]
    );
    assert_eq!(index.search(&words(""), 0, 0).unwrap().total, 4);
}

#[test]
fn words_match_in_any_order_without_accents_or_case() {
    let index = library();
    assert_eq!(found(&index, words("historia FICTICIA")), vec![1, 4]);
    assert_eq!(found(&index, words("revistas")), vec![1, 4]);
    assert_eq!(found(&index, words("bairro boletim")), vec![2]);
    assert_eq!(found(&index, words("revista bairro")), Vec::<i64>::new());
    // Signs alone are no words: every subscription matches.
    assert_eq!(found(&index, words("+(\"")), vec![3, 2, 1, 4]);
}

#[test]
fn an_issn_matches_with_or_without_its_hyphen_and_a_call_number_matches() {
    let index = library();
    assert_eq!(found(&index, words("0034-7280")), vec![1]);
    assert_eq!(found(&index, words("00347280")), vec![1]);
    assert_eq!(found(&index, words("R454")), vec![1]);
}

#[test]
fn the_branch_and_the_state_filter() {
    let index = library();
    let with = |branch, state| SubscriptionQuery {
        words: "",
        branch,
        vendor: None,
        state,
        ending: None,
        today: TODAY,
    };
    assert_eq!(found(&index, with(Some(BranchId(2)), None)), vec![2]);
    assert_eq!(
        found(&index, with(None, Some(SubscriptionState::Open))),
        vec![1, 4]
    );
    assert_eq!(
        found(&index, with(None, Some(SubscriptionState::Expired))),
        vec![2]
    );
    assert_eq!(
        found(&index, with(None, Some(SubscriptionState::Closed))),
        vec![3]
    );
    // The next day the subscription ending today has expired too.
    let tomorrow = SubscriptionQuery {
        today: date(2026, 12, 7),
        ..with(None, Some(SubscriptionState::Expired))
    };
    assert_eq!(found(&index, tomorrow), vec![2, 4]);
    let open_without_end = {
        let index = TantivySubscriptions::in_memory().unwrap();
        index
            .apply(SubscriptionBatch {
                upserts: vec![subscription(5, "Sem fim")],
                removals: Vec::new(),
                cursor: 1,
            })
            .unwrap();
        found(&index, with(None, Some(SubscriptionState::Open)))
    };
    assert_eq!(open_without_end, vec![5]);
}

#[test]
fn a_batch_replaces_and_removes_documents() {
    let index = library();
    let mut renamed = subscription(2, "Zine do Bairro");
    renamed.closed = true;
    index
        .apply(SubscriptionBatch {
            upserts: vec![renamed],
            removals: vec![SubscriptionId(1), SubscriptionId(99)],
            cursor: 20,
        })
        .unwrap();
    assert_eq!(index.cursor().unwrap(), 20);
    assert_eq!(found(&index, words("")), vec![3, 4, 2]);
    assert_eq!(found(&index, words("boletim")), Vec::<i64>::new());
    assert_eq!(found(&index, words("zine")), vec![2]);
}

#[test]
fn an_index_on_disk_keeps_its_documents_and_cursor() {
    let dir = tempfile::tempdir().unwrap();
    {
        let index = TantivySubscriptions::open(dir.path()).unwrap();
        index
            .apply(SubscriptionBatch {
                upserts: vec![subscription(7, "Revista Guardada")],
                removals: Vec::new(),
                cursor: 3,
            })
            .unwrap();
    }
    let index = TantivySubscriptions::open(dir.path()).unwrap();
    assert_eq!(index.cursor().unwrap(), 3);
    assert_eq!(found(&index, words("guardada")), vec![7]);
}

#[test]
fn the_vendor_filters_and_a_subscription_without_one_matches_no_vendor() {
    let index = TantivySubscriptions::in_memory().unwrap();
    let mut agency = subscription(1, "Revista da agência");
    agency.vendor = Some(VendorId(7));
    let mut other = subscription(2, "Revista de outra agência");
    other.vendor = Some(VendorId(8));
    let none = subscription(3, "Revista sem fornecedor");
    index
        .apply(SubscriptionBatch {
            upserts: vec![agency, other, none],
            removals: Vec::new(),
            cursor: 3,
        })
        .unwrap();
    let of = |vendor| SubscriptionQuery {
        vendor: Some(VendorId(vendor)),
        ..words("")
    };
    assert_eq!(found(&index, of(7)), vec![1]);
    assert_eq!(found(&index, of(9)), Vec::<i64>::new());
    assert_eq!(
        found(
            &index,
            SubscriptionQuery {
                vendor: Some(VendorId(8)),
                ..words("outra")
            }
        ),
        vec![2]
    );
    assert_eq!(found(&index, words("")).len(), 3);
}

#[test]
fn the_worklist_lists_open_subscriptions_ending_before_its_date() {
    let index = library();
    let ending = |before, expired_too| SubscriptionQuery {
        ending: Some(Ending {
            before,
            expired_too,
        }),
        ..words("")
    };
    // The one ending today is neither after today nor expired; the closed one never shows.
    assert_eq!(found(&index, ending(date(2027, 2, 1), false)), vec![1]);
    assert_eq!(found(&index, ending(date(2027, 2, 1), true)), vec![2, 1, 4]);
    // "Before" leaves out the subscription ending on that very day.
    assert_eq!(found(&index, ending(date(2027, 1, 15), true)), vec![2, 4]);
    let without_end = {
        let index = TantivySubscriptions::in_memory().unwrap();
        index
            .apply(SubscriptionBatch {
                upserts: vec![subscription(5, "Sem fim")],
                removals: Vec::new(),
                cursor: 1,
            })
            .unwrap();
        found(&index, ending(date(9999, 1, 1), true))
    };
    assert_eq!(without_end, Vec::<i64>::new());
}
