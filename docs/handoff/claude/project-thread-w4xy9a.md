# Handoff: assistant stage E1 (decision and specification)

Branch `claude/project-thread-w4xy9a`, started from `main` at `04d978bf`.

## Goal

Record the direction Paulo approved on 2026-12-21 for the AI assistant
before any code, in one pull request of documents only:

- an ADR for one assistant with typed tools (next free number: 0028);
- a new specification, `docs/specs/interface/assistant.md`;
- the 2026-11-16 key decision amended where it is written (interaction
  specification section 17.2, `CLAUDE.md`);
- the older AI roadmap with the approved plan on top and the record of
  the IA0 to IA13 increments below it;
- pointers from the staff guide, the provider format specification and
  doc 03.

Done when the decisions D1 to D6 are recorded with their date,
`cargo xtask ci` passes, and the pull request is open and ready (not a
draft: project rule, Paulo, 2026-12-20 and 2026-12-21).

The approved report is outside the repository. Its decisions:

- D1: stop the line of fixed-phrase increments; one assistant whose model
  picks among typed tools, with Elzevir executing, checking permission and
  drawing the answer.
- D2: the access key may be entered on an administration screen and is
  kept in a protected file on the server; never in the database, never
  returned to the browser; the environment variable keeps precedence; an
  optional lock in the server file turns the screen off.
- D3: bibliographic data may go to the provider; patron data never; the
  conversation is not stored.
- D4: pull request 1514 stays a draft; stage E4 reuses its core.
- D5: a new permission to use the assistant.
- D6: the order of stages E1 to E9, reports after the new Report Studio
  engine, and pull requests that may pass 500 lines because of tests.
- D7 (a trial with a real provider) is decided when E4 arrives.

## Done

- Branch and this file.

## Next

1. Write the ADR.
2. Write the specification.
3. Amend the key decision, the roadmap and the pointers.
4. Run `cargo xtask ci` and fix what it reports.
5. Merge `origin/main`, check that ADR 0028 is still free, delete this
   file in the last commit, open the pull request ready.

## Decisions

- `PRIVACY.md`, `PRIVACY.pt-BR.md` and the connection table of
  `docs/specs/operations/privacy-policy.md` are not changed in this stage.
  Their rule is "only what the code does", and no code changes here. The
  stage that first sends a conversation to a provider (E4) changes them.
- The staff guide `docs/ai-assistant.md` keeps describing what is on
  `main`. It only gains a pointer to the new specification.
- The record of the IA0 to IA13 increments keeps its headings, so links
  from other documents stay valid.
- Pull request 1514 (Codex) is not touched. It edits the staff guide and
  the roadmap; it stays a draft by decision D4.

## Dead ends

None yet.

## How to check

```sh
cargo xtask ci
cargo xtask check-english
cargo xtask check-links
```
