#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Deterministic pull request integration for Elzevir (docs/development/pr-integration.md).

Usage:
  pr-integration.py enable <number>    turn auto-merge on for one pull request
  pr-integration.py hold <number>      turn auto-merge off (draft or `hold` label)
  pr-integration.py advance [--dry-run]
                                       explain blocked pull requests and, when main
                                       requires it, bring the next one up to date
  pr-integration.py overlaps <path>... list the open pull requests that change these
                                       paths (a path ending in / covers its folder)

The script never checks out or runs pull request code: it only reads and writes
pull request metadata through the GitHub API, with the `gh` command that every
GitHub-hosted runner has. GitHub itself enforces the rulesets of `main`: the
required checks, "up to date before merging" when it is on, and conflicts. The
one direct merge below also checks the required checks itself, because a token
of an account that may bypass the rulesets would otherwise not be held to them.

Environment: GH_TOKEN (the token), GITHUB_REPOSITORY (owner/name),
CAN_UPDATE_BRANCHES ("true" when GH_TOKEN is not the workflow's own token, so
that a branch update starts CI), GITHUB_STEP_SUMMARY (optional).
"""

import datetime
import json
import os
import subprocess
import sys

BASE = "main"
HOLD_LABEL = "hold"
MERGE_METHOD = "MERGE"
MARKER = "<!-- elzevir-pr-integration -->"
# Check conclusions that let a required check pass, as GitHub counts them.
PASSING = {"success", "neutral", "skipped"}
# At most this many shared files are named in a conflict comment.
MAX_LISTED_FILES = 20
# A head commit this recent may not have its check runs yet; it still holds the slot.
CI_START_GRACE = datetime.timedelta(minutes=10)
# Status comments are only edited or deleted when one of these wrote them, so a comment
# that merely copies the marker cannot steer the workflow.
TRUSTED_ASSOCIATIONS = {"OWNER", "MEMBER", "COLLABORATOR"}
ACTIONS_BOT = "github-actions[bot]"


def api(path, method="GET", body=None):
    """Calls the REST or GraphQL API through `gh`, returning the decoded JSON (or None)."""
    command = ["gh", "api", "--method", method, path]
    if body is not None:
        command += ["--input", "-"]
    result = subprocess.run(
        command,
        input=json.dumps(body) if body is not None else None,
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode != 0:
        raise ApiError(f"{method} {path}: {result.stdout.strip()} {result.stderr.strip()}")
    return json.loads(result.stdout) if result.stdout.strip() else None


class ApiError(Exception):
    """A GitHub API call failed; the message carries GitHub's answer."""


def pages(path):
    """Reads every page of a list endpoint (`--paginate` can stop after the first page)."""
    separator = "&" if "?" in path else "?"
    page = 1
    while True:
        batch = api(f"{path}{separator}per_page=100&page={page}")
        items = batch.get("check_runs", []) if isinstance(batch, dict) else batch
        yield from items
        if len(items) < 100:
            return
        page += 1


def graphql(query, **variables):
    """Runs one GraphQL mutation; GitHub reports refusals in `errors` with status 200."""
    answer = api("graphql", "POST", {"query": query, "variables": variables})
    errors = (answer or {}).get("errors")
    if errors:
        raise ApiError("; ".join(error.get("message", "") for error in errors))
    return answer


# --- Pure decisions (unit tested in tools/tests/test_pr_integration.py) ---------------


def eligibility(pull, repository):
    """Why a pull request may not take part, or None when it may."""
    if pull["state"] != "open":
        return "it is closed"
    if pull["base"]["ref"] != BASE:
        return f"it targets {pull['base']['ref']}, not {BASE}"
    head_repository = (pull["head"].get("repo") or {}).get("full_name")
    if head_repository != repository:
        return "it comes from a fork, and fork code never gets write access here"
    if pull["draft"]:
        return "it is a draft"
    if any(label["name"] == HOLD_LABEL for label in pull.get("labels", [])):
        return f"it has the `{HOLD_LABEL}` label"
    return None


def required_checks(rules):
    """The required check names, with the app that must report each, from the branch rules."""
    required = {}
    for rule in rules:
        if rule.get("type") != "required_status_checks":
            continue
        for check in rule.get("parameters", {}).get("required_status_checks", []):
            required[check["context"]] = check.get("integration_id")
    return required


def latest_runs(required, runs):
    """The newest run of each required check, from the app the rules name."""
    latest = {}
    for run in runs:
        name = run["name"]
        if name not in required:
            continue
        app = required[name]
        if app is not None and (run.get("app") or {}).get("id") != app:
            continue
        if name not in latest or run["id"] > latest[name]["id"]:
            latest[name] = run
    return latest


