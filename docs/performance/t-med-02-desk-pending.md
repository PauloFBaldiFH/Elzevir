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

## What this decides for `W1-5b`

| Pending count | Decision |
|---|---|
| Holds waiting for pickup | Direct count. |
| Notices to print | Direct count. |
| Overdue loans | Stays on the home as it is. It needs a **prepared reading** before any page adds to its cost or repeats it: a hub page that shows it together with other counts would pass 100 ms at this size. The form of the prepared reading (for instance, the due instant stored beside the due time so that the database can compare it) is for the item that builds it; a migration belongs to the lane that owns migrations. |
| Holds to pull | **Not a direct count.** Counting it is computing the list, at 2 s. It enters a hub page only after a prepared reading, and the list itself needs the same work to meet the budget. |
| Transfers to receive | Direct count, to be confirmed by this same test once transfers are seeded. |

The counts of the other hubs (change requests, import batches in review, authority work lists, late issues, suggestions, late orders) do not grow with the open loans and were not measured here. Each is measured by `W1-5b` when it adds the count, with this test extended.

The pull list being slow at this size is a finding of this measurement, not a change it makes. It was not known to the v7.5 audit, which measured the staff pages with no open loan.
