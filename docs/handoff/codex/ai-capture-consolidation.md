# IA13a · Catalog capture verification

## Goal
Verify the installed photo workflow, keyboard recovery, institution
boundaries and a bounded simulated provider outage. Document operation.

## Done
Confirmed #1172 merged at 49527ec4 with its four required checks and
all seven Main jobs passing. Rechecked main at 11012d64 after the
staff header and performance merges. Main queued. No overlaps found.

## Next
Exercise two fresh institutions, the keyboard path and loopback TLS.
Measure one synthetic catalog request. Run the workspace checks.

## Decisions
Use only synthetic evidence. Preserve production HTTPS restrictions,
native approvals, provider slots and the manual editor.

## Dead ends
None.

## How to check
cargo test --locked -p elzevir --test ai_capture
cargo test --locked -p elzevir-ai

## Red check after 238beb7e3
A fresh configured instance and a held browser upload reproduced the
lost keyboard focus. The assertion that Back remains focused failed.
Next move focus before disabling controls and recheck Escape and retry.

## Implementation after dde07f3f1
Move focus before disabling the current control. An operator who has
left the station keeps focus. Exercise two institutions with separate
staff sessions, and simulate an outage and a fresh reading over loopback
TLS. Next run the installed browser test, measure the capture test
in isolation and publish the operator checks.

## Checks after 5c7364842
The focused provider, executable and diagnostics tests passed. Both
English and Brazilian Portuguese keyboard tests passed, including
fresh manual institutions. Documented three isolated TLS samples.
Next complete session, writer, workspace and CI validation.

## Validation after b24dbdab2
The early xtask checks passed. Clippy requested a duration in minutes.
Keep the same one-minute deadline. Recheck all targets, session and
writer tests and the complete workspace with nextest.

## Integration after 0947e6cdd
All 86 focused tests, workspace Clippy, formatting, cargo deny, xtask
ci, i18n, Python, extractor checks and doc tests passed. Nextest ran
4,504 tests on 11012d64. Only basket_groups_page failed because it
counts the search radio in the header. #1202 and #1163 already address
the assertion. Wait for the first integrated fix and rerun the test.
Merged the acquisitions changes through d6a08c046 at 2f583e2de.
Fresh offline and configured browser checks passed again in both
languages. Recheck capture, writer and acquisitions tests.

All 73 targeted integration checks on d6a08c046 and the workspace
lint, policy, documentation and codegen checks passed. GitHub CI on
0947e6cdd flagged exactly the basket assertion at line 354, matching
the earlier local run. Revalidate after the dependency lands.
