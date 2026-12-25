# Changing many subscriptions at once

> Status: draft, item `W3-21`, part 2, of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [subscriptions](subscriptions.md), [renewal and expiry](renewal-and-expiry.md), [changing many patrons at once](../circulation/patron-batches.md), decision 10 of [ADR 0026](../../adr/0026-undoing-catalog-changes-and-merging-records.md) (one batch component).

A library that changes its vendor has to give the new one to 40 subscriptions, and each January it renews nearly all of them. Today the vendor is an edit of each subscription, and the renewal of several cannot be seen before nor taken back. This item changes many subscriptions in one operation, shows beforehand what will change, and undoes the operation as a whole.

## 1. Behavior

### Choosing

1. **From the list.** The list of subscriptions ([subscriptions](subscriptions.md), item 22) offers "Change or renew these subscriptions" to staff who may edit or renew them. It opens the page of the batch (`/equipe/periodicos/assinaturas/lotes/nova`) with every subscription the search, the library, the vendor and the state found, all ticked, in the order of the list. Staff take the tick off those to leave alone.
2. **From the expiry work list.** "Renew selected" ([renewal and expiry](renewal-and-expiry.md), item 18) opens the preview of the renewal of the ticked ones. It wrote at once before this item; now nothing is renewed before the preview, and there is one way to renew several.
3. A batch takes at most 500 subscriptions, which is one transaction of the writer. A larger list is refused with its count and the advice to narrow the search.

### What changes

4. One thing for each batch, as with patrons:
   - **Renew**: each subscription starts again on its end date and keeps its own length ([renewal and expiry](renewal-and-expiry.md), item 9), with the suggestion of item 10 there when the library asks for it. It needs "Renew subscriptions".
   - **Vendor**: the vendor they are bought through. It needs "Edit subscriptions".
   - **Where new Items go**: the branch, and optionally the shelving place and the collection, which belong to a branch. Left empty, a subscription that was already in the branch keeps its own, and one that comes from another branch is left without, since the former ones are not of the new branch. It needs "Edit subscriptions".
5. **The fund is not among them.** A subscription has no fund here: what it costs, and the fund that pays, are on the order lines that pay for it ([orders](../acquisitions/orders.md), item 25), and a line keeps the fund it was ordered with. The next year's line takes the new fund when it is ordered.

### The preview

6. **Nothing is written before the preview.** It says how many subscriptions change, how many are already right and how many are left alone, and lists them all: those that change with the value before and after, and those left alone with the reason. A renewal is refused to a subscription that is closed, has no end date, has no length, or has an irregular frequency; the other changes only to one that is closed, since nothing more comes for it.
7. The preview and the change decide by the same function.
8. The button repeats the number: "Change 38 subscriptions". With none to change there is no button.
9. **Between the preview and the button** a subscription may change. The button carries the version of each that was shown. When one of them changed or was deleted since, nothing is written, for any of them: the page shows the preview again as it is now and says that it moved (409). Pressing the button twice renews once, for the same reason.

### After it

10. **The batch's page** (`/equipe/periodicos/assinaturas/lotes/{n}`) has the number, the change, who made it, when, and the subscriptions with the value before and after, each with a link. **The list** (`/equipe/periodicos/assinaturas/lotes`) shows the batches, newest first, 50 to a page with the total. Both are linked from the list of subscriptions, for staff who may edit or renew them.
11. **The register** is `operation_batches`, the one of every batch, with the domain `subscriptions`. The values before and after are in `subscription_batch_rows`, which leave with a subscription that is deleted. The numbers are shared by all domains, so the batches of subscriptions may skip some.
12. **History.** The History of each subscription shows that it changed together with others, in a batch, with who and when, and the undoing with the number of the batch. The audit log has one line for each batch and each undoing (`subscriptions.renew_batch`, `subscriptions.change_batch`, `subscriptions.undo_batch`), with every subscription they touched.

### Undoing

13. **Undoing** gives each subscription back what it had: the vendor; the branch, the shelving place and the collection; or the start, the length, the end date and the day of the last renewal. The button repeats the number, and asks for the permission of the change. A batch is undone once.
14. **What changed since stays.** A subscription whose value is no longer the one the batch gave is left as it is, and so is one whose former vendor, branch, shelving place or collection no longer exists. The page says before undoing how many they are, and after it which.
15. **The suggestion of a renewal** is deleted with the undoing while it is still pending. One that was already accepted, refused, ordered or archived stays, as it is somebody's decision.

