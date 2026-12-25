# Handoff: lane 41 (W4-01 choice, then W4-18 and W4-19)

- **Goal (this pull request):** the number of holds for each Item past which a queue is long becomes a policy choice (`circulation.holds.holds_per_item`).
- **Next:** checks, then the migration number from the lanes' queue, then open the pull request ready.
- **How to check:** `cargo test -p elzevir --test waiting_holds hold_queue`, `cargo xtask ci`.
