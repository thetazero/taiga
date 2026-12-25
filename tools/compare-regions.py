#!/usr/bin/env -S uv run --script
# /// script
# dependencies = ["matplotlib", "numpy"]
# ///
"""Compare how many of each animal there are over the years before and after a change, from what `taiga regions FOLDER SEED`
wrote with each. It prints the table that the `ecology-report` skill asks for, of the last day, and tables of whole years, and draws them
all: in the whole world, and only where players start.
Usage: tools/compare-regions.py BEFORE AFTER OUT_FOLDER

BEFORE and AFTER are folders, or several with commas between them, as for other seeds. The last
day's table has the change for each seed, and otherwise the tables are of the first."""
import csv, sys
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np

YEAR = 24
# The rows of squares around the start, as in `changes.csv`: the 10 to the south of it, and the 10 to the north.
START = {"0", "90"}
BEFORE, AFTER, INK, DIM, GRID = "#9aa0a6", "#2a6fbb", "#222222", "#70757a", "#e6e8ea"


def counts(folder, rows=None):
    """How many of each kind there are on average over each year."""
    days = {}
    with open(Path(folder) / "changes.csv") as file:
        for r in csv.DictReader(file):
            by_day = days.setdefault(r["animal"], {})
            if rows is None or r["row"] in rows:
                by_day[int(r["day"])] = by_day.get(int(r["day"]), 0) + float(r["count"])
            else:
                by_day.setdefault(int(r["day"]), 0)
    last = max(max(by_day) for by_day in days.values()) + 1
    daily = {name: np.array([by_day.get(day, 0) for day in range(last)]) for name, by_day in days.items()}
    return {name: c.reshape(-1, YEAR).mean(axis=1) for name, c in daily.items()}


def at_end(folder):
    """How many of each kind there are on the last day."""
    with open(Path(folder) / "populations.csv") as file:
        rows = list(csv.DictReader(file))
    return {r["animal"]: float(r["count"]) for r in rows if r["day"] == rows[-1]["day"]}, int(rows[-1]["day"])


def table_at_end(before, after):
    runs = [(at_end(b), at_end(a)) for b, a in zip(before, after, strict=True)]
    days = {day for pair in runs for _, day in pair}
    assert len(days) == 1, f"they end on different days: {days}"
    print(f"In the whole world on day {days.pop()}\n")
    print("| | Before | After | Change |" + "".join(f" Change, run {i} |" for i in range(2, len(runs) + 1)))
    print("|---|---|---|---|" + "---|" * (len(runs) - 1))
    # Those that are new, too.
    names = runs[0][0][0] | runs[0][1][0]
    for name in names:
        count = runs[0][0][0].get(name, 0)
        changes = (f" {a[name] / b[name] - 1:+.0%} |" if b.get(name) else " |" for (b, _), (a, _) in runs)
        print(f"| {name.capitalize()} | {count:,.0f} | {runs[0][1][0][name]:,.0f} |{''.join(changes)}")


def draw(before, after, title, file):
    names = list(before[0])
    high = -(-len(names) // 5)
    fig, axes = plt.subplots(high, 5, figsize=(16, 2.2 * high), sharex=True)
    for ax in axes.flat:
        ax.set_visible(False)
    for ax, name in zip(axes.flat, names):
        ax.set_visible(True)
        for runs, color in ((before, BEFORE), (after, AFTER)):
            for i, run in enumerate(runs):
                ax.plot(np.arange(1, len(run[name]) + 1), run[name], color=color, lw=1.6, ls=("-", "--", ":")[i % 3])
        a, b = (np.mean([run[name][-1] for run in runs]) for runs in (before, after))
        ax.set_title(f"{name}: {b / a - 1:+.0%}" if a else name, loc="left", fontsize=10, color=INK)
        ax.set_ylim(0)
        ax.margins(x=0)
        ax.spines[:].set_visible(False)
        ax.grid(axis="y", color=GRID, lw=0.7)
        ax.yaxis.set_major_locator(plt.MaxNLocator(3))
        ax.yaxis.set_major_formatter(lambda v, _: f"{v / 1000:g}k" if v >= 1000 else f"{v:g}")
        ax.xaxis.set_major_locator(plt.MaxNLocator(5, integer=True))
        ax.tick_params(length=0, labelsize=8, labelbottom=True, colors=DIM)
    lines = [plt.Line2D([], [], color=c, lw=2) for c in (BEFORE, AFTER)]
    fig.legend(lines, ["before", "after"], loc="upper right", ncols=2, frameon=False)
    seeds = " Each line is a seed." if len(before) > 1 else ""
    fig.suptitle(f"{title}, by year. In titles: the change in the last year.{seeds}", x=0.01, ha="left", fontsize=12)
    fig.tight_layout(rect=(0, 0, 1, 0.985))
    fig.savefig(file, dpi=100)
    plt.close(fig)


def table(before, after):
    years = len(next(iter(before.values())))
    some = sorted({1, min(5, years), years})
    print("| |" + "".join(f" Year {y}, before | after |" for y in some))
    print("|---|" + "---|---|" * len(some))
    for name in before:
        cells = "".join(f" {before[name][y - 1]:,.0f} | {after[name][y - 1]:,.0f} |" for y in some)
        print(f"| {name.capitalize()} |{cells}")


if __name__ == "__main__":
    before, after = (folders.split(",") for folders in sys.argv[1:3])
    out = Path(sys.argv[3])
    out.mkdir(parents=True, exist_ok=True)
    table_at_end(before, after)
    for title, rows, name in (("In the whole world", None, "world"), ("Where players start", START, "start")):
        runs = [[counts(folder, rows) for folder in folders] for folders in (before, after)]
        draw(*runs, title, out / f"{name}.png")
        print(f"\n{title}\n")
        table(runs[0][0], runs[1][0])
