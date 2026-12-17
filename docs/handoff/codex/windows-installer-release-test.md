# Windows installer release test

## Goal
Check the current bounded release lookup on native Windows without a network call.

## Done
Started at da73bdbe. Main failed on both Windows targets before and after
#1087. All Rust jobs reached the installer step. No open PR overlaps this
test. Reproduced Unexpected release listing with local PowerShell 7.4.19.

689870f2 opened draft #1104. The old script failed its URI assertion.
Changing just the URI showed the missing draft property under strict mode.
The revised release block passes PowerShell 7.4.19 on Linux. All 64 Python
tests pass. The later command probe needs Windows to run the .cmd file.

## Next
Update the fixture to exercise skipping development and draft releases,
run the offline release checks and the Python suite, then remove this file.

## Decisions
Keep the production installer, exact URI assertion and CI requirements.

## Dead ends
The fixture still expects one entry and omits the draft flag.

## How to check
Run tools/test-installers.ps1 on Windows and python3 -m unittest discover
-s tools/tests on Linux. The release block runs in PowerShell Core as well.
