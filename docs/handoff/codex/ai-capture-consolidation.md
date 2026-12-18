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