def finished_at(required, runs):
    """When the last required check of a commit completed, as ISO text, or None."""
    times = [run.get("completed_at") for run in latest_runs(required, runs).values()]
    return max((time for time in times if time), default=None)


def up_to_date_required(rules):
    """Whether a ruleset requires branches to be up to date with `main` before merging."""
    return any(
        rule.get("parameters", {}).get("strict_required_status_checks_policy", False)
        for rule in rules
        if rule.get("type") == "required_status_checks"
    )


def check_state(required, runs):
    """Sums up the required checks of one commit: passed, failed, running or missing."""
    latest = latest_runs(required, runs)
    failed = sorted(
        name
        for name, run in latest.items()
        if run["status"] == "completed" and run["conclusion"] not in PASSING
    )
    if failed:
        return "failed", failed
    if any(run["status"] != "completed" for run in latest.values()):
        return "running", []
    missing = sorted(set(required) - set(latest))
    if missing:
        # GitHub lists a job that waits for others only once those end, so a check is not
        # missing while a job of the same app still runs on this commit.
        apps = set(required.values())
        if any(
            run["status"] != "completed" and (run.get("app") or {}).get("id") in apps
            for run in runs
        ):
            return "running", []
        return "missing", missing
    return "passed", []


def plan(prs, can_update, strict=True):
    """Chooses at most one branch update and the status note of every pull request.

    Each entry of `prs` has number, behind (bool), mergeable (True, False or None while
    GitHub computes it), checks (state, names), recent (head commit within CI_START_GRACE),
    settling (checks finished within CI_START_GRACE, so auto-merge is about to act) and
    overlap (files changed on both sides).
    Only one pull request runs CI against the current `main` at a time: with "up to date
    before merging", every merge makes the others stale again, so updating them all would
    run CI for results that the next merge throws away. Without that rule (`strict`
    false) a stale branch can merge as it is, so nothing is updated or waited for.
    """
    notes = {}
    for pr in prs:
        state, names = pr["checks"]
        if pr["mergeable"] is False:
            notes[pr["number"]] = conflict_note(pr["overlap"])
        elif state == "failed":
            notes[pr["number"]] = failed_note(names)
        elif state == "missing" and (not pr["behind"] or not strict) and not pr["recent"]:
            notes[pr["number"]] = missing_note(names)
        elif strict and pr["behind"] and not can_update:
            notes[pr["number"]] = behind_note()
        else:
            notes[pr["number"]] = None
    if not strict:
        return None, [], notes
    in_flight = [
        pr["number"]
        for pr in prs
        if not pr["behind"]
        and pr["mergeable"] is not False
        and holds_slot(pr)
    ]
    update = None
    if can_update and not in_flight:
        candidates = [
            pr
            for pr in prs
            if pr["behind"] and pr["mergeable"] is True and pr["checks"][0] != "failed"
        ]
        # Green but stale first (closest to merging), then the oldest pull request.
        candidates.sort(key=lambda pr: (pr["checks"][0] != "passed", pr["number"]))
        if candidates:
            update = candidates[0]["number"]
    return update, in_flight, notes


def holds_slot(pr):
    """A current branch whose CI runs, is about to start, or has just passed and is merging."""
    state = pr["checks"][0]
    return (
        state == "running"
        or (state == "missing" and pr["recent"])
        or (state == "passed" and pr["settling"])
    )


def conflict_note(overlap):
    listed = "\n".join(f"- `{name}`" for name in overlap[:MAX_LISTED_FILES])
    more = len(overlap) - MAX_LISTED_FILES
    if more > 0:
        listed += f"\n- … and {more} more"
    files = (
        f"Files changed both here and on `{BASE}` since this branch started:\n\n{listed}\n\n"
        if overlap
        else ""
    )
    return (
        f"**Merge conflict with `{BASE}`.** GitHub cannot merge this pull request until the "
        "conflict is resolved.\n\n"
        f"{files}"
        "Resolution needs a coding agent or a person: merge the latest `main` into this branch "
        "and follow the conflict resolution rules in `CLAUDE.md` (keep both sides' behavior, "
        "renumber migrations, regenerate generated files, then run every check). Add the "
        f"`{HOLD_LABEL}` label and ask Paulo when the intent of either side is unclear."
    )


def failed_note(names):
    listed = ", ".join(f"`{name}`" for name in names)
    return (
        f"**Required checks failed:** {listed}. Auto-merge stays on and will merge once every "
        "required check passes on the latest commit. Fix the cause; never disable or relax a test."
    )


