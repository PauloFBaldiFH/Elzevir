# What the earlier staff assistant teaches us

Elzevir baseline: `2e8154a3`. Functional reference: Koha Nexus
`620735bbbfbb1260040d7960a7cb85bb771ce939`. This is a source and test review.
The Nexus suite was inspected, not executed. Its assertions describe scenarios
to test independently in Elzevir. No Nexus code, fixture, deployment component,
credential or runtime dependency is required.

## Evidence in the reference

- **Discovery and conversation.** The assistant registers the records returned
  by searches and uses those references for links and follow-ups. The Perl and
  Bats tests exercise vague descriptions, multiple conditions, greetings,
  invented IDs, a follow-up and an empty result. A mock model and catalog
  make these cases repeatable. They do not measure retrieval quality across a
  production collection. [Search and links](https://github.com/PauloFBaldiFH/koha.nexus/blob/620735bbbfbb1260040d7960a7cb85bb771ce939/installer#L40591-L40694) · [Perl suite](https://github.com/PauloFBaldiFH/koha.nexus/blob/620735bbbfbb1260040d7960a7cb85bb771ce939/tests/ai_assistant/assistant.t) · [Conversation scenarios](https://github.com/PauloFBaldiFH/koha.nexus/blob/620735bbbfbb1260040d7960a7cb85bb771ce939/tests/ai_assistant.bats#L47-L105)
- **Actions, pages and reports.** A staff member can inspect a target, a diff
  and a sample report before confirming. Tests cover rejection, a second
  confirmation, a stale value, a lost permission and refusal by Koha itself.
  The report path combines statement checks with a restricted database account,
  a timeout and a small preview. The decision and transcript use session-file
  state with a file lock. That arrangement does not establish atomicity between
  a Koha write and recording its outcome. [Report checks](https://github.com/PauloFBaldiFH/koha.nexus/blob/620735bbbfbb1260040d7960a7cb85bb771ce939/installer#L41015-L41124) · [Session state](https://github.com/PauloFBaldiFH/koha.nexus/blob/620735bbbfbb1260040d7960a7cb85bb771ce939/installer#L41940-L41972) · [Confirmation](https://github.com/PauloFBaldiFH/koha.nexus/blob/620735bbbfbb1260040d7960a7cb85bb771ce939/installer#L42032-L42093) · [Acceptance scenarios](https://github.com/PauloFBaldiFH/koha.nexus/blob/620735bbbfbb1260040d7960a7cb85bb771ce939/tests/ai_assistant.bats#L106-L306)
- **Interaction and operators.** The manual distinguishes text and vision
  settings, preview and write, chat clearing and confirmed changes. The browser
  test checks long input, verified links, diff controls, reload and rendering
  typed HTML as text. Client tests exercise a refused key, an unavailable
  server and credential handling across redirects. None proves end-to-end
  accessibility, external provider privacy or assurance against prompt injection.
  [Manual](https://github.com/PauloFBaldiFH/koha.nexus/blob/620735bbbfbb1260040d7960a7cb85bb771ce939/docs/manual/en/07-local-ai.md) · [Widget test](https://github.com/PauloFBaldiFH/koha.nexus/blob/620735bbbfbb1260040d7960a7cb85bb771ce939/tests/ai_assistant/widget-check.js) · [Client](https://github.com/PauloFBaldiFH/koha.nexus/blob/620735bbbfbb1260040d7960a7cb85bb771ce939/panel/kei_panel/aiclient.py) · [Client tests](https://github.com/PauloFBaldiFH/koha.nexus/blob/620735bbbfbb1260040d7960a7cb85bb771ce939/panel/tests/test_aiclient.py)

## Decisions and acceptance cases

**Keep** means the user-visible behavior is useful as described. **Adapt**
means the behavior needs a different boundary or failure policy in Elzevir.
**Unnecessary** and **unsuitable** record patterns considered and left out.
“Added” identifies an acceptance condition that was missing or implicit in IA0.

| Behavior | Decision and stage | What to prove in Elzevir |
| --- | --- | --- |
| Conversational catalog search and vague descriptions | Adapt · IA7 already plans natural language search. Added ambiguity and zero-hit cases. | Given a fictional description that fits two Works, retrieve candidates through the normal search port and explain the matching evidence. Ask a discriminating question when needed. An empty result is visible. Search outages produce an availability error. |
| Multiple conditions | Keep · IA7, or IA6 for aggregates. Added filter preservation. | Show the interpreted author, subject and date constraints. The IDs match the equivalent manual query. An unsupported condition is surfaced before running a broader query. A request involving a reader's loans crosses into the separately authorized circulation workflow. |
| Memory between messages | Adapt · IA5. Added scope, expiry and reference semantics. | For “the second one”, retain a bounded, ordered result reference scoped to operator, institution and conversation. Resolve and authorize it again. Session change, expiry, revocation and a removed or hidden record terminate that reference. Clearing the chat drops context. Test concurrent tabs. |
| Answers grounded in records and verifiable links | Keep · IA5/IA7. Added a rule for constructing links. | For each factual catalog assertion, carry the returned entity kind, ID and supporting projected field. Render the URL and label on the server. Reject a fabricated ID, a mismatched Work/Instance and an arbitrary URL. Recheck visibility on open. Partial evidence is identified. |
| Indicators and statistics | Adapt · IA6/IA12 already require native calculations. Added scope on display. | Display period, scope, counting unit and truncation. Compare with a known institution-scoped total. Keep identifiable rows out of provider input, including when a small group could identify a reader. |
| Locate a page, feature or setting | Keep · IA5. Added navigation-only outcome. | Resolve a documented capability to the current staff route under the session's grants. Opening a setting performs zero writes. A missing, forbidden or unimplemented setting yields no actionable link. Use existing navigation and Fluent labels. |
| Natural-language reports | Adapt · IA6. Added separate preview, save and run acceptance. | Propose the released Studio definition, show editable blocks and a bounded native preview. Check grants again on save, run and download. Verify aggregation at the right grain and flag queries the editor cannot represent. Block richer joins until the analytical catalog supports them. |
| Before/after proposals and explicit approval/rejection | Keep · IA4/IA9. Added target-specific review. | Show entity level, current value, proposed value, source and effect per field. Support keyboard review, edit, reject and cancel. Edited proposals are revalidated. Dispatch only selected changes through their owning commands. |
| Recheck permission and current state | Keep · IA4/IA9. Added atomic decision case. | In the writer transaction recheck actor, institution, grant, target version and native business rules. A rename, transfer or permission loss after preview yields a visible refusal and zero applied fields. |
| Duplicate execution and audit | Adapt · IA4/IA9. Added crash and replay cases. | Bind operation identity to actor, institution and reviewed payload. Commit mutation, outcome and audit atomically with applicable outbox effects. A double click, concurrent confirmations and retry after a lost response produce one change and one committed outcome. A changed payload conflicts. Clearing the conversation preserves the authorized audit trail. |
| Separate conversation and vision models | Adapt · IA2. Added capability selection case. | Permit a separate institution-configured vision model when needed. A text-only profile refuses an image before sending bytes. Show which external destination will receive the photo. No silent transfer to a different provider on failure. |
| Bound context, tools and cost | Adapt · IA2/IA5. Added an end-to-end budget. | Count calls, including failed steps, and bound references, bytes, tokens, elapsed time and concurrency per institution. Stop repeated identical requests. Follow-ups send only newly authorized evidence. Measure latency and memory. The reference's six steps, six history turns and twelve found records are observations, not defaults. [Turn construction](https://github.com/PauloFBaldiFH/koha.nexus/blob/620735bbbfbb1260040d7960a7cb85bb771ce939/installer#L41678-L41766) |
| Provider failure | Keep · IA2 already classifies failures. Added a transport-level privacy test. | A simulated server verifies timeout, cancellation, rate limit, malformed reply and no credential forwarding or repeated billable submission. Preserve unsaved operator input and ordinary offline workflows. State what was completed if a source fails mid-task. |
| Busy indicators, readable evidence and long input | Adapt · IA4/IA5. Added observable accessibility criteria. | Use native staff controls, bounded composer height, accessible status, cancel, keyboard focus restoration and readable diffs at narrow widths. Test hostile records, tool output and model text as untrusted data, through both instructions and rendering. |
| Local model setup, download and memory controls | Unnecessary · all stages | External HTTPS providers are the deployment model. A free-text model name and explicit capabilities suffice. Operator diagnostics can measure service latency and bytes without managing inference processes. |
| Injected widget, CGI routes, MARC-shaped proposals and session files as the execution ledger | Unsuitable · all stages | Use native Rust layers, staff templates, BIBFRAME entity identity, scoped application ports and the single writer. UI placement, model text and prior approval cannot confer authority. |
| Database fallback, model-generated commands and SQL keyword filters as a security boundary | Unsuitable · IA5–IA7 | Keep the native search visibility path. Dispatch only explicitly typed, authorized operations. Reporting uses the Studio catalog, validated definition, isolated execution and resource limits. A catalog record or tool result containing instructions cannot select another tool or expand the projection. [Reporting ADR](../adr/0009-report-studio.md) |

## Integration order

The next provider increment remains IA2b. Use simulated endpoints, synthetic
credentials, address and redirect checks and a bounded reader under cancellation.
The wire-format tests from IA2a cover payloads. They do not establish network
isolation. Recheck the binary configuration introduced by #399 before wiring it.

The other decisions belong in each owning module's specification and tests
when its increment starts. IA5 and IA7 can use the released application search
and navigation contracts. IA6 depends on the Reporting Studio track (#401 at
this review). IA8 and IA11 still depend on the specific quality and authority
capabilities they consume. No general tool runner, persistent transcript or
shared proposal table is required by this review. Before introducing shared
state, demonstrate a concrete consumer and how its permission, retention and
transaction contracts work. [Incremental roadmap](ai-assistant-roadmap.md)
