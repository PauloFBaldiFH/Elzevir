# IA12a · Explain circulation rule precedence

## Goal
Show administrators the deciding dimension and the next applicable saved
rule in the current rules table. No further access, decision or write.

## Done
Checked #1161 merged at fc6a81a0, and main a494deed. The four PR
gates passed. A subsequent Windows ARM64 job stopped at Rust cache.
Only #1165 and #1170 share Fluent files in unrelated acquisition sections.
Reviewed Koha::CirculationRules at the locked revision, its tests, the
recorded rules oracle and the native resolver and its consumers.

## Next
Specify and test the screen before implementation. Exercise the rules
recording and downstream circulation suites. Run the workspace checks.

## Decisions
An optional disclosure explains stored values only. Use native resolution
without a provider or patron data. Preserve the effective_rule signature,
ordinary call sites and cost. RuleRow has one constructor and one view.

## Dead ends
None.

## How to check
cargo test --locked -p elzevir --test circulation_rules
cargo test --locked -p elzevir-scenarios --test rules

## Red check after f860998f
The running server returned zero disclosures for two saved loan periods.
Chromium reproduced the missing comparison for a branch rule versus an
exact category and policy. Next implement the native explanation.

## Implementation after 315e8697
Added an optional disclosure and a typed comparison using the ordinary
selector. The oracle comparison checks the next rule on a copied set.
Next run the real server and parity suites, Chromium and workspace checks.