def missing_note(names):
    listed = ", ".join(f"`{name}`" for name in names)
    return (
        f"**Required checks never started on the latest commit:** {listed}. This happens when "
        "a commit is pushed with the workflow's own token. Push a new commit or merge `main` "
        "into the branch."
    )


def behind_note():
    return (
        f"**Behind `{BASE}`.** The ruleset requires the branch to be up to date before merging, "
        "and this repository has no `PR_INTEGRATION_TOKEN` secret, so the workflow cannot "
        "update branches in a way that starts CI. Merge `main` into the branch or press "
        "\"Update branch\"."
    )


def overlapping(changed, paths):
    """Which open pull requests touch which of `paths`; `changed` maps number to files."""
    def touches(name, path):
        return name.startswith(path) if path.endswith("/") else name == path

    found = {}
    for number, files in sorted(changed.items()):
        shared = sorted(name for name in files if any(touches(name, path) for path in paths))
        if shared:
            found[number] = shared
    return found


def comment_body(note):
    return f"{MARKER}\n{note}\n\n_Automated status from the PR integration workflow._"


# --- Effects ----------------------------------------------------------------------------


def pull(repository, number):
    return api(f"repos/{repository}/pulls/{number}")


def enable(repository, number):
    current = pull(repository, number)
    reason = eligibility(current, repository)
    if reason:
        return f"#{number}: auto-merge not enabled because {reason}."
    if current.get("auto_merge"):
        return f"#{number}: auto-merge is already on."
    try:
        graphql(
            "mutation($id: ID!, $method: PullRequestMergeMethod!, $head: GitObjectID!) {"
            " enablePullRequestAutoMerge(input: {pullRequestId: $id, mergeMethod: $method,"
            " expectedHeadOid: $head}) { clientMutationId } }",
            id=current["node_id"],
            method=MERGE_METHOD,
            head=current["head"]["sha"],
        )
    except ApiError as error:
        # GitHub refuses auto-merge when every requirement is already met ("clean
        # status"); the pull request can then merge now. "Clean" is judged for the
        # token's account, which may bypass the rulesets, so the required checks of
        # this exact commit are checked here as well before merging.
        if "clean status" not in str(error):
            raise
        required = required_checks(api(f"repos/{repository}/rules/branches/{BASE}"))
        head_sha = current["head"]["sha"]
        runs = list(pages(f"repos/{repository}/commits/{head_sha}/check-runs"))
        state, names = check_state(required, runs)
        if state != "passed":
            return f"#{number}: not merged; required checks are {state}: {', '.join(names)}."
        api(
            f"repos/{repository}/pulls/{number}/merge",
            "PUT",
            {"merge_method": MERGE_METHOD.lower(), "sha": current["head"]["sha"]},
        )
        return f"#{number}: every requirement was met, so it was merged now."
    return f"#{number}: auto-merge enabled ({MERGE_METHOD.lower()} commit)."


def hold(repository, number):
    current = pull(repository, number)
    if not current.get("auto_merge"):
        return f"#{number}: auto-merge is already off."
    graphql(
        "mutation($id: ID!) { disablePullRequestAutoMerge(input: {pullRequestId: $id})"
        " { clientMutationId } }",
        id=current["node_id"],
    )
    return f"#{number}: auto-merge turned off."


def overlap(repository, number, head_sha):
    """Files changed both by the pull request and on `main` since the branch point."""
    ours = {item["filename"] for item in pages(f"repos/{repository}/pulls/{number}/files")}
    theirs = api(f"repos/{repository}/compare/{head_sha}...{BASE}")
    return sorted(ours & {item["filename"] for item in theirs.get("files", [])})


def is_recent(timestamp, now):
    updated = datetime.datetime.fromisoformat(timestamp.replace("Z", "+00:00"))
    return now - updated < CI_START_GRACE


def gather(repository):
    now = datetime.datetime.now(datetime.timezone.utc)
    rules = api(f"repos/{repository}/rules/branches/{BASE}")
    required = required_checks(rules)
    prs = []
    for listed in pages(f"repos/{repository}/pulls?state=open&base={BASE}"):
        if eligibility(listed, repository) or not listed.get("auto_merge"):
            continue
        number = listed["number"]
        current = pull(repository, number)
        head_sha = current["head"]["sha"]
        compare = api(f"repos/{repository}/compare/{BASE}...{head_sha}")
        # The commit time, not the pull request's `updated_at`, which every comment moves.
        commit = api(f"repos/{repository}/git/commits/{head_sha}")
        runs = list(pages(f"repos/{repository}/commits/{head_sha}/check-runs"))
        mergeable = current.get("mergeable")
        prs.append(
            {
                "number": number,
                "head_sha": head_sha,
                "behind": compare["behind_by"] > 0,
                "mergeable": mergeable,
                "recent": is_recent(commit["committer"]["date"], now),
                "checks": check_state(required, runs),
                "settling": is_recent(finished_at(required, runs) or "1970-01-01T00:00:00Z", now),
                "overlap": overlap(repository, number, head_sha) if mergeable is False else [],
            }
        )
    return prs, up_to_date_required(rules)


