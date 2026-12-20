# Rechecking fixed Studio flags with grouped previews

- Goal. Keep fixed yes and no conditions independent of a run parameter and support the grouped preview from #1296.
- Done. Spec in ede609d92. Failing tests in 4573e8aa0 and d5ff5a936. Implemented flags and keyboard editing in eb48dee75 and cb5dd1fe8, visible selection in 756711902. Both Chromium journeys and all 4,777 workspace tests passed before merging #1296 in 0197b4085.
- Done. 3cf8086a8 and ac0fb4a90 passed grouped Chromium checks and the CI browser test.
- Decisions. Keep a single filter tree. Both branches used script version 19 with a one-hour cache. Advance the combined script version.
- Done. Reproduced clippy::too_many_lines at 105 lines in screen. Moved the field dictionary mapping into studio_field. Pinned web Clippy passed.
- Next. Repeat workspace checks and both Chromium journeys.
- Dead ends. GitHub job log storage rejected access, use pinned local toolchain.
- How to check. Run the report tests and e2e/report-studio.mjs. Combine a fixed withdrawal filter and a holding branch parameter, then group by home branch.
