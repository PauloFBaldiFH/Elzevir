# T-MED-02: the staff home and the desk's work lists with 100,000 open loans

Item `T-MED-02` of the [evolution roadmap](../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit) is a gate before the hub pages (`W1-5b`): it measures what the pending counts cost with many open loans, and decides which counts a hub page may take as a direct count and which need a prepared reading first. The budget is a 95th percentile below 100 ms per page with 100,000 patrons and 100,000 open loans.

## How it was measured

The test `t_med_02_measure_desk_pending` in `crates/elzevir/tests/patron_search_measure.rs` extends the Pass 3 measurement `p3_measure_staff_pages`. It starts the real server over a library of 100,000 fictional patrons and asks each page 30 times as a signed-in account with the circulation permission. Three libraries are compared: no open loan, 10,000, and 100,000. Half of the loans are overdue. For every 20 loans the library also has one hold waiting for pickup, one hold to pull, and one notice to print. The rows are written straight to the database after the store closes, as a bulk import leaves it, so the planner's statistics describe an empty library.

```sh
cargo test --release -p elzevir --test patron_search_measure t_med_02 -- --ignored --nocapture
```

One run on 2026-12-20, on `main` at `c5e85ec`, release profile, in a cloud container with four cores of an Intel Xeon at 2.30 GHz. Times are whole requests seen by the client on the loopback interface. The test asserts nothing about speed, because machines vary.

## Results

Median and 95th percentile, in milliseconds.

| Page | No open loan | 10,000 open loans | 100,000 open loans |
|---|---|---|---|
| Staff home (three counts) | 0.5 / 0.8 | 7.7 / 10.8 | 68.3 / **91.1** |
| Holds waiting for pickup (500 and 5,000 waiting) | 0.6 / 1.0 | 1.6 / 2.4 | 7.3 / 12.8 |
| Holds to pull (500 and 5,000 in the queue) | 0.3 / 0.6 | 19.9 / 21.9 | 1,433.9 / **2,109.5** |
| Notices to print (500 and 5,000 queued) | 0.3 / 0.5 | 1.4 / 2.5 | 1.3 / 2.2 |
| Transfers to receive (none in transit) | 0.4 / 0.6 | 0.9 / 6.1 | 0.4 / 0.9 |

## What the numbers say

- **The staff home is inside the budget, with almost nothing to spare.** Its cost grows in step with the open loans: ten times the loans, nine times the time. The home makes three counts, and the other two are cheap by themselves (the waiting holds and the notices to print are each one `count(*)`), so the growth is the overdue count. That count reads the due time of every open loan and compares it as a time, because the due time is stored with its zone and text order does not follow it (`crates/elzevir-store/src/pending.rs`). The attribution is by reading the code; the three counts were not timed apart.
- **The pull list is far outside the budget**: 2.1 s with 5,000 holds in the queue, and it grows faster than the queue (ten times the holds, seventy times the time). The list came out empty in the seeded library, which has no circulation rule and was asked with the page's default filter (which of the two empties it was not checked), so the time is that of reading the queue and the Items of the held Instances, not of drawing rows. A likely cause, by reading `crates/elzevir-store/src/holds_to_pull.rs` and not confirmed with a query plan: for each Item the reading asks whether a hold waits on it, and `holds` has no index by Item.
- Holds waiting for pickup and notices to print stay well inside the budget.
- Transfers to receive were not measured under volume: no transfer was seeded. Their number follows the transfers in transit, not the open loans.

## After the fix (migration 217)

The two readings outside the budget were fixed in the lane that owns migrations, right after this measurement.

