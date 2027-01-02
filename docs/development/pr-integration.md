# Pull request integration

How pull requests reach `main` when several coding agents and people work at the
same time. The rules for agents are in [`CLAUDE.md`](../../CLAUDE.md), section
"Concurrent work and integration". This document explains the automation behind
them and the decisions it rests on.

## Two layers

| Layer | Who | What it does | What it never does |
|---|---|---|---|
| Deterministic | GitHub Actions ([`pr-integration.yml`](../../.github/workflows/pr-integration.yml), [`tools/pr-integration.py`](../../tools/pr-integration.py)) | Turns auto-merge on, keeps one branch at a time up to date with `main`, and explains blocked pull requests in one comment | Resolve a conflict, change code, run pull request code, retry failing CI, or merge anything the rulesets refuse |
| Semantic | A coding agent (or a person) | Prevents conflicts while planning, and resolves the conflicts that happen by reading the intent of both sides | Push to `main`, bypass a ruleset, or guess when intent is unclear |

## What the rulesets already guarantee

The rulesets of `main` require a pull request, forbid deletion and force pushes, and
require four checks. "Up to date before merging"
(`strict_required_status_checks_policy`) is a choice of the maintainer, and the
workflow reads it on every run (it was turned off on 2026-12-11). All four checks are
jobs of the fast, Ubuntu-only pull request workflow ([`ci.yml`](../../.github/workflows/ci.yml)):

- `fmt, clippy, layers, file size, deny`
- `Koha extraction is up to date`
- `browser smoke test`
- `test (linux-x86_64)`

Two of them run in parts, side by side, on machines of their own:

- `test (linux-x86_64)`: the crate `elzevir`, which holds about three quarters of the test
  time, in two slices (`test part (elzevir 1 of 2)` and so on), and every other crate in
  `test part (other crates)`. Each test is in exactly one part, and a new crate goes to
  the last one by itself.
- `browser smoke test`: `browser part 1 of 3` and so on. In `ci.yml`, `if: matrix.part == n`
  puts a check in one part. A new check should name the part that takes the least time; one
  without the line runs in all three, which is slower but leaves nothing out.

The required check starts when its parts end and passes only when all of them passed. Until
then GitHub does not list it, so the status comment counts it as running while a part
still runs.

A fifth check, `desktop window` ([`desktop.yml`](../../.github/workflows/desktop.yml)), is
made to be required too (Paulo, 2026-12-31), and is once the ruleset lists it. A pull
request that touches the desktop window passes it only when Clippy and the tests of the
window passed on Linux and Windows. On any other pull request it passes at once, without
a Windows machine. The workflow therefore starts on every pull request: with a `paths`
filter it would not start, and GitHub would wait forever for the check.

The tests on Linux ARM64, Windows x86_64 and Windows ARM64, the desktop window on
macOS, release builds and packages run after the merge
([`main.yml`](../../.github/workflows/main.yml), `desktop.yml`, `desktop-bundle.yml`,
`release.yml`) and do not block merges. A failure there shows on the commit in `main`
and is fixed with a new pull request. On Windows the tests run in two slices, each on a
machine of its own, because GitHub ends a job after six hours.

The tests of the server on Windows stay out of the required checks (Paulo, 2026-12-21):
they take about 40 minutes against 29 on Linux, and their runners add to the queue of
every pull request.
What let failures last was that nobody saw them. So the last job of `main.yml`
([`tools/main-failure-issue.py`](../../tools/main-failure-issue.py)) keeps one issue
open while the full run fails. The issue names the failed jobs and tests and links the
merges since the last run that passed. A later failing run updates it, and comments only
when something new failed. A run that passes closes it, and a cancelled run changes
nothing. The notice covers `main.yml` only, not the desktop, release or fuzz workflows.

With the strict policy on, a pull request can only merge when its last CI run tested
exactly the result of merging it into the current `main`. A merge then never
invalidates a CI result silently; it makes the other pull requests stale, and they must
run CI again, one at a time (the `advance` job). With it off, a pull request merges with
the CI result of its own branch: faster, but two pull requests that pass on their own
can break `main` together (a semantic conflict). `main.yml` then catches it after the
merge, and the fix is a new pull request. `main.yml` runs one commit at a time and skips
the merges in between, so when it turns red, look at every merge since its last green
run, not only at the last one. That is why the semantic conflict rules in
`CLAUDE.md` matter more when the policy is off.

## The workflow

**`auto-merge` job** (event `pull_request`: opened, reopened, ready for review,
converted to draft, `hold` label added or removed). For a pull request from a branch of
this repository to `main` that is not a draft and has no `hold` label, it turns
auto-merge on with a merge commit, pinned to the head commit it saw. When GitHub
refuses because every requirement is already met ("clean status"), it reads the
required checks of that head commit itself and merges it, pinned, only when all of them
passed. GitHub judges "clean" for the token's account, and an account that may bypass
the rulesets would otherwise not be held to them. Converting to draft or
adding `hold` turns auto-merge off. A synchronize event does not turn it back on, so
when a person turns auto-merge off by hand, it stays off. Pull requests that were open
before the workflow existed get it with "Run workflow" and their number.

