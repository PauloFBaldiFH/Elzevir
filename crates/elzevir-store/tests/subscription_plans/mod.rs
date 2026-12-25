// SPDX-License-Identifier: GPL-3.0-or-later
//! Batches of subscriptions left for a day (docs/specs/serials/subscription-batches.md, items
//! 16 to 20).

use elzevir_app::commands::WriteCommand;
use elzevir_app::subscription_batches::{LeftOut, Stopped};
use elzevir_app::subscription_expiry::SkippedRenewal;

use super::*;

const ON: Date = date(2027, 1, 2);

fn at() -> Timestamp {
    Timestamp::from_second(1_798_866_000).unwrap()
}

impl Library {
    fn plan(
        &self,
        actor: StaffId,
        change: SubscriptionChange,
        ids: &[SubscriptionId],
        on: Date,
    ) -> Result<SubscriptionBatchDone, SubscriptionsError> {
        let batch = NewSubscriptionBatch {
            change,
            picked: self.picked(ids),
            today: TODAY,
            at: Timestamp::from_second(1_797_249_600).unwrap(),
        };
        done(self.change(actor, SubscriptionCommand::PlanSeveral { batch, on }))
    }

    fn make(
        &self,
        actor: StaffId,
        batch: BatchId,
        today: Date,
    ) -> Result<SubscriptionBatchDone, SubscriptionsError> {
        let renewal = self.batch(batch).batch.change.renews();
        done(self.change(
            actor,
            SubscriptionCommand::MakePlanned {
                batch,
                renewal,
                today,
                at: at(),
            },
        ))
    }

    fn call_off(
        &self,
        actor: StaffId,
        batch: BatchId,
    ) -> Result<SubscriptionBatchDone, SubscriptionsError> {
        done(self.change(
            actor,
            SubscriptionCommand::CallOffSeveral {
                batch,
                renewal: false,
                at: at(),
            },
        ))
    }

    fn due(&self, today: Date) -> Vec<i64> {
        let due = self.store.due_batches(today).unwrap();
        due.iter().map(|due| due.batch.0).collect()
    }
}

/// Five open subscriptions of the vendor of the south.
fn five() -> (Library, [SubscriptionId; 5]) {
    let library = library();
    library.run(
        "INSERT INTO works (id, title) VALUES (4, 'Boletim D'), (5, 'Boletim E');
         INSERT INTO instances (id, work_id, title)
             VALUES (4, 4, 'Boletim D'), (5, 5, 'Boletim E');",
    );
    let ids = [1, 2, 3, 4, 5].map(|instance| library.subscribe(InstanceId(instance)));
    (library, ids)
}

#[test]
fn a_batch_waits_for_its_day_and_leaves_out_what_changed_meanwhile() {
    let (library, ids) = five();
    let before = ids.map(|id| library.read(id));
    let planned = library.plan(EDITOR, TO_NORTH, &ids, ON).unwrap();
    assert!(planned.changed.is_empty());
    assert_eq!(ids.map(|id| library.read(id)), before);
    let waiting = library.batch(planned.batch);
    assert!(waiting.batch.waits && waiting.rows.is_empty());
    assert_eq!(waiting.titles.len(), 5);

    // Another vendor, closed, deleted, and an edit of something else.
    library.run("UPDATE subscription_vendors SET vendor_id = 3 WHERE subscription_id = 1");
    assert_eq!(ids[0], SubscriptionId(1));
    let closed = library.read(ids[1]);
    let close = SubscriptionCommand::Close {
        id: ids[1],
        row_version: closed.row_version,
    };
    library.change(EDITOR, close).unwrap();
    library.run("DELETE FROM subscriptions WHERE id = 3");
    library.run("UPDATE subscriptions SET row_version = row_version + 1 WHERE id = 4");

    let day_before = date(2027, 1, 1);
    assert!(library.due(day_before).is_empty());
    assert_eq!(
        refusal(library.make(EDITOR, planned.batch, day_before)),
        SubscriptionRefusal::BatchDay
    );
    // The day passed with the server off.
    let today = date(2027, 1, 5);
    assert_eq!(library.due(today), [planned.batch.0]);
    let made = library.make(EDITOR, planned.batch, today).unwrap();
    assert_eq!(made.changed, [ids[3], ids[4]]);
    assert_eq!(made.left, 3);
    let page = library.batch(planned.batch);
    assert_eq!(
        page.batch.plan.as_ref().unwrap().left,
        [
            (ids[0], LeftOut::Changed),
            (ids[1], LeftOut::Refused(SkippedRenewal::Closed)),
            (ids[2], LeftOut::Gone),
        ]
    );
    assert_eq!((page.batch.waits, page.batch.changed), (false, 2));
    assert_eq!(page.rows.len(), 2);
    assert_eq!(library.read(ids[3]).draft.vendor, Some(VendorId(2)));
    assert_eq!(library.read(ids[0]).draft.vendor, Some(VendorId(3)));
    assert_eq!(
        library.history(ids[4]),
        ["subscriptions.create", "subscriptions.make_planned_batch"]
    );

    // It is made once, and undone as any other.
    assert!(library.due(today).is_empty());
    assert_eq!(
        refusal(library.make(EDITOR, planned.batch, today)),
        SubscriptionRefusal::BatchNotWaiting
    );
    let undone = library.undo(EDITOR, planned.batch, false).unwrap();
    assert_eq!(undone.changed, [ids[3], ids[4]]);
    assert_eq!(library.read(ids[3]).draft.vendor, Some(VendorId(1)));
}