- **Holds to pull.** The query plan confirmed the cause: for each Item of a held Instance, the question "does a hold wait on this Item?" scanned the whole `holds` table (`SCAN w`), because `holds` had no index by Item. Migration 217 adds `holds_by_item`, and the same question becomes an index search. The reading is otherwise unchanged.
- **Overdue count.** The due time keeps its zone, so text order follows its wall clock and not its instant, but a wall clock can be at most 26 hours away from its instant (jiff's widest offset). The count now takes every loan whose wall clock is more than 26 hours before now as overdue and every loan more than 26 hours after as not yet due, both through the new index `loans_by_due`, and reads and compares as a time only the loans due within those two days. The count is the same as reading every loan: a unit test in `crates/elzevir-store/src/pending.rs` compares both over every quarter hour of six days in seven zones, the two widest offsets included.

The same test, run again on the same container class, with the fix:

| Page | No open loan | 10,000 open loans | 100,000 open loans |
|---|---|---|---|
| Staff home (three counts) | 0.4 / 0.6 | 1.7 / 2.8 | 18.7 / **22.3** |
| Holds waiting for pickup (500 and 5,000 waiting) | 0.4 / 0.5 | 0.9 / 1.5 | 4.5 / 5.4 |
| Holds to pull (500 and 5,000 in the queue) | 0.2 / 0.4 | 0.7 / 0.9 | 5.7 / **6.7** |
| Notices to print (500 and 5,000 queued) | 0.2 / 0.3 | 1.0 / 1.6 | 1.1 / 1.6 |
| Transfers to receive (none in transit) | 0.3 / 0.4 | 0.4 / 1.7 | 0.6 / 4.6 |

Both pages are now well inside the budget. The pull list still came out empty in the seeded library, as before the fix, so these numbers are the cost of reading the queue and the held Instances' Items, not of drawing many rows; a library where thousands of holds can be pulled at once draws one row per Instance, which this test does not measure.

## The list of overdue loans

The desk's list of overdue loans ([specification](../specs/circulation/overdue-list.md)) reads with the count, and the Circulation hub page now makes that count too. The same test, on 2026-12-22, with half of the loans overdue:

| Page | No open loan | 10,000 open loans | 100,000 open loans |
|---|---|---|---|
| Overdue loans, first due first | 0.8 / 1.3 | 3.3 / 8.0 | 24.5 / **26.6** |
| Overdue loans, by title | 0.5 / 1.0 | 6.9 / 10.7 | 61.1 / **68.2** |
| Circulation hub page | 1.0 / 2.4 | 5.3 / 7.8 | 45.7 / **51.2** |
| Staff home | 1.0 / 2.8 | 3.1 / 5.6 | 25.4 / 31.3 |

All are inside the budget. The order by title sorts every overdue loan of the branch before it takes a page, so it grows with them.

## The list of holds to pull, in pages

The runs above drew an empty list. The test now places the holds on the day it runs, inside the days the page opens with, so every title is on the list. On 2026-12-23, on `main` at `a8919de` and with the change below, both on the same machine minutes apart (a cloud container that was two to three times slower that day than on 2026-12-20, so these rows compare with each other and not with the tables above):

| Holds to pull | 500 titles | 5,000 titles |
|---|---|---|
| Before: every title drawn | 48.9 / 83.5 | 632.6 / **788.4** |
| After: 50 titles a page | 3.1 / 3.7 | 32.7 / **40.6** |

Two things cost the time, and both are gone from the first page:

- **Drawing.** The page read and drew one row per title. It now orders every title and reads only the rows of its page ([specification](../specs/circulation/holds-to-pull.md), items 8a and 8b). The total covers the whole list.
- **A search inside a search.** To find the first hold of each Item, the rule looked through the queue again for each one. It now reads the queue once into a map.

The whole list, which a person asks for by name to print it, still draws every title and was not timed apart.

## Without the Items, and without the patrons

The overdue count stopped looking up the Item of each loan, and the waiting requests of patrons stopped reading every patron ([T-MED-05](t-med-05-volume.md), "The overdue count, without the Items"). The same test on 2026-12-23, on `main` at `a8919de` and with the change, both on the same slower machine, so these rows compare with each other and not with the tables above:

| Page | No open loan, before | After | 100,000 open loans, before | After |
|---|---|---|---|---|
| Staff home | 16.7 / 18.1 | 0.9 / 1.5 | 49.8 / **103.9** | 12.6 / **16.9** |
| Circulation hub page | 0.8 / 1.0 | 0.7 / 0.9 | 100.0 / **192.0** | 31.0 / **41.7** |
| Patrons hub page | 16.9 / 19.6 | 0.6 / 0.9 | 38.7 / **100.9** | 4.6 / 7.9 |
| Overdue loans, first due first | 0.6 / 0.8 | 0.6 / 0.7 | 66.6 / 89.7 | 18.2 / 24.6 |
| Overdue loans, by title | 0.6 / 0.8 | 0.6 / 0.7 | 123.2 / **228.0** | 53.3 / 69.8 |

The Circulation hub page also counts the holds to pull, whose list was made faster in a change of its own; both changes were in the tree measured "after".

## What this decides for `W1-5b`

| Pending count | Decision |
|---|---|
| Holds waiting for pickup | Direct count. |
| Notices to print | Direct count. |
| Overdue loans | Direct count, since migration 217 (22 ms for the whole home at 100,000 open loans). Before it, the count needed a prepared reading. |
| Holds to pull | Direct count, since migration 217: counting it is computing the list, which took 7 ms at 5,000 holds in the queue with nothing to pull (2 s before); with 5,000 titles to pull, the whole first page takes 41 ms. |
| Transfers to receive | Direct count, to be confirmed by this same test once transfers are seeded. |

The counts of the other hubs (change requests, import batches in review, authority work lists, late issues, suggestions, late orders) do not grow with the open loans and were not measured here. Each is measured by `W1-5b` when it adds the count, with this test extended.

The pull list being slow at this size was a finding of this measurement; the fix came afterwards, in its own pull request (section "After the fix"). It was not known to the v7.5 audit, which measured the staff pages with no open loan.
