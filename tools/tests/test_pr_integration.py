# SPDX-License-Identifier: GPL-3.0-or-later
"""The PR integration workflow updates one branch at a time and never runs fork code."""
import datetime
import importlib.util
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("pr_integration", ROOT / "tools" / "pr-integration.py")
integration = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(integration)

REPOSITORY = "owner/elzevir"
ACTIONS = 15368
REQUIRED = {"test (linux-x86_64)": ACTIONS, "browser smoke test": ACTIONS}


def listed(**changes):
    pull = {
        "state": "open",
        "base": {"ref": "main"},
        "head": {"repo": {"full_name": REPOSITORY}},
        "draft": False,
        "labels": [],
    }
    pull.update(changes)
    return pull


def run(identifier, name, status="completed", conclusion="success", app=ACTIONS):
    return {"id": identifier, "name": name, "status": status, "conclusion": conclusion, "app": {"id": app}}


def pr(number, behind=False, mergeable=True, checks=("passed", []), recent=False, settling=False):
    return {
        "number": number,
        "behind": behind,
        "mergeable": mergeable,
        "checks": checks,
        "recent": recent,
        "settling": settling,
        "overlap": ["crates/elzevir-store/src/schema.rs"],
    }


class EligibilityTests(unittest.TestCase):
    def test_a_ready_pull_request_from_the_repository_takes_part(self):
        self.assertIsNone(integration.eligibility(listed(), REPOSITORY))

    def test_forks_drafts_holds_and_other_bases_stay_out(self):
        fork = listed(head={"repo": {"full_name": "someone/elzevir"}})
        deleted_fork = listed(head={"repo": None})
        self.assertIn("fork", integration.eligibility(fork, REPOSITORY))
        self.assertIn("fork", integration.eligibility(deleted_fork, REPOSITORY))
        self.assertIn("draft", integration.eligibility(listed(draft=True), REPOSITORY))
        self.assertIn("hold", integration.eligibility(listed(labels=[{"name": "hold"}]), REPOSITORY))
        self.assertIn("targets", integration.eligibility(listed(base={"ref": "release"}), REPOSITORY))
        self.assertIn("closed", integration.eligibility(listed(state="closed"), REPOSITORY))


class RequiredCheckTests(unittest.TestCase):
    def test_names_come_from_every_required_checks_rule(self):
        rules = [
            {"type": "pull_request"},
            {"type": "required_status_checks", "parameters": {"required_status_checks": [
                {"context": "browser smoke test", "integration_id": ACTIONS}]}},
            {"type": "required_status_checks", "parameters": {"required_status_checks": [
                {"context": "test (linux-x86_64)"}]}},
        ]
        self.assertEqual(
            integration.required_checks(rules),
            {"browser smoke test": ACTIONS, "test (linux-x86_64)": None},
        )

    def test_the_up_to_date_rule_is_read_from_the_rulesets(self):
        def rules(strict):
            return [{"type": "required_status_checks", "parameters": {
                "strict_required_status_checks_policy": strict, "required_status_checks": []}}]

        self.assertTrue(integration.up_to_date_required([{"type": "pull_request"}] + rules(True)))
        self.assertFalse(integration.up_to_date_required(rules(False)))
        self.assertFalse(integration.up_to_date_required([{"type": "pull_request"}]))

    def test_all_required_checks_passing(self):
        runs = [run(1, "test (linux-x86_64)"), run(2, "browser smoke test", conclusion="skipped")]
        self.assertEqual(integration.check_state(REQUIRED, runs), ("passed", []))

    def test_the_latest_run_of_a_check_decides(self):
        runs = [
            run(1, "test (linux-x86_64)", conclusion="failure"),
            run(3, "test (linux-x86_64)"),
            run(2, "browser smoke test"),
        ]
        self.assertEqual(integration.check_state(REQUIRED, runs), ("passed", []))

    def test_a_failure_wins_over_running_checks(self):
        runs = [run(1, "test (linux-x86_64)", conclusion="cancelled"), run(2, "browser smoke test", "in_progress", None)]
        self.assertEqual(integration.check_state(REQUIRED, runs), ("failed", ["test (linux-x86_64)"]))

    def test_running_and_missing_checks(self):
        running = [run(1, "test (linux-x86_64)", "queued", None), run(2, "browser smoke test")]
        self.assertEqual(integration.check_state(REQUIRED, running), ("running", []))
        self.assertEqual(
            integration.check_state(REQUIRED, [run(1, "test (linux-x86_64)")]),
            ("missing", ["browser smoke test"]),
        )

    def test_a_check_that_waits_for_running_jobs_is_not_missing(self):
        waiting = [run(1, "browser smoke test"), run(2, "test part 1 of 3", "in_progress", None)]
        self.assertEqual(integration.check_state(REQUIRED, waiting), ("running", []))
        ended = [run(1, "browser smoke test"), run(2, "test part 1 of 3")]
        self.assertEqual(integration.check_state(REQUIRED, ended), ("missing", ["test (linux-x86_64)"]))
        other_app = [run(1, "browser smoke test"), run(2, "deploy", "in_progress", None, app=99)]
        self.assertEqual(integration.check_state(REQUIRED, other_app), ("missing", ["test (linux-x86_64)"]))

    def test_the_last_completion_time(self):
        runs = [
            dict(run(1, "test (linux-x86_64)"), completed_at="2026-12-10T15:10:00Z"),
            dict(run(2, "browser smoke test"), completed_at="2026-12-10T15:20:00Z"),
            dict(run(3, "unrelated"), completed_at="2026-12-10T15:30:00Z"),
        ]
        self.assertEqual(integration.finished_at(REQUIRED, runs), "2026-12-10T15:20:00Z")
        self.assertIsNone(integration.finished_at(REQUIRED, []))

    def test_a_check_from_another_app_does_not_count(self):
        runs = [run(1, "test (linux-x86_64)"), run(2, "browser smoke test", app=99)]
        self.assertEqual(integration.check_state(REQUIRED, runs), ("missing", ["browser smoke test"]))


