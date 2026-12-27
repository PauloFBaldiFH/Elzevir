# R-04: choosing the branches again for a title with many holds

[ADR 0033](../adr/0033-which-branch-pulls-a-hold.md) asks for the time of one recomputation, since it runs in the thread that writes.

- **What was measured:** one title with 200 holds in the queue and 100 Items on the shelf, in three fictional branches, with the choice "one branch pulls".
- **How:** `cargo test --release -p elzevir-store --test holds_to_pull measure -- --ignored --nocapture`, 50 times each, on 2026-12-26, in a cloud container with 4 cores.

| Reading | Median | 95th percentile |
|---|---|---|
| The title is read and nothing changed (no command) | 4.0 ms | 5.5 ms |
| Every hold gets a branch again, and it is written | 5.9 ms | 9.8 ms |

A title of this size is rare, and only the titles that changed are read, every 3 seconds. A checkout that arrives at that moment waits at most for one title.