#[test]
fn a_renewal_waits_and_one_renewed_by_hand_leaves_it() {
    let (library, ids) = five();
    let planned = library.plan(RENEWER, RENEW, &ids[..2], ON).unwrap();
    library
        .write(RENEWER, RENEW, library.picked(&ids[..1]))
        .unwrap();
    let by_hand = library.read(ids[0]);
    let made = library.make(RENEWER, planned.batch, ON).unwrap();
    assert_eq!((made.changed, made.left), (vec![ids[1]], 1));
    assert_eq!(library.read(ids[0]), by_hand);
    let renewed = library.read(ids[1]);
    assert_eq!(renewed.renewed_on, Some(ON));
    assert_eq!(renewed.draft.terms.start, by_hand.draft.terms.start);
}

#[test]
fn a_batch_that_waits_is_called_off_and_never_made() {
    let (library, ids) = five();
    let planned = library.plan(EDITOR, TO_NORTH, &ids, ON).unwrap();
    // What is not made cannot be undone.
    assert_eq!(
        refusal(library.undo(EDITOR, planned.batch, false)),
        SubscriptionRefusal::UnknownBatch
    );
    assert_eq!(library.call_off(EDITOR, planned.batch).unwrap().left, 5);
    assert!(library.due(ON).is_empty());
    assert_eq!(
        refusal(library.make(EDITOR, planned.batch, ON)),
        SubscriptionRefusal::BatchNotWaiting
    );
    assert_eq!(
        refusal(library.call_off(EDITOR, planned.batch)),
        SubscriptionRefusal::BatchNotWaiting
    );
    let page = library.batch(planned.batch);
    assert!(!page.batch.waits && page.batch.undone.is_some());
    assert_eq!(library.read(ids[0]).draft.vendor, Some(VendorId(1)));
}

#[test]
fn a_batch_that_cannot_be_made_is_stopped_with_the_reason() {
    let (library, ids) = five();
    let planned = library.plan(EDITOR, TO_NORTH, &ids, ON).unwrap();
    library.run("UPDATE vendors SET active = 0 WHERE id = 2");
    let refused = refusal(library.make(EDITOR, planned.batch, ON));
    assert_eq!(Stopped::of(&refused), Some(Stopped::Vendor));
    // The writer asks again for the permission of who left it.
    library.run(
        "UPDATE vendors SET active = 1 WHERE id = 2;
         DELETE FROM staff_permissions WHERE staff_id = 2 AND permission = 'edit_subscriptions';",
    );
    assert!(matches!(
        library.make(EDITOR, planned.batch, ON),
        Err(SubscriptionsError::Unavailable(_))
    ));
    let stop = WriteCommand::Subscriptions(SubscriptionCommand::StopPlanned {
        batch: planned.batch,
        why: Stopped::NotAllowed,
        at: at(),
    });
    library.store.submit(stop).unwrap().wait().unwrap();
    let plan = library.batch(planned.batch).batch.plan.unwrap();
    assert_eq!(plan.stopped, Some(Stopped::NotAllowed));
    assert!(plan.waiting.is_empty() && library.due(ON).is_empty());
    assert_eq!(library.read(ids[0]).draft.vendor, Some(VendorId(1)));
}

#[test]
fn only_a_day_to_come_and_something_to_change_wait() {
    let (library, ids) = five();
    for day in [TODAY, date(2026, 12, 13), date(2028, 1, 1)] {
        assert_eq!(
            refusal(library.plan(EDITOR, TO_NORTH, &ids, day)),
            SubscriptionRefusal::BatchDay,
            "{day}"
        );
    }
    let same = SubscriptionChange::Vendor(VendorId(1));
    assert_eq!(
        refusal(library.plan(EDITOR, same, &ids, ON)),
        SubscriptionRefusal::BatchChangesNothing
    );
    let gone = SubscriptionChange::Vendor(VendorId(99));
    assert_eq!(
        refusal(library.plan(EDITOR, gone, &ids, ON)),
        SubscriptionRefusal::UnknownVendor
    );
    assert_eq!(library.count("SELECT count(*) FROM operation_batches"), 0);
}
