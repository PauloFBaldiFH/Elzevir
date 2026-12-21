# Restore test input after the sample move
## Goal
Supply the original tests with the unchanged samples from Elzevir-Misc.
## Done
Clippy on 4286a2c72 with #1390 failed to compile import_preview.rs. The original Elzevir tree matches the samples at 9ffe6e6f in Elzevir-Misc. No workflow overlaps found.
## Next
Verify retrieval and CI.
## Decisions
Pin by commit and check tree identity. Keep test data out of the application repository.
## Dead ends
The first documented Misc revision has a different tree.
## How to check
Run the retrieval script and cargo test --locked -p elzevir-store --test import_preview.
