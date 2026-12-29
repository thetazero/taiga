#!/usr/bin/env python3
"""Runs a program of tests for cargo, and fails if any of them takes too long. CI has cargo use it as its runner.

A test that's over the limit among all the others is tried again, first with only one other beside it and then by itself, and
its best time counts. So one isn't too slow only because others ran beside it, or because the machine was busy for a moment. Some of CI's machines are half as fast
again as others, so on a slow one the limit is higher.
"""

import os
import re
import subprocess
import sys
import time
import zlib
from pathlib import Path

LIMIT = float(os.environ.get("TEST_LIMIT", 5))
# How often one is tried by itself.
TRIES = 2
# How many seconds `work` takes on most of CI's machines, with the Python there. However slow one is, the limit isn't more
# than so many times as high.
USUAL = 0.143
MOST = 2
ALLOWED = Path(__file__).resolve().parent.parent / "slow-tests.txt"
RESULT = re.compile(r"test (\S+)(?: - should panic)? \.\.\. (\w+) <([\d.]+)s>")
# A stable Rust only tells how long tests take if it's told to act like an unstable one.
TIMED = ["-Zunstable-options", "--report-time"]
ENV = {**os.environ, "RUSTC_BOOTSTRAP": "1"}


def allowed(text):
    """The tests that may take longer. Each line has one, and why: `snow::it_melts: why it has to be slow`."""
    lines = [line.strip() for line in text.splitlines()]
    tests = {}
    for line in lines:
        if line and not line.startswith("#"):
            test, _, why = line.partition(": ")
            if not why.strip():
                sys.exit(f"::error file={ALLOWED.name}::This line doesn't say why its test has to be slow: {line}")
            tests[test] = why.strip()
    return tests


def work():
    """Something that always takes as long on the same machine. Returns how many seconds it took."""
    data = b"".join(str(i * i).encode() for i in range(200_000))
    start = time.perf_counter()
    zlib.compress(data)
    return time.perf_counter() - start


def slowness(seconds):
    """How many times as slow as usual a machine is that takes this long for `work`. A fast one is as usual."""
    return min(max(seconds / USUAL, 1), MOST)


def times(lines):
    """How long each test that passed took, in seconds."""
    found = (RESULT.match(line) for line in lines)
    return {m[1]: float(m[3]) for m in found if m and m[2] == "ok"}


def run(command):
    """Run it and show what it says. Returns its exit code, and how long its tests took."""
    lines = []
    with subprocess.Popen(command + TIMED, stdout=subprocess.PIPE, text=True, errors="replace", env=ENV) as tests:
        for line in tests.stdout:
            print(line, end="", flush=True)
            lines.append(line)
    return tests.returncode, times(lines)


def main():
    program, *args = sys.argv[1:]
    may_be_slow = allowed(ALLOWED.read_text())
    code, took = run([program, *args])
    if all(time <= LIMIT or test in may_be_slow for test, time in took.items()):
        return code
    # Only now, as it takes a second, and most programs have no test that's over the limit even on a fast machine.
    slow = slowness(min(work() for _ in range(5)))
    limit = LIMIT * slow
    if slow > 1.05:
        print(f"This machine is {slow:.2f} times as slow as usual, so the limit for a test is {limit:.1f} s.")

    def too_slow():
        return [test for test in sorted(took) if took[test] > limit and test not in may_be_slow]

    if slow_ones := too_slow():
        print(f"\nOver {limit:.3g} s among the others, so they're tried again, two at a time:")
        _, again = run([program, "--exact", *slow_ones, "--test-threads=2"])
        took |= {test: min(took[test], time) for test, time in again.items()}
    for test in too_slow():
        best = took[test]
        print(f"\n{test} took {best:.1f} s at best. By itself:")
        for _ in range(TRIES):
            failed, again = run([program, "--exact", test])
            if failed:
                print(f"::error::{test} passed among the others, but fails by itself.")
                code = code or 1
                break
            best = min(best, again[test])
            if best <= limit:
                break
        else:
            print(
                f"::error title=Slow test::{test} took {best:.1f} s, and the limit is {limit:.3g} s. This doesn't mean that "
                "your PR is bad, but a slow test needs a justification. First try to make it faster: simulate less time, "
                "load less land, or test the rule in a small function. If it really has to be slow, add it to "
                f"{ALLOWED.name} with the reason, explain why in the PR, and wait for the user to approve it. "
                'Only they add the "slow test" label that this needs: do not add it yourself.'
            )
            code = code or 1
    return code


if __name__ == "__main__":
    sys.exit(main())
