#!/usr/bin/env python3
"""Rerun a workflow run whose only failed jobs are ones GitHub never gave a runner.

GitHub cancels a job after 15 minutes when it has no free hosted runner. A run
with any other failure is left alone, so this never hides a failing test. So is a
release that someone has already started again.
"""

import argparse
import json
import subprocess
import sys
import time

ATTEMPTS = 5
POLL_SECONDS = 30
PASSED = {"success", "skipped", "neutral"}
NOT_ACQUIRED = "was not acquired by Runner"


def api(path, *options):
    output = subprocess.check_output(["gh", "api", *options, path], text=True)
    return json.loads(output) if output.strip() else None


def never_started(job, repository):
    if job["conclusion"] != "cancelled" or job["runner_id"]:
        return False
    annotations = api(f"repos/{repository}/check-runs/{job['id']}/annotations")
    return any(NOT_ACQUIRED in annotation["message"] for annotation in annotations)


def only_lacked_runners(repository, run, attempt):
    jobs = api(f"repos/{repository}/actions/runs/{run}/attempts/{attempt}/jobs?per_page=100")["jobs"]
    failed = [job for job in jobs if job["conclusion"] not in PASSED]
    return bool(failed) and all(never_started(job, repository) for job in failed)


def finished_attempt(repository, run, after):
    while True:
        state = api(f"repos/{repository}/actions/runs/{run}")
        if state["run_attempt"] > after and state["status"] == "completed":
            return state
        time.sleep(POLL_SECONDS)


def superseded(repository, state):
    if state["event"] != "workflow_dispatch":
        return False
    runs = f"repos/{repository}/actions/workflows/{state['workflow_id']}/runs?event=workflow_dispatch&per_page=1"
    return api(runs)["workflow_runs"][0]["id"] != state["id"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repository", help="owner/name")
    parser.add_argument("run", type=int)
    parser.add_argument("--dry-run", action="store_true", help="only report whether the run would be rerun")
    args = parser.parse_args()
    state = finished_attempt(args.repository, args.run, 0)
    while only_lacked_runners(args.repository, args.run, attempt := state["run_attempt"]):
        if superseded(args.repository, state):
            print(f"Attempt {attempt} only lacked runners, but a newer run was started; leaving it")
            return
        if args.dry_run:
            print(f"Attempt {attempt} only lacked runners; it would be rerun")
            return
        if attempt >= ATTEMPTS:
            sys.exit(f"GitHub had no runner in any of {attempt} attempts")
        print(f"Attempt {attempt} only lacked runners; rerunning its failed jobs", flush=True)
        api(f"repos/{args.repository}/actions/runs/{args.run}/rerun-failed-jobs", "--method", "POST")
        state = finished_attempt(args.repository, args.run, attempt)
    print(f"Attempt {attempt} did not fail for lack of runners alone; nothing to rerun")


if __name__ == "__main__":
    main()
