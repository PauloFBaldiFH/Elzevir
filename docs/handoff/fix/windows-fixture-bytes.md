Goal: Recover byte-exact Windows CI inputs to validate native panel work.
Done: At f82410364, git archive with core.autocrlf=true produced 461285 bytes instead of 460749 in Cornell items.tsv.
Next: Test the pinned extractor in a fresh checkout, fix the conversion and check every file.
Decisions: Keep existing sample IDs, assertions and workflow gates.
Dead ends: The workspace attributes do not apply to an archive in a separate bare repository.
How to check: Compare the extracted directory to the original tree under both Git line ending settings. Run cargo nextest run --workspace.
74cd9f51a opened the handoff. Ran the real extractor in isolated repositories. 18/31 files changed before, 0/31 after with both core.autocrlf settings. Next run workspace checks.