### Leaving it for a day

> Item `W4-15`, part 2. No table: the batch waits in the register of item 11.

16. **From the preview.** Besides the button that changes now, the preview offers a day: "Leave for this day". The day is after today and at most 366 days ahead. The batch gets its number at once and keeps what each subscription holds of what it changes; those already right or left alone in the preview do not enter. A subscription that moved since the preview refuses it, as in item 9. The renewal of January can be left ready in December.
17. **While it waits** nothing changes. The list and the page of the batch say the day and how many wait, and the page lists them. Whoever has the permission of the change calls it off with one button; it stays in the list, with who and when.
18. **On the day** the task `serials.batches` ([tasks](../operations/tasks.md), item 2) makes it, within the hour, or on the first hour the server is on again. Each subscription is decided again by the function of item 7, on that day. One leaves the batch, and the others change, when:
    - what the batch changes in it is not what it was when the batch was left: someone gave it another vendor or place, or renewed it. Another change, such as an issue received, does not take it out;
    - it was closed, or cannot be renewed any more;
    - it was deleted.
    The page of the batch says which and why, and the run counts them as left out. After it the batch is as any other, with its values before and after, and can be undone.
19. **When it cannot be made.** The batch is made in the name of who left it, so the permission is asked again on the day. Without it, or without the account, nothing changes and the page says so. The same when the vendor is gone or inactive, or the branch, the shelving place, or the collection is gone. It is not tried again: a new batch is.
20. **History.** The audit log has a line when it is left for the day, called off, made, and stopped (`subscriptions.plan_batch`, `subscriptions.call_off_batch`, `subscriptions.make_planned_batch`, `subscriptions.stop_planned_batch`). The History of each subscription shows the change on the day it is made, with who left the batch.

## 2. Origin in Koha

- `serials/subscription-batchedit.pl`, permission `serials.edit_subscription`: subscriptions ticked in the search, a form with vendor, library, location, item type, public and staff notes, whether receiving adds Items, the end date and the additional fields. What is filled is written to all of them, closed ones too. It shows nothing before, keeps no batch and cannot be undone.
- `serials/subscription-renew.pl` (`cud-multi_renew`), from `checkexpiration.pl`: the renewal of several, whose rule is unchanged ([renewal and expiry](renewal-and-expiry.md), item 9).

## 3. Parity

What a renewal gives a subscription is Koha's, proven in [renewal and expiry](renewal-and-expiry.md), item 23, and this item does not change it. The batch itself is not an area of required parity. Exit class N2.

## 4. Edge cases

1. A closed subscription in the middle of the batch: it is left alone with the reason, and the others change.
2. Every subscription is already right, or none can change: no button, and the page says so.
3. No subscription ticked, or no value chosen: refused, with the ticks and the choice kept.
4. The vendor, the branch, the shelving place or the collection of the change is deleted between the preview and the button: nothing is written, and the page says so.
5. A shelving place or a collection of another branch: refused.
6. Two batches over the same subscriptions, and the first is undone: they hold the second's value, so they stay.
7. Two people undo the same batch at once: the second is told that it was already undone.
8. A subscription renewed by a batch and then closed: undoing gives its dates back and leaves it closed.
9. A batch that waits is called off at the moment it is made: one of them happens, and the other is told that it does not wait any more.
10. Two batches wait over the same subscriptions with the same value: the first is made, and the second leaves them all out.

## 5. Deviations

- Koha's batch also writes the item type, the notes, whether receiving adds Items, the end date and the additional fields. Here a batch changes the things that change for many at once, as with patrons; the same note for 40 titles, or the same end date without a renewal, is an edit of each.
- Koha changes closed subscriptions too.
- Koha leaves nothing for a day.

## 6. Tests

1. The rules of items 4 and 6, one by one, by the function that decides.
2. A batch of each kind is written, shown and undone; a stale version writes nothing; what changed since stays; the suggestion of a renewal goes while pending and stays once decided.
3. The pages: from the list and from the work list to the preview, the button, the page of the batch and the undoing, with a closed subscription in the middle; the refusals; the permissions.
4. A batch left for a day: nothing changes before it; on it, a subscription renewed, one closed, and one deleted meanwhile leave with the reason, and one with an issue received changes; a batch whose author lost the permission, or whose vendor is gone, stops; it is made once.
5. In a browser: 40 subscriptions change vendor and are undone, by keyboard and without scripts.
