"""Tests for the CI budget (scripts/ci_budget.py).

    python3 -m unittest discover -s scripts -p 'test_*.py'
"""
import os
import sys
import unittest
from datetime import datetime, timedelta, timezone

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ci_budget  # noqa: E402

NOW = datetime(2026, 12, 20, 12, 0, tzinfo=timezone.utc)
ME = 1000


def run(rid, mins_ago, wall=40, status="completed", attempt=1):
    t = lambda m: (NOW - timedelta(minutes=m)).strftime("%Y-%m-%dT%H:%M:%SZ")  # noqa: E731
    return {"id": rid, "created_at": t(mins_ago), "run_started_at": t(mins_ago),
            "updated_at": t(mins_ago - wall), "status": status, "run_attempt": attempt}


def refused(runs):
    return bool(ci_budget.decide(runs, ME, NOW)[0])


class Budget(unittest.TestCase):
    def test_quiet_passes(self):
        self.assertFalse(refused([run(1, 300), run(2, 600), run(ME, 0, 0, "in_progress")]))

    def test_older_active_runs_refuse(self):
        busy = [run(i, 10 + i, 0, "in_progress") for i in range(1, 4)]
        self.assertTrue(refused(busy))

    def test_newer_active_runs_do_not_refuse_the_older(self):
        newer = [run(ME + i, 1, 0, "in_progress") for i in range(1, 5)]
        self.assertFalse(refused(newer))

    def test_light_runs_do_not_count(self):
        self.assertFalse(refused([run(i, 60 * i, wall=3) for i in range(1, 23)]))

    def test_heavy_day_refuses(self):
        self.assertTrue(refused([run(i, 65 * i, wall=40) for i in range(1, 21)]))
        self.assertFalse(refused([run(i, 65 * i, wall=40) for i in range(1, 20)]))

    def test_a_rerun_counts_when_it_starts(self):
        old = run(1, 600, wall=40)
        old["run_started_at"] = (NOW - timedelta(minutes=30)).strftime("%Y-%m-%dT%H:%M:%SZ")
        old["updated_at"] = (NOW - timedelta(minutes=5)).strftime("%Y-%m-%dT%H:%M:%SZ")
        hour = [run(i, 5 + i, wall=8) for i in range(2, 9)] + [old]
        self.assertTrue(refused(hour))

    def test_a_burst_of_short_runs_refuses(self):
        cap = ci_budget.MAX_RUNS_HOUR
        self.assertTrue(refused([run(i, 5 + i, wall=2) for i in range(1, cap + 1)]))
        self.assertFalse(refused([run(i, 5 + i, wall=2) for i in range(1, cap)]))

    def test_a_day_of_short_runs_refuses(self):
        cap = ci_budget.MAX_RUNS_DAY
        self.assertTrue(refused([run(i, 55 * i, wall=2) for i in range(1, cap + 1)]))
        self.assertFalse(refused([run(i, 55 * i, wall=2) for i in range(1, cap)]))

    def test_every_attempt_counts(self):
        self.assertTrue(refused([run(1, 20, wall=2, attempt=ci_budget.MAX_RUNS_HOUR)]))
        self.assertTrue(refused([run(1, 200, wall=40, attempt=ci_budget.MAX_HEAVY_DAY)]))

    def test_own_earlier_attempts_count(self):
        def me(attempt):
            return [run(ME, 1, 0, "in_progress", attempt=attempt)]
        self.assertFalse(refused(me(2)))
        self.assertTrue(refused(me(ci_budget.MAX_RUNS_HOUR + 1)))


if __name__ == "__main__":
    unittest.main()
