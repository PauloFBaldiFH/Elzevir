# IA10a closure announcements

## Goal
Offer an editable, localized news suggestion for a confirmed branch closing. The staff preview and save action remain separate.
## Done
Checked 21d4f2e2 and active PRs. IA9c merged as b7e7810e. A subsequent Main run at 4368db8b passed all seven checks, including Windows x86_64 which is still pending on the original run.
e7b5e740 opened #1151. Spec and HTTP regression written for one day and up to 31 consecutive closed days, including exceptions and grant revocation.
77628051 added the contract and HTTP regression. Main returned a blank form with 200 to a news editor lacking calendar access. Added local suggestions and a review safeguard.
## Next
Check the target tests and both browser languages, then workspace and PR checks.
## Decisions
Use the existing new-news GET and form. No changes to router wiring under #1148. Require both calendar and news permissions. Use the local calendar and Fluent, no provider or stored suggestion.
## Dead ends
None.
## How to check
Run `cargo test --locked -p elzevir --test contents_pages` and the workspace gates. Check that preview and cancellation leave the OPAC unchanged.
