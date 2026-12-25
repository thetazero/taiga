#!/usr/bin/env python3
"""Says in Markdown how much memory a server takes, from what the tests called `memory_of_five` in
server/tests/cost.rs wrote.

usage: memory-report.py FOLDER

In that are `after-apart.json`, `after-together.json`, and the same with `before`, as far as they could be measured.
"""

import json
import sys
from pathlib import Path

# How far apart the points of the plot are, in seconds.
APART = 15
PLAYERS = {
    "apart": "They stand still, far apart, in explored land.",
    "together": "They stand still, close together, in explored land.",
}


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


def read(file):
    return json.loads(file.read_text()) if file.exists() else None


def report(what, after, before=None):
    if not after:
        return f"{what}\n\nThat couldn't be measured: see the run."
    runs = {"main": before, "this": after} if before else {"this": after}
    rows = [
        ("Memory", summary),
        ("Most memory", lambda run: f"{run['most']:,} MB"),
        ("Until all were in", lambda run: f"{run['joined']} s"),
        ("Ticks since the start", lambda run: run["ticks"]),
    ]
    lines = [what, ""]
    lines += [f"| | {' | '.join(runs)} |", "|---" * (len(runs) + 1) + "|"]
    lines += [f"| {name} | {' | '.join(tell(run) for run in runs.values())} |" for name, tell in rows]
    lines += ["", plot(runs)]
    if before:
        lines += ["", "The first line is main, the second is this. Where one ends early, it had settled."]
    return "\n".join(lines)


if __name__ == "__main__":
    folder = Path(sys.argv[1])
    sides = ["after", "before"]
    parts = [report(what, *[read(folder / f"{side}-{players}.json") for side in sides]) for players, what in PLAYERS.items()]
    end = "Ticks depend on the machine, so only compare them roughly."
    print("\n\n".join(["### Memory of a server with 5 players", *parts, end]))
