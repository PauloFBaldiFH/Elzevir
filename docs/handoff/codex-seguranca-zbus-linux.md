# Linux D-Bus dependency update

## Goal
Address RUSTSEC-2026-0740 in a separate branch, preserving the Linux tray and desktop behavior and keeping the dependency checks enabled.

## Done
Started at 08a3c806e2. Both the root workspace and the desktop window lock zbus 6.9.0. The repository's dependency checks reproduced the advisory on both before any update. No open PR touches these lockfiles.

## Next
Resolve the smallest supported update using Cargo, verify both graphs, test the Linux paths and run the repository checks. Await user approval before opening a ready PR. The circulation changes are on their own branch.

## Decisions and dead ends
No change to permissions, user data, policies, application behavior or the database. The tray uses ksni and the desktop uses the Linux secret service. Both need zbus 6. No exception to deny.toml.

## How to check
Run `cargo deny check` at the root and `cargo deny --config ../deny.toml check` in desktop. Check `cargo tree --locked -i zbus` in each and run the tray tests.
