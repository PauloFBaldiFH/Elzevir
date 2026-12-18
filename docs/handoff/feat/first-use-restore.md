# Restore on first use

## Goal

Guide a personal operator from an empty default destination to the existing stopped restore page. No automatic service start or replacement.

## Done

Checked main at cada29fb8. The restore worker requires an existing database, configuration and lock. The current inspection only offers ordinary setup. Checked #241 for overlap. Its launcher and administrator changes are independent.

The disposable 80x24 first-use exercise stops at the missing backup entry. Added a compact bilingual rendering test and a complete first-use restore scenario with sign-in.

The rendering check reproduced the missing link on 29727e799 and now passes. The guide uses the normal wizard with an empty profile and a separate, stopped restore page. Added checks for ineligible installations.

On 1da5dcf79 the new destination rejected a truncated archive, then restored the complete archive and accepted the original account after explicit startup. With a slow resize the details click hit the previous layout. Wait for the wide button separately from its matching heading.

The SSH and local exercises passed the restore and the original administrator sign-in. Both generic validation messages wrongly mentioned a key even for a truncated Zstandard file. Explain that no data was restored and keep the three specific key failures.

## Next

Run the restore terminal exercise and the panel and workspace checks and remove this file.

## Decisions

Reuse initialization, reinspection and the existing restore review. Keep managed and incomplete installations out of this route.

## Dead ends

Do not bypass the lock or synthesize a temporary password.

## How to check

Run cargo test --locked -p elzevir-panel and the first-use and restore terminal checks. Verify that cancellation is harmless, that the new library stays stopped, and that only a separate confirmation can replace it.
