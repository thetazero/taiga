#!/usr/bin/env python3
"""Runs a program of tests for cargo, and fails if any of them takes too long. CI has cargo use it as its runner.

A test that's over the limit among all the others is tried again by itself, and its best time counts. So one isn't too slow
only because others ran beside it, or because the machine was busy for a moment.
"""

import os
import re
import subprocess
import sys
from pathlib import Path

LIMIT = float(os.environ.get("TEST_LIMIT", 5))
TRIES = 3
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
    for test, best in sorted(took.items(), key=lambda t: -t[1]):
        if best <= LIMIT or test in may_be_slow:
            continue
        print(f"\n{test} took {best:.1f} s among the others. By itself:")
        for _ in range(TRIES - 1):
            failed, again = run([program, "--exact", test])
            if failed:
                print(f"::error::{test} passed among the others, but fails by itself.")
                code = code or 1
                break
            best = min(best, again[test])
            if best <= LIMIT:
                break
        else:
            print(
                f"::error title=Slow test::{test} took {best:.1f} s, and the limit is {LIMIT:g} s. This doesn't mean that "
                "your PR is bad, but a slow test needs a justification. First try to make it faster: simulate less time, "
                "load less land, or test the rule in a small function. If it really has to be slow, add it to "
                f"{ALLOWED.name} with the reason, explain why in the PR, and wait for the user to approve it. "
                'Only they add the "slow test" label that this needs: do not add it yourself.'
            )
            code = code or 1
    return code


if __name__ == "__main__":
    sys.exit(main())
