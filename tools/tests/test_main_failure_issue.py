# SPDX-License-Identifier: GPL-3.0-or-later
"""One issue is open while the full run of main fails, and closed when it passes."""
import importlib.util
import json
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("main_failure", ROOT / "tools" / "main-failure-issue.py")
notice = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(notice)

REPOSITORY = "owner/elzevir"
LOG = """\
2026-12-21T23:33:05.1Z         PASS [   1.403s] (  36/5285) elzevir::authority_suggestions a_failing_index_fails_the_list
2026-12-21T23:33:06.4Z         FAIL [  24.429s] ( 446/5312) elzevir::patron_boundary only_marked_staff_pages_show_a_patron
2026-12-21T23:33:07.4Z      TIMEOUT [  60.001s] ( 447/5312) elzevir::bin/elzevir backup_cli::tests::a_slow_one
2026-12-21T23:47:13.7Z      Summary [1134.893s] 5312 tests run: 5310 passed (1 slow), 1 failed, 1 timed out
2026-12-21T23:47:13.7Z         FAIL [  24.429s] ( 446/5312) elzevir::patron_boundary only_marked_staff_pages_show_a_patron
"""
FIRST = "elzevir::patron_boundary only_marked_staff_pages_show_a_patron"
SECOND = "elzevir::bin/elzevir backup_cli::tests::a_slow_one"


def job(name, conclusion="success", status="completed", identifier=7):
    return {"id": identifier, "name": name, "status": status, "conclusion": conclusion, "html_url": "https://example.invalid/job"}


def issue(body, author=notice.AUTHOR, **more):
    return {"number": 12, "body": body, "user": {"login": author}, **more}


class GitHub:
    """Answers the calls the script makes and keeps what it writes."""

    def __init__(self, jobs, issues=(), log=LOG):
        self.jobs, self.issues, self.log, self.writes = jobs, list(issues), log, []

    def __call__(self, path, method="GET", body=None):
        if method != "GET":
            self.writes.append((method, path.removeprefix(f"repos/{REPOSITORY}/"), body))
            return json.dumps({"number": 12})
        if path.endswith("/logs"):
            if self.log is None:
                raise notice.ApiError("log expired")
            return self.log
        if "/jobs?" in path:
            return json.dumps({"jobs": self.jobs})
        if "/issues?" in path:
            return json.dumps(self.issues)
        return json.dumps({"workflow_runs": [{"head_sha": "aaa"}]})

    def report(self):
        return notice.report(REPOSITORY, "99", "bbb", self)


class MainFailureIssue(unittest.TestCase):
    def test_failed_tests_are_named_once_and_passing_ones_are_not(self):
        self.assertEqual(notice.failed_tests(LOG), [FIRST, SECOND])

    def test_the_first_failure_opens_an_issue_with_what_failed_and_where_to_look(self):
        github = GitHub([job("test (windows-x86_64)", "failure"), job("test (linux-arm64)")])
        self.assertEqual(github.report(), "The run failed; opened #12.")
        ((method, path, body),) = github.writes
        self.assertEqual((method, path, body["title"]), ("POST", "issues", notice.TITLE))
        for text in ("test (windows-x86_64)", f"`{FIRST}`", "/actions/runs/99", "/compare/aaa...bbb"):
            self.assertIn(text, body["body"])
        self.assertNotIn("linux-arm64", body["body"])
        self.assertEqual(len(notice.recorded(body["body"])), 2)

    def test_the_same_failure_again_updates_the_issue_without_a_comment(self):
        failing = [job("test (windows-x86_64)", "failure")]
        first = GitHub(failing)
        first.report()
        again = GitHub(failing, [issue(first.writes[0][2]["body"])])
        self.assertEqual(again.report(), "The run failed; updated #12.")
        self.assertEqual([write[:2] for write in again.writes], [("PATCH", "issues/12")])

    def test_a_new_failure_is_commented_on_the_open_issue(self):
        known = notice.describe(REPOSITORY, "98", "aab", None, [(job("test (windows-x86_64)"), [FIRST])])
        github = GitHub([job("test (windows-x86_64)", "failure")], [issue(known)])
        github.report()
        comment = github.writes[1][2]["body"]
        self.assertIn(SECOND, comment)
        self.assertNotIn(FIRST, comment)

    def test_a_run_that_passes_closes_the_issue(self):
        github = GitHub([job("test (windows-x86_64)"), job("other", "skipped")], [issue(notice.MARKER)])
        self.assertEqual(github.report(), "The run passed; closed #12.")
        self.assertEqual(github.writes[-1][2]["state"], "closed")
        self.assertEqual(GitHub([job("test")]).report(), "The run passed.")

    def test_a_cancelled_run_changes_nothing(self):
        github = GitHub([job("a"), job("b", "cancelled")], [issue(notice.MARKER)])
        github.report()
        self.assertEqual(github.writes, [])

    def test_the_job_that_reports_is_still_running_and_does_not_count(self):
        running = job("report", None, "in_progress")
        self.assertEqual(notice.verdict([job("a"), running])[0], "passed")
        self.assertEqual(notice.verdict([running])[0], "unknown")

    def test_a_job_without_a_readable_log_is_still_reported(self):
        github = GitHub([job("fmt, clippy", "failure")], log=None)
        github.report()
        self.assertIn("no failed test in the log", github.writes[0][2]["body"])

    def test_an_issue_that_copies_the_marker_is_left_alone(self):
        copies = [issue(notice.MARKER, "someone"), issue(notice.MARKER, pull_request={}), issue("other")]
        github = GitHub([job("a")], copies)
        self.assertEqual(github.report(), "The run passed.")
        self.assertEqual(github.writes, [])

    def test_the_notice_watches_every_job_of_the_full_run(self):
        workflow = (ROOT / ".github" / "workflows" / "main.yml").read_text(encoding="utf-8")
        self.assertIn("needs: [ci, test]", workflow)
        self.assertIn("run: python3 -I tools/main-failure-issue.py", workflow)


if __name__ == "__main__":
    unittest.main()
