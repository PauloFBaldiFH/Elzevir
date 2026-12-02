# Milestone E · Internet addresses and publication

The `be79b410` base panel, integrated by PR #304, already allowed to register an address, authorize Cloudflare and test accesses. In “Manage”, the operator found the registration, recovery, connector and domain commands on the same list of shortcuts. Milestone E gives entries to these decisions and keeps the execution by the host's assistant. [Comparative study 08 opportunity](../../operations-panel-roadmap.md) · [Central contract](../../specs/operations/access-addresses.md) · [Registration and recovery protocol](../../specs/operations/broker.md)

## Visual comparison

The images of the base and the delivery were captured from Elzevir running in a temporary institution. The central column reproduces the references of the author.

| Task | Base of Milestone D | Reference | Milestone E |
| --- | --- | --- | --- |
| Find catalog and staff access | ![Previous address tab](before-addresses.png) | ![Proposal 10, addresses and connectivity](10-cloudflare-addresses.png) | ![Observed addresses and publication status in 160×45](addresses-160x45.png) |
| Manage the free address | ![Previous management with shortcuts](before-management.png) | ![Proposal 11, management and recovery](11-cloudflare-manage-subdomain.png) | ![Register and mouse recovery in 80×24](free-subdomain-80x24.png) |
| Request a name | [Previous entry by shortcut g](before-management.png) | ![Proposal 12, name request](12-cloudflare-get-free-subdomain.png) | ![Request form with name subject to approval](request-free-subdomain-80x24.png) |

| Other tasks | Catches of execution |
| --- | --- |
| Use a compact window | [Overview on 80×24](addresses-80x24.png) |
| Preparing publication with the institution's domain | [Own domain path](domain-160x45.png) · [Account authorization](authorize-cloudflare.png) · [Revision of both names and login display](review-domain-80x24.png) |
| Check which endpoints responded | [Catalog and staff HTTP](tests-160x45.png) · [Connector event projection](connector-events.png) |
| Recognizing the failure of an address service query | [Receipt of the assistant in the institution without registration](lookup-without-registration.png) |

## What has been verified

- The script started a dynamic loopback test institution. Click, Tab and Enter reached both paths. Resize between pressing and dropping the mouse button canceled the click. Windows of 80×24, 100×30, 120×30, 160×45, 180×50 and 200×60 were exercised.
- The operator opened the registration, broker settings, recovery, Cloudflate authorization and name configuration. The test cancelled the forms and checked the TOML, absence of receipts and absence of a new public identity or configuration. The publication requires two different names. The tests cover equal names with capital variation and end point.
- The local test consulted the catalog and staff login page on the running server. The panel displayed the two HTTP results and observation time. The interface allows you to see the results, open the events and go through the details without firing a new probe.
- When confirming **Consult registration** in temporary installation without saved identity, the helper produced a single failure receipt. The panel showed the outcome and configuration was preserved. The execution occurred on Linux, with common user. This result does not measure the availability of the external broker.
- The suite exercises the broker's contract with test responses for approval, expiration, refusal, recovery, rotation, and removal of the link. Cloudflare adapter tests cover failure in DNS creation and host separation. Panel tests check the approval links of each route, the absence of the rclone OAuth URL, team password masking, and the unique catalog QR.

## Scope of connectivity evidence

The general public test sends HTTPS requests to the catalog and staff. There is also a staff-only probe. The current contract records the time and HTTP response obtained from the host. A 401 or 403 demonstrates access restriction on that request. A 2xx or 3xx response informs the probe output and does not prove a team login. The assigned name, tunnel configuration, connector status, and HTTPS observation appear with their respective origins.

**Proposal for review.** If the diagnosis needs to point out exactly what stage has failed, extend the receipt with classified DNS results, connection and TLS. This change requires reviewing the probe contract, time limits and compatibility with old observations. Milestone E uses the results that the host already provides.

## Reproduction

The script requires Linux, Python with pyte and Pillow, and DejaVu fonts. To repeat the previous column, use the base executable with `--binary /caminho/elzevir --baseline`. For delivery, run at the root of the repository.

```sh
cargo build --locked -p elzevir --bin elzevir
python3 tools/panel/capture_addresses.py --output /tmp/elzevir-capturas-e
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask ci
cargo nextest run --workspace --locked --run-ignored all --no-fail-fast --test-threads 4
cargo deny check
```

## Validation results

The plant reached the main by PR #306, with the commit `d3522fe1`. The `f34dab8e` revision adjusts the range shown in HTTPS tests and the meaning of 401/403. In this tree, the 1,389 full suite tests passed, including the optional ones, with zero jumps. Formatting, clippy, xtask and deny post passed. The Marcos A-E terminal scripts have also passed. In script C, a concurrent execution searched the editing button during the painting of the screen. The repetition completed the schedule edition and confirmed the policy by IPC. [PR #306](https://github.com/PauloFBaldiFH/Elzevir/pull/306)

## Approval pending

The registration in a public broker, the actual permission of the Cloudflate account, the DNS publication and the access to the catalog from an external network depend on an authorized domain and test account. The evaluation by library staff and the graphical desktop paths, native Windows, WSL and remote SSH client continue in the approval matrix. After the visual and functional review of this milestone, the script follows for first access and other areas in Milestone F.