class PlanTests(unittest.TestCase):
    def test_nothing_is_updated_while_a_current_branch_runs_ci(self):
        prs = [pr(1, checks=("running", [])), pr(2, behind=True)]
        update, in_flight, _ = integration.plan(prs, can_update=True)
        self.assertIsNone(update)
        self.assertEqual(in_flight, [1])

    def test_a_just_updated_branch_without_checks_still_holds_the_slot(self):
        prs = [pr(1, checks=("missing", ["browser smoke test"]), recent=True), pr(2, behind=True)]
        update, in_flight, notes = integration.plan(prs, can_update=True)
        self.assertEqual((update, in_flight, notes[1]), (None, [1], None))

    def test_a_branch_that_just_passed_is_left_to_merge_first(self):
        prs = [pr(1, settling=True), pr(2, behind=True)]
        self.assertEqual(integration.plan(prs, can_update=True)[:2], (None, [1]))
        prs = [pr(1), pr(2, behind=True)]
        self.assertEqual(integration.plan(prs, can_update=True)[:2], (2, []))

    def test_checks_that_never_started_get_a_note_and_free_the_slot(self):
        prs = [pr(1, checks=("missing", ["browser smoke test"])), pr(2, behind=True)]
        update, in_flight, notes = integration.plan(prs, can_update=True)
        self.assertEqual((update, in_flight), (2, []))
        self.assertIn("never started", notes[1])

    def test_green_stale_branches_go_first_then_the_oldest(self):
        prs = [
            pr(5, behind=True, checks=("running", [])),
            pr(9, behind=True),
            pr(7, behind=True),
        ]
        self.assertEqual(integration.plan(prs, can_update=True)[0], 7)

    def test_conflicts_failures_and_unknown_mergeability_are_never_updated(self):
        prs = [
            pr(1, behind=True, mergeable=False),
            pr(2, behind=True, checks=("failed", ["browser smoke test"])),
            pr(3, behind=True, mergeable=None),
        ]
        update, _, notes = integration.plan(prs, can_update=True)
        self.assertIsNone(update)
        self.assertIn("Merge conflict", notes[1])
        self.assertIn("schema.rs", notes[1])
        self.assertIn("browser smoke test", notes[2])
        self.assertIsNone(notes[3])

    def test_a_conflicted_branch_does_not_hold_the_slot(self):
        prs = [pr(1, mergeable=False, checks=("running", [])), pr(2, behind=True)]
        self.assertEqual(integration.plan(prs, can_update=True)[0], 2)

    def test_without_the_token_branches_are_explained_not_updated(self):
        update, _, notes = integration.plan([pr(4, behind=True)], can_update=False)
        self.assertIsNone(update)
        self.assertIn("PR_INTEGRATION_TOKEN", notes[4])

    def test_a_clear_pull_request_has_no_note(self):
        self.assertEqual(integration.plan([pr(3)], can_update=True), (None, [], {3: None}))


    def test_without_the_up_to_date_rule_nothing_is_updated_or_waited_for(self):
        prs = [
            pr(1, checks=("running", [])),
            pr(2, behind=True),
            pr(3, behind=True, checks=("missing", ["browser smoke test"])),
            pr(4, behind=True, mergeable=False),
        ]
        update, in_flight, notes = integration.plan(prs, can_update=True, strict=False)
        self.assertEqual((update, in_flight), (None, []))
        self.assertEqual((notes[1], notes[2]), (None, None))
        self.assertIn("never started", notes[3])
        self.assertIn("Merge conflict", notes[4])
        self.assertIsNone(integration.plan([pr(5, behind=True)], can_update=False, strict=False)[2][5])