def is_ours(comment):
    login = (comment.get("user") or {}).get("login")
    return login == ACTIONS_BOT or comment.get("author_association") in TRUSTED_ASSOCIATIONS


def set_note(repository, number, note):
    """Keeps one status comment per pull request: edited in place, deleted when clear."""
    existing = [
        comment
        for comment in pages(f"repos/{repository}/issues/{number}/comments")
        if comment["body"].startswith(MARKER) and is_ours(comment)
    ]
    if note is None:
        for comment in existing:
            api(f"repos/{repository}/issues/comments/{comment['id']}", "DELETE")
        return
    body = comment_body(note)
    if not existing:
        api(f"repos/{repository}/issues/{number}/comments", "POST", {"body": body})
    elif existing[0]["body"] != body:
        api(f"repos/{repository}/issues/comments/{existing[0]['id']}", "PATCH", {"body": body})


def advance(repository, can_update, dry_run):
    prs, strict = gather(repository)
    update, in_flight, notes = plan(prs, can_update, strict)
    lines = [f"Pull requests with auto-merge on: {len(prs)}."]
    if in_flight:
        lines.append(f"Waiting for CI of #{', #'.join(map(str, in_flight))} against `{BASE}`.")
    for pr in prs:
        note = notes[pr["number"]]
        if not dry_run:
            set_note(repository, pr["number"], note)
        if note:
            lines.append(f"#{pr['number']}: {note.splitlines()[0]}")
    if update is not None:
        head_sha = next(pr["head_sha"] for pr in prs if pr["number"] == update)
        if not dry_run:
            try:
                api(
                    f"repos/{repository}/pulls/{update}/update-branch",
                    "PUT",
                    {"expected_head_sha": head_sha},
                )
            except ApiError as error:
                # Someone pushed in between, or GitHub found a conflict after all: the next
                # run sees the new state, so this one only reports it.
                lines.append(f"#{update}: branch update refused ({error}).")
                return "\n".join(lines)
        lines.append(f"#{update}: merged `{BASE}` into the branch; CI starts on the new commit.")
    elif not strict:
        lines.append(f"The ruleset does not require branches to be up to date with `{BASE}`.")
    elif not in_flight and not can_update:
        lines.append("Branch updates are off: the PR_INTEGRATION_TOKEN secret is not set.")
    return "\n".join(lines)


def overlaps(repository, paths, own_branch):
    changed = {}
    titles = {}
    for listed in pages(f"repos/{repository}/pulls?state=open&base={BASE}"):
        if listed["head"]["ref"] == own_branch:
            continue
        number = listed["number"]
        titles[number] = f"{listed['title']} ({listed['head']['ref']})"
        changed[number] = {item["filename"] for item in pages(f"repos/{repository}/pulls/{number}/files")}
    found = overlapping(changed, paths)
    if not found:
        return "No open pull request changes these paths."
    return "\n".join(
        f"#{number} {titles[number]}: {', '.join(files)}" for number, files in found.items()
    )


def main(arguments):
    repository = os.environ.get("GITHUB_REPOSITORY", "PauloFBaldiFH/Elzevir")
    if len(arguments) == 2 and arguments[0] in ("enable", "hold") and arguments[1].isdigit():
        action = enable if arguments[0] == "enable" else hold
        report = action(repository, int(arguments[1]))
    elif arguments[:1] == ["overlaps"] and len(arguments) > 1:
        # The current branch's own pull request is not a concurrent change.
        branch = subprocess.run(
            ["git", "branch", "--show-current"], capture_output=True, text=True, check=False
        ).stdout.strip()
        report = overlaps(repository, arguments[1:], branch)
    elif arguments[:1] == ["advance"] and set(arguments[1:]) <= {"--dry-run"}:
        can_update = os.environ.get("CAN_UPDATE_BRANCHES") == "true"
        report = advance(repository, can_update, "--dry-run" in arguments)
    else:
        print(__doc__, file=sys.stderr)
        return 2
    print(report)
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a", encoding="utf-8") as handle:
            handle.write(report + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
