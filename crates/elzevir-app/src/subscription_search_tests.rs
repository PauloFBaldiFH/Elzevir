// SPDX-License-Identifier: GPL-3.0-or-later
use std::sync::Mutex;

use jiff::civil::date;

use super::*;
use crate::search::LoggedEffect;

#[test]
fn a_state_is_decided_from_today() {
    let today = date(2026, 12, 6);
    let of = |closed, end| SubscriptionState::of(closed, end, today);
    assert_eq!(of(false, None), SubscriptionState::Open);
    assert_eq!(of(false, Some(today)), SubscriptionState::Open);
    assert_eq!(
        of(false, Some(date(2026, 12, 5))),
        SubscriptionState::Expired
    );
    assert_eq!(of(true, Some(date(2026, 12, 5))), SubscriptionState::Closed);
    assert_eq!(of(true, None), SubscriptionState::Closed);
    for state in SubscriptionState::ALL {
        assert_eq!(SubscriptionState::from_name(state.name()), Some(state));
    }
    assert_eq!(SubscriptionState::from_name("late"), None);
}

#[test]
fn day_numbers_sort_as_their_dates() {
    assert_eq!(day_number(date(2026, 1, 15)), 20_260_115);
    let days = [
        date(-9999, 1, 1),
        date(1999, 12, 31),
        date(2000, 1, 1),
        date(2000, 2, 29),
        date(9999, 12, 31),
    ];
    for pair in days.windows(2) {
        assert!(day_number(pair[0]) < day_number(pair[1]), "{pair:?}");
    }
}

struct Fake {
    effects: Vec<LoggedEffect>,
    stored: Vec<SubscriptionDocument>,
    asked: Mutex<Vec<(Vec<SubscriptionId>, Vec<InstanceId>)>>,
    batches: Mutex<Vec<SubscriptionBatch>>,
}

impl EffectLog for Fake {
    fn after(&self, cursor: i64, limit: usize) -> Result<Vec<LoggedEffect>, EffectLogError> {
        Ok(self
            .effects
            .iter()
            .filter(|logged| logged.id > cursor)
            .take(limit)
            .copied()
            .collect())
    }
}

impl SubscriptionSource for Fake {
    fn documents(
        &self,
        subscriptions: &[SubscriptionId],
        instances: &[InstanceId],
    ) -> Result<Vec<SubscriptionDocument>, SubscriptionsError> {
        self.asked
            .lock()
            .unwrap()
            .push((subscriptions.to_vec(), instances.to_vec()));
        Ok(self
            .stored
            .iter()
            .filter(|document| {
                subscriptions.contains(&document.id) || instances.contains(&document.instance)
            })
            .cloned()
            .collect())
    }
}

impl SubscriptionIndex for Fake {
    fn cursor(&self) -> Result<i64, SearchError> {
        Ok(self
            .batches
            .lock()
            .unwrap()
            .last()
            .map_or(0, |batch| batch.cursor))
    }

    fn apply(&self, batch: SubscriptionBatch) -> Result<(), SearchError> {
        self.batches.lock().unwrap().push(batch);
        Ok(())
    }

    fn search(
        &self,
        _query: &SubscriptionQuery<'_>,
        _offset: usize,
        _limit: usize,
    ) -> Result<SubscriptionResults, SearchError> {
        Ok(SubscriptionResults::default())
    }
}

fn document(id: i64, instance: i64) -> SubscriptionDocument {
    SubscriptionDocument {
        id: SubscriptionId(id),
        instance: InstanceId(instance),
        title: format!("Revista {id}"),
        title_key: format!("revista {id}"),
        issns: Vec::new(),
        call_number: None,
        branch: BranchId(1),
        vendor: None,
        closed: false,
        end_date: None,
    }
}

fn logged(id: i64, effect: Effect) -> LoggedEffect {
    LoggedEffect { id, effect }
}

#[test]
fn the_indexer_reads_subscriptions_and_the_subscriptions_of_changed_instances() {
    let fake = Fake {
        effects: vec![
            logged(1, Effect::ReindexSubscription(SubscriptionId(1))),
            logged(2, Effect::Other),
            logged(3, Effect::ReindexInstance(InstanceId(20))),
            // Subscription 9 was deleted: its document goes.
            logged(4, Effect::ReindexSubscription(SubscriptionId(9))),
            logged(5, Effect::ReindexSubscription(SubscriptionId(1))),
            logged(6, Effect::Other),
            logged(7, Effect::Other),
        ],
        stored: vec![document(1, 10), document(2, 20), document(3, 20)],
        asked: Mutex::new(Vec::new()),
        batches: Mutex::new(Vec::new()),
    };
    let batch = NonZeroUsize::new(5).unwrap();
    let read = index_subscriptions_until(&fake, &fake, &fake, batch, || false).unwrap();
    assert_eq!(read, 7);
    let asked = fake.asked.lock().unwrap();
    assert_eq!(
        *asked,
        vec![(
            vec![SubscriptionId(1), SubscriptionId(9)],
            vec![InstanceId(20)]
        )]
    );
    let batches = fake.batches.lock().unwrap();
    assert_eq!(batches.len(), 2);
    let ids: Vec<_> = batches[0]
        .upserts
        .iter()
        .map(|document| document.id)
        .collect();
    assert_eq!(
        ids,
        vec![SubscriptionId(1), SubscriptionId(2), SubscriptionId(3)]
    );
    assert_eq!(batches[0].removals, vec![SubscriptionId(9)]);
    assert_eq!(batches[0].cursor, 5);
    // A batch with nothing for subscriptions only moves the cursor.
    assert!(batches[1].upserts.is_empty() && batches[1].removals.is_empty());
    assert_eq!(batches[1].cursor, 7);
    drop(batches);
    drop(asked);
    // Run again, it finds nothing.
    let again = index_subscriptions_until(&fake, &fake, &fake, batch, || false).unwrap();
    assert_eq!(again, 0);
}

#[test]
fn the_indexer_stops_when_asked() {
    let fake = Fake {
        effects: vec![logged(1, Effect::ReindexSubscription(SubscriptionId(1)))],
        stored: vec![document(1, 10)],
        asked: Mutex::new(Vec::new()),
        batches: Mutex::new(Vec::new()),
    };
    let read = index_subscriptions_until(&fake, &fake, &fake, NonZeroUsize::MIN, || true).unwrap();
    assert_eq!(read, 0);
    assert!(fake.batches.lock().unwrap().is_empty());
}
