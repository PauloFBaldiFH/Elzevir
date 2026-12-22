#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Keeps one issue open while the full run of `main` fails (docs/development/pr-integration.md).

Usage: main-failure-issue.py

Runs as the last job of `main.yml`. Pull requests are tested on Linux x86_64 only, so a
failure on another platform shows after the merge, where nobody has to look. When a job
of the run failed, this opens an issue that names the jobs and the failed tests, or
brings the open one up to date and comments on it when something new failed. When every
job passed, it closes the issue. A run that was cancelled proves nothing either way.

It reads job results and logs and writes issues through the `gh` command. It never
touches code, pull requests, or merges.

Environment: GH_TOKEN, GITHUB_REPOSITORY, GITHUB_RUN_ID, GITHUB_SHA,
GITHUB_STEP_SUMMARY (optional).
"""

import json
import os
import re
import subprocess
import sys

TITLE = "The full test run of main is failing"
MARKER = "<!-- elzevir-main-failure -->"
STATE = re.compile(r"<!-- failures: (\[.*\]) -->")
AUTHOR = "github-actions[bot]"
FAILED = {"failure", "timed_out", "startup_failure"}
# At most this many failed tests of one job are named; the log has the rest.
MAX_TESTS = 20
# A line of cargo-nextest: "FAIL [   4.256s] ( 743/5319) crate::binary test::name".
TEST = re.compile(r"\b(?:FAIL|TIMEOUT|SIG[A-Z]+|ABORT) \[ *[\d.]+s\] (?:\([ \d/]+\) )?([\w:/-]+ [\w:]+)\s*$")


class ApiError(Exception):
    """A GitHub API call failed; the message carries GitHub's answer."""


def gh(path, method="GET", body=None):
    """The text GitHub answers to one REST call."""
    command = ["gh", "api", "--method", method, path]
    if body is not None:
        command += ["--input", "-"]
    result = subprocess.run(
        command,
        input=json.dumps(body) if body is not None else None,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    if result.returncode != 0:
        raise ApiError(f"{method} {path}: {result.stderr.strip()}")
    return result.stdout


# --- Pure decisions (unit tested in tools/tests/test_main_failure_issue.py) -----------


def verdict(jobs):
    """("failed", jobs), ("passed", []) or ("unknown", []) for the finished jobs of a run."""
    finished = [job for job in jobs if job["status"] == "completed"]
    failed = [job for job in finished if job["conclusion"] in FAILED]
    if failed:
        return "failed", failed
    if finished and all(job["conclusion"] in ("success", "skipped") for job in finished):
        return "passed", []
    return "unknown", []


def failed_tests(log):
    """The names of the tests a job log reports as failed, once each, in order."""
    found = (TEST.search(line) for line in log.splitlines())
    return list(dict.fromkeys(match.group(1) for match in found if match))


def failures(named):
    """What failed, as flat text: `job` alone, or `job: test` for each failed test."""
    flat = []
    for job, tests in named:
        flat += [f"{job['name']}: {test}" for test in tests] or [job["name"]]
    return flat


def recorded(body):
    """The failures an issue body was last written with."""
    match = STATE.search(body or "")
    try:
        return json.loads(match.group(1)) if match else []
    except ValueError:
        return []


def describe(repository, run, sha, last_green, named):
    """The body of the issue for the run that just failed."""
    lines = [
        MARKER,
        f"<!-- failures: {json.dumps(failures(named))} -->",
        f"The [latest full run](https://github.com/{repository}/actions/runs/{run}) of `main`, "
        f"at {sha}, failed. Pull requests run on Linux x86_64 only, so they still merge.",
        "",
    ]
    for job, tests in named:
        lines.append(f"- [{job['name']}]({job['html_url']})")
        lines += [f"  - `{test}`" for test in tests[:MAX_TESTS]]
        if len(tests) > MAX_TESTS:
            lines.append(f"  - and {len(tests) - MAX_TESTS} more, in the log")
        if not tests:
            lines.append("  - no failed test in the log: see which step stopped")
    lines.append("")
    if last_green:
        lines.append(
            f"Look at every merge [since the last run that passed]"
            f"(https://github.com/{repository}/compare/{last_green}...{sha}), not only at the last one."
        )
    lines.append("This issue closes by itself when a full run passes.")
    return "\n".join(lines)


def open_issue(issues):
    """The issue this script keeps, if one is open. A copy of the marker does not count."""
    for issue in issues:
        if (
            "pull_request" not in issue
            and (issue.get("user") or {}).get("login") == AUTHOR
            and MARKER in (issue.get("body") or "")
        ):
            return issue
    return None


def news(before, now):
    """The comment for failures the issue did not have yet, or None."""
    new = [failure for failure in now if failure not in before]
    if not new:
        return None
    shown = "\n".join(f"- `{failure}`" for failure in new[:MAX_TESTS])
    more = len(new) - MAX_TESTS
    return f"New in the latest run:\n\n{shown}" + (f"\n- and {more} more" if more > 0 else "")


# --- GitHub ---------------------------------------------------------------------------


def report(repository, run, sha, call=gh):
    """Opens, updates or closes the issue for one run, and says what it did."""
    base = f"repos/{repository}"
    jobs = json.loads(call(f"{base}/actions/runs/{run}/jobs?filter=latest&per_page=100"))["jobs"]
    state, failed = verdict(jobs)
    if state == "unknown":
        return "The run neither passed nor failed; the issue stays as it is."
    issues = json.loads(call(f"{base}/issues?state=open&creator={AUTHOR}&per_page=100"))
    issue = open_issue(issues)
    link = f"https://github.com/{repository}/actions/runs/{run}"
    if state == "passed":
        if issue is None:
            return "The run passed."
        path = f"{base}/issues/{issue['number']}"
        call(f"{path}/comments", "POST", {"body": f"The [full run]({link}) at {sha} passed."})
        call(path, "PATCH", {"state": "closed", "state_reason": "completed"})
        return f"The run passed; closed #{issue['number']}."
    named = [(job, failed_tests(log(base, job, call))) for job in failed]
    body = describe(repository, run, sha, last_green(base, call), named)
    if issue is None:
        made = json.loads(call(f"{base}/issues", "POST", {"title": TITLE, "body": body}))
        return f"The run failed; opened #{made['number']}."
    path = f"{base}/issues/{issue['number']}"
    call(path, "PATCH", {"body": body})
    comment = news(recorded(issue["body"]), failures(named))
    if comment:
        call(f"{path}/comments", "POST", {"body": comment})
    return f"The run failed; updated #{issue['number']}."


def log(base, job, call):
    """The log of a job, or nothing: the notice matters more than the test names."""
    try:
        return call(f"{base}/actions/jobs/{job['id']}/logs")
    except ApiError as error:
        print(error, file=sys.stderr)
        return ""


def last_green(base, call):
    """The commit of the newest full run that passed, or None."""
    path = f"{base}/actions/workflows/main.yml/runs?branch=main&status=success&per_page=1"
    runs = json.loads(call(path))["workflow_runs"]
    return runs[0]["head_sha"] if runs else None


def main():
    said = report(
        os.environ["GITHUB_REPOSITORY"], os.environ["GITHUB_RUN_ID"], os.environ["GITHUB_SHA"]
    )
    print(said)
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a", encoding="utf-8") as handle:
            handle.write(said + "\n")


if __name__ == "__main__":
    main()
