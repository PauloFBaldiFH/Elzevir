# Alpha.5 signing key rotation
## Goal
Align the CLI and desktop versions and use Paulo's new updater public key.
## Done
Validated the public key format and ID 92916E004679FEB4. Checked snapshot overlap with #241.
e6770ade2 opened #1283. Updated the key and versions. The three regenerated snapshots and version checks passed.
## Next
Regenerate lockfiles and snapshots. Wait for the owner to configure signing secrets before tagging.
## Decisions
Keep alpha.4 unchanged. Never store signing secrets here.
## Dead ends
The previous key password was lost.
## How to check
Run the panel snapshots, compare the tagged versions and verify signed desktop artifacts.
