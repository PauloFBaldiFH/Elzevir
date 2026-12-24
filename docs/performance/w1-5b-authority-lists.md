# W1-5b: the authority work lists with 100,000 Works

The hub pages of `W1-5b` show a count for each work list of their hub (interface specification, §22 item 19), within the budget that [`T-MED-02`](t-med-02-desk-pending.md) set for a page: a 95th percentile below 100 ms. Before the Authorities hub page took the counts of its three lists, this measurement asked what each list costs as it opens with a large catalog, and what the hub page costs with the count it took.

## How it was measured

The test `w1_5b_measure_authority_lists` in `crates/elzevir/tests/patron_search_measure.rs` starts the real server over two fictional catalogs and asks each page 30 times as a signed-in account with the cataloguing permission. The catalogs have 10,000 and 100,000 Works. Each Work has two contributions over half as many agents as Works, and one subject over a tenth as many subjects. One agent in twenty has no Work, one in fifty has a second agent with the same heading and a date, and one subject in twenty has an authority record with one variant form. The rows are written straight to the database after the store closes, followed by `ANALYZE`.

```sh
cargo test --release -p elzevir --test patron_search_measure w1_5b -- --ignored --nocapture
```

One run on 2026-12-21, on `main` at `e4a906a` with this change, release profile, in a cloud container with four cores of an Intel Xeon at 2.30 GHz. Times are whole requests seen by the client on the loopback interface. The test asserts nothing about speed, because machines vary.

## Results

Median and 95th percentile, in milliseconds.

| Page | 10,000 Works | 100,000 Works |
|---|---|---|
| Duplicate authorities | 9.3 / 10.6 | 102.2 / **107.6** |
| Authorities no Work names | 2.9 / 3.5 | 26.0 / 27.9 |
| Headings to link | 5.9 / 7.8 | 58.6 / 62.5 |
| Authorities hub page, with the count of authorities no Work names | 2.8 / 3.8 | 27.5 / 29.0 |

Before the count, the Authorities hub page answered in 0.3 / 0.7 ms at both sizes.

## What the numbers say

- **All three lists grow in step with the catalog**: ten times the Works, about ten times the time. Each reads every agent and subject with its count of Works, and the duplicates and the links also compare them in memory (`crates/elzevir-store/src/authority_merge.rs`, `authority_linking.rs`).
- **The count of authorities no Work names fits**: the hub page spends the list's own time, 29 ms at 100,000 Works. The Authorities hub page shows it.
- **The other two counts do not fit.** Duplicate authorities alone is over the budget at 100,000 Works, and both together would spend 170 ms. Their lines stay off the hub page until a stored reading keeps their sizes (a table kept by the writer, which is a migration and belongs to the lane that owns them). The lists themselves are unchanged.
- The import batch counts (the operator's authority and patron batches, every operator's staged batches) read the batch directory, not the catalog, and were not measured under volume.

## The counts kept in memory

Since the run above, the duplicate authorities came to be kept in memory until a command that may change them, with the text index of the headings, and the hub page took the counts of the same identifier and of the headings without a record. On 2026-12-23 the test ran again on `main` at `a8919de` and with the change below, both on the same machine (a cloud container two to three times slower that day than on 2026-12-21, so these rows compare with each other and not with the table above). Median and 95th percentile in milliseconds, with 100,000 Works:

| Page | Before | After |
|---|---|---|
| Duplicate authorities | 1.4 / 2.0 | 1.4 / 3.6 |
| Authorities with the same identifier | 2.1 / 2.4 | 1.8 / 3.4 |
| Authorities no Work names | 39.7 / 41.9 | 2.9 / 5.2 |
| Headings without an authority record | 84.8 / **106.6** | 50.4 / 64.4 |
| Headings to link | 77.9 / 97.3 | 0.7 / 1.4 |
| Authorities hub page | 64.4 / **224.3** | 1.9 / 159.2 |
| Authorities hub page right after a change | not run | 155 / 167 (slowest) |

- **Duplicate authorities needed nothing**: the slow list of the first run is already gone on `main`.
- **The other counts now stay in memory the same way** (`until_changed` in `crates/elzevir-store/src/authorities.rs`): the authorities no Work names, the number of headings without a record, and the plan of links. A command of the circulation desk does not clear them, and any other does. No migration was needed, because a stored table would hold what the memory already answers.
- **The hub page shows the headings to link too**, and reads its counts at the same time instead of one after the other.
- **What is still over the budget:** the first opening of the hub page after a change in the catalog, 155 ms with 100,000 Works (16 ms with 10,000). The 95th percentile of the hub page above, 159 ms, is that opening too: the first ones of the run read everything. Before the change, every opening paid for the counts.
