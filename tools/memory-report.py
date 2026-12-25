#!/usr/bin/env python3
"""Says in Markdown how much memory a server takes, from what `memory_of_five` in server/tests/cost.rs wrote.

usage: memory-report.py AFTER [BEFORE]
"""

import json
import sys
from pathlib import Path

# How far apart the points of the plot are, in seconds.
APART = 15


def grows(run):
    """How many MB more there were each minute, over the last one."""
    end, last = run["memory"][-1]
    start, first = next(look for look in run["memory"] if look[0] >= end - 61)
    return (last - first) * 60 / max(end - start, 1)


def summary(run):
    last = run["memory"][-1][1]
    if run["steady"]:
        return f"settles at {last:,} MB"
    return f"**still growing** by {grows(run):.0f} MB a minute, at {last:,} MB"


def at(run, second):
    """The memory at a time, or the last there is."""
    return next((mb for when, mb in run["memory"] if when >= second), run["memory"][-1][1])


def plot(runs):
    first = max(run["memory"][0][0] for run in runs.values())
    end = max(run["memory"][-1][0] for run in runs.values())
    times = list(range(first, end + 1, APART))
    most = max(mb for run in runs.values() for _, mb in run["memory"])
    lines = [f"  line [{', '.join(str(at(run, second)) for second in times)}]" for run in runs.values()]
    return "\n".join([
        "```mermaid",
        "xychart-beta",
        f'  x-axis "Seconds since the server started" {first} --> {times[-1]}',
        f'  y-axis "MB" 0 --> {(most // 500 + 1) * 500}',
        *lines,
        "```",
    ])


def report(after, before=None):
    runs = {"main": before, "this": after} if before else {"this": after}
    rows = [
        ("Memory", summary),
        ("Most memory", lambda run: f"{run['most']:,} MB"),
        ("Until all were in", lambda run: f"{run['joined']} s"),
        ("Ticks since the start", lambda run: run["ticks"]),
    ]
    lines = ["### Memory of a server with 5 players", ""]
    lines += ["They stand still, far apart, in explored land.", ""]
    lines += [f"| | {' | '.join(runs)} |", "|---" * (len(runs) + 1) + "|"]
    lines += [f"| {name} | {' | '.join(tell(run) for run in runs.values())} |" for name, tell in rows]
    lines += ["", plot(runs)]
    if before:
        lines += ["", "The first line is main, the second is this. Where one ends early, it had settled."]
    lines += ["", "Ticks depend on the machine, so only compare them roughly."]
    return "\n".join(lines)


if __name__ == "__main__":
    files = [Path(name) for name in sys.argv[1:]]
    print(report(*[json.loads(file.read_text()) for file in files if file.exists()]))
