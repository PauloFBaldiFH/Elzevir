# Linux D-Bus dependency update

## Goal
Address RUSTSEC-2026-0740 in a separate branch, preserving the Linux tray and desktop behavior and keeping the dependency checks enabled.

## Done
- 962d05e16c recorded the baseline on 08a3c806e2. The root and desktop dependency checks both reported the advisory for zbus 6.9.0. No open PR touched these lockfiles.
- 6206ab7946 updated both lockfiles to zbus and zbus_macros 6.10.0, zbus_utils 6.2.1 and zruntime 0.3.0. In each project the locked tree contains one zbus, 6.10.0. Both cargo-deny runs now pass with the original policies.
- The desktop secret service backend built on Linux. Opening a store on a private D-Bus with no provider returned the expected error. No credentials were accessed.
- Against a private D-Bus and a simulated tray host, the previous and rebuilt binaries registered the 32 by 32 icon, showed the same menu and tooltip in both languages and closed cleanly without creating a library. Without a host, both exited with the expected diagnostic. For a temporary local library, both stopped the real server from the menu and updated the status, menu and icon.
- Formatting passed in both projects, as did the root xtask ci and all 32 focused tests.

## Next
Finish workspace Clippy and the broader run covering library tests, the main binary and the init, status and service tests. Await user approval before opening a ready PR. The circulation changes are on their own branch.

## Decisions and dead ends
The tray uses ksni and the desktop uses the Linux secret service. Both need zbus 6, so use the first patched 6.x version. The desktop still needs zruntime 0.2.5 for secret-service alongside 0.3.0 for zbus. The affected crates are MIT licensed. No changes to manifests, policies, application code or data. This environment lacks GTK and WebKitGTK for the full desktop build.

## How to check
Run `cargo deny --locked check` at the root and `cargo deny --locked --config ../deny.toml check` in desktop. Check `cargo tree --locked -i zbus` in each. From desktop run `cargo build --locked --package zbus-secret-service-keyring-store` on Linux. Run the root tray tests and verify icon registration and shutdown with and without a tray host.
