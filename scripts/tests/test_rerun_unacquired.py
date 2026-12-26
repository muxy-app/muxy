import contextlib
import io
from pathlib import Path
import re
import sys
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import rerun_unacquired as RERUN  # noqa: E402

PASSED = {"id": 1, "conclusion": "success", "runner_id": 11}
NO_RUNNER = {"id": 2, "conclusion": "cancelled", "runner_id": 0}
CANCELLED_BY_HAND = {"id": 3, "conclusion": "cancelled", "runner_id": 0}
FAILED_TEST = {"id": 4, "conclusion": "failure", "runner_id": 14}
RUN = 7


class RerunUnacquiredTests(unittest.TestCase):
    def reruns(self, *attempts, event="push", newest=RUN):
        """Return how many reruns happen when each attempt in turn ends with the given jobs."""
        reruns = []

        def api(path, *options):
            if path.endswith("/rerun-failed-jobs"):
                self.assertEqual(options, ("--method", "POST"))
                reruns.append(path)
                return None
            if path.endswith("/annotations"):
                missing = f"/{NO_RUNNER['id']}/" in path
                return [{"message": "The job was not acquired by Runner of type hosted" if missing else "Cancelled"}]
            if "/attempts/" in path:
                return {"jobs": attempts[int(path.split("/attempts/")[1].split("/")[0]) - 1]}
            if "/workflows/5/runs?" in path:
                return {"workflow_runs": [{"id": newest}]}
            return {"id": RUN, "run_attempt": len(reruns) + 1, "status": "completed", "event": event, "workflow_id": 5}

        with (patch.object(RERUN, "api", api), patch.object(sys, "argv", ["rerun", "owner/name", str(RUN)]),
              contextlib.redirect_stdout(io.StringIO())):
            try:
                RERUN.main()
            finally:
                self.count = len(reruns)
        return self.count

    def test_jobs_without_a_runner_are_rerun_until_the_run_passes(self):
        self.assertEqual(self.reruns([PASSED, NO_RUNNER], [PASSED, NO_RUNNER], [PASSED, PASSED]), 2)

    def test_a_run_with_any_real_failure_is_never_rerun(self):
        self.assertEqual(self.reruns([FAILED_TEST]), 0)
        self.assertEqual(self.reruns([NO_RUNNER, FAILED_TEST]), 0)
        self.assertEqual(self.reruns([NO_RUNNER, CANCELLED_BY_HAND]), 0)
        self.assertEqual(self.reruns([NO_RUNNER], [FAILED_TEST]), 1)

    def test_a_release_is_not_rerun_once_a_newer_one_was_started(self):
        self.assertEqual(self.reruns([NO_RUNNER], [PASSED], event="workflow_dispatch"), 1)
        self.assertEqual(self.reruns([NO_RUNNER], [PASSED], event="workflow_dispatch", newest=RUN + 1), 0)
        self.assertEqual(self.reruns([NO_RUNNER], [PASSED], event="push", newest=RUN + 1), 1)

    def test_the_workflow_watches_workflows_that_exist(self):
        workflows = ROOT / ".github/workflows"
        names = {re.match(r"name: (.+)", path.read_text())[1] for path in workflows.glob("*.yml")}
        watched = re.search(r"workflows: \[(.+)\]", (workflows / "rerun-ci.yml").read_text())[1]
        self.assertLessEqual({name.strip().strip('"') for name in watched.split(",")}, names)

    def test_reruns_stop_when_no_runner_ever_comes(self):
        with self.assertRaises(SystemExit):
            self.reruns(*[[NO_RUNNER]] * RERUN.ATTEMPTS)
        self.assertEqual(self.count, RERUN.ATTEMPTS - 1)


if __name__ == "__main__":
    unittest.main()