**`advance` job** (events: push to `main`, a finished CI run, every 30 minutes, or
"Run workflow" without a number). It looks at every pull request with auto-merge on.
When the ruleset requires branches to be up to date, it:

1. When a pull request that is up to date with `main` is running CI, just passed it, or
   was updated in the last 10 minutes and its checks are about to start, it waits: that
   pull request merges next, and updating others now would waste CI that the merge
   throws away.
2. Otherwise it merges `main` into one stale branch (the GitHub "Update branch" button,
   with the head commit pinned): first a branch whose checks passed, then the oldest.
   It never updates a branch with conflicts, failed checks, or mergeability that GitHub
   is still computing.
Whatever that setting, it keeps one status comment on each blocked pull request (conflict with the files
   changed on both sides, failed checks, checks that never started), edits it when the
state changes, and deletes it when the pull request is clear. It never closes a pull
request.

There is no loop: `advance` updates at most one branch per run, the update starts one CI
run, and only the end of that run, or a merge, starts `advance` again. A branch is only
updated again after `main` moves.

**Safety.** No job checks out or runs pull request code. The only checkout is of `main`,
for the script, with credentials not persisted, so the script that runs is always the
one on `main`. The job uses `pull_request`, not `pull_request_target`: GitHub blocks
`pull_request_target` by default in public repositories since 2026-12-02, and every run
of it here failed at startup
([GitHub changelog](https://github.blog/changelog/2026-11-02-pull_request_target-blocked-by-default-december-2)).
With `pull_request`, the workflow file of the pull request runs, which only people with
write access can change on a branch of this repository; fork pull requests get a
read-only token and no secrets, and the job condition and the script skip them. Permissions are
granted per job: `contents: write` and `pull-requests: write` (and `checks: read` for
`advance`), nothing at the workflow level. Status comments are only edited or deleted
when the workflow's bot or a repository collaborator wrote them.

## The token, and why it matters

GitHub starts no workflow for events caused by the workflow's own `GITHUB_TOKEN`. Two
consequences:

- A branch update made with it starts no CI, so the required checks never report and
  the pull request can never merge.
- A merge made by auto-merge that this token turned on starts no `push` run on `main`,
  so CI on `main` (which also refreshes the Rust build cache that pull requests reuse)
  and the next `advance` would not run until the 30-minute schedule.

So the workflow reads an optional repository secret, `PR_INTEGRATION_TOKEN`. With it,
auto-merge, branch updates and merges act as that account and start CI normally. Without
it, the workflow still turns auto-merge on, but it does not update branches: it notes in
the comment that the branch is behind, and the agent or person updates it.

Without the secret, merges done by auto-merge that the workflow turned on start no
`main.yml` run, so the other platforms and the build cache of `main` are skipped until
the next merge made by a person or an agent.

Recommended secret: a fine-grained personal access token of a maintainer, restricted to
this repository, with "Contents: read and write" and "Pull requests: read and write", and
an expiry date. Auto-merge never bypasses the rulesets, and the one direct merge checks
the required checks itself. Still, when a ruleset lets administrators bypass it, an
administrator's token could merge past the checks through any other path, so remove
that bypass, or use a token of an account without it, before adding the secret. A GitHub App token is
the cleaner long-term option but needs an extra action and an App; it can replace the
secret later without changing the script.

## Merge queue

GitHub's merge queue would replace the `advance` job (it tests pull requests in order
against the queue and merges them without the up-to-date dance). It is not available
here: GitHub offers it for public repositories owned by an organization, and for private
repositories of organizations on Enterprise Cloud
([GitHub Docs](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/merging-a-pull-request-with-a-merge-queue)).
This repository belongs to a personal account. If it moves to an organization, enable
the queue on the ruleset, add `merge_group` to the `on:` list of `ci.yml`, and remove the
`advance` job.

## Migration numbers

Migrations are the ordered `MIGRATIONS` list in `crates/elzevir-store/src/schema.rs`;
migration `n` is the `n`th entry and moves `PRAGMA user_version` from `n - 1` to `n`.
Every migration also touches lists that grow at one end: the `*_VERSION` constants, the
digest exclusion list in `digest.rs`, the "Undo migrations" header and the `DROP`
statements of `tests/data/rewind_*.sql`, and tests that set `PRAGMA user_version`. Two
pull requests that each add a migration therefore always conflict, and the one that
merges second must renumber.

Timestamp names (for example `20261210_1530_suggestion_costs`) were evaluated. They
would end the renumbering, but they need a ledger table instead of `user_version`, a
mapping for every database and backup already at a numbered version, and a rule for
the Rust data migrations that run at fixed positions. The list in `schema.rs` and the
rewind files would still conflict textually, because both pull requests still append
at the same place. That is an architectural change with its own ADR, not part of this
workflow, so for now numbering stays sequential and the renumbering is a fixed recipe
(in `CLAUDE.md`). The order of migrations that have not reached `main` carries no
meaning: only merged migrations can be in a released database.