class EnableTests(unittest.TestCase):
    """GitHub judges "clean" for the token's account, which may bypass the rulesets."""

    def setUp(self):
        self.calls = []
        self.runs = []
        self.saved = (integration.api, integration.pages, integration.graphql)
        integration.api = self.api
        integration.pages = lambda path: iter(self.runs) if "check-runs" in path else iter([])
        integration.graphql = self.refuse_as_clean

    def tearDown(self):
        integration.api, integration.pages, integration.graphql = self.saved

    def api(self, path, method="GET", body=None):
        self.calls.append((method, path, body))
        if path.endswith("/pulls/7"):
            return dict(listed(), node_id="PR_7", head={"repo": {"full_name": REPOSITORY}, "sha": "abc"}, auto_merge=None)
        if "rules/branches" in path:
            return [{"type": "required_status_checks", "parameters": {"required_status_checks": [
                {"context": name, "integration_id": app} for name, app in REQUIRED.items()]}}]
        return None

    @staticmethod
    def refuse_as_clean(*_arguments, **_variables):
        raise integration.ApiError("Pull request Pull request is in clean status")

    def merges(self):
        return [call for call in self.calls if call[0] == "PUT" and call[1].endswith("/merge")]

    def test_a_clean_pull_request_with_failing_checks_is_not_merged(self):
        self.runs = [run(1, "test (linux-x86_64)", conclusion="failure"), run(2, "browser smoke test")]
        report = integration.enable(REPOSITORY, 7)
        self.assertEqual(self.merges(), [])
        self.assertIn("not merged", report)

    def test_a_clean_pull_request_with_missing_checks_is_not_merged(self):
        self.runs = [run(1, "test (linux-x86_64)")]
        integration.enable(REPOSITORY, 7)
        self.assertEqual(self.merges(), [])

    def test_a_clean_pull_request_with_passing_checks_merges_its_exact_commit(self):
        self.runs = [run(1, "test (linux-x86_64)"), run(2, "browser smoke test")]
        integration.enable(REPOSITORY, 7)
        self.assertEqual(
            self.merges(),
            [("PUT", f"repos/{REPOSITORY}/pulls/7/merge", {"merge_method": "merge", "sha": "abc"})],
        )


class NoteTests(unittest.TestCase):
    def test_long_overlaps_are_cut(self):
        note = integration.conflict_note([f"file{index}.rs" for index in range(25)])
        self.assertIn("`file19.rs`", note)
        self.assertNotIn("`file20.rs`", note)
        self.assertIn("and 5 more", note)

    def test_only_trusted_authors_own_a_status_comment(self):
        self.assertTrue(integration.is_ours({"user": {"login": "github-actions[bot]"}, "author_association": "NONE"}))
        self.assertTrue(integration.is_ours({"user": {"login": "maintainer"}, "author_association": "OWNER"}))
        self.assertFalse(integration.is_ours({"user": {"login": "stranger"}, "author_association": "NONE"}))

    def test_overlaps_match_files_and_folders(self):
        changed = {
            12: {"crates/elzevir-store/src/schema.rs", "docs/specs/opac/api.md"},
            15: {"crates/elzevir-web/src/lib.rs"},
            9: {"crates/elzevir-store/src/budgets.sql"},
        }
        found = integration.overlapping(changed, ["crates/elzevir-store/", "docs/specs/opac/api.md"])
        self.assertEqual(
            found,
            {9: ["crates/elzevir-store/src/budgets.sql"],
             12: ["crates/elzevir-store/src/schema.rs", "docs/specs/opac/api.md"]},
        )
        self.assertEqual(integration.overlapping(changed, ["crates/elzevir-store"]), {})

    def test_commit_age(self):
        now = datetime.datetime(2026, 12, 10, 16, 0, tzinfo=datetime.timezone.utc)
        self.assertTrue(integration.is_recent("2026-12-10T15:55:00Z", now))
        self.assertFalse(integration.is_recent("2026-12-10T15:40:00Z", now))


if __name__ == "__main__":
    unittest.main()
