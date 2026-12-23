#!/usr/bin/env -S uv run --script
# /// script
# dependencies = ["matplotlib"]
# ///
"""Draw how much berries and grass are left over two years, near players and far away. Usage:
tools/plot-frost.py LOG BEFORE AFTER OUT.png

LOG is what the test `report_frost` printed. BEFORE and AFTER are folders that `taiga regions` wrote."""
import csv, sys
from collections import defaultdict
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt

NEAR, FAR, BEFORE, INK, DIM, GRID = "#257de0", "#f47230", "#9aa0a6", "#191919", "#666666", "#e4e4e4"
log, before, after, out = map(Path, sys.argv[1:])

rows = defaultdict(list)
for line in log.read_text().splitlines():
    if line.startswith("frost ") and line.split()[1].isdigit():
        _, row, warmer, *numbers = line.split()
        rows[int(warmer), int(row)].append([float(n) for n in numbers])


def with_animals(folder, band, food):
    """How much is left on each day of the last year, 0 to 1."""
    with open(folder / "food.csv") as f:
        found = [r for r in csv.DictReader(f) if r["food"] == food and int(r["row"]) == band]
    return [float(r["kcal"]) / float(r["full"]) for r in found[-25:]]


BANDS = {0: "from the start to the south", 10: "the south", 50: "from the north to the start"}
places = sorted(rows)
columns = max(len(places), 2 * len(BANDS))
fig, axes = plt.subplots(3, columns, figsize=(3.1 * columns, 7.8), sharey=True, squeeze=False)
for ax in axes.flat:
    ax.set_visible(False)


def draw(ax, title, lines, days=24):
    ax.set_visible(True)
    ax.spines[["top", "right", "left"]].set_visible(False)
    ax.grid(axis="y", color=GRID, lw=0.7)
    ax.tick_params(length=0, colors=DIM, labelsize=8)
    for year in range(0, days, 24):
        ax.axvspan(year + 9, year + 19.33, color="#eef3f8", lw=0)
    ax.set(xlim=(0, days), ylim=(0, 1.03))
    ax.set_title(title, loc="left", fontsize=9, color=INK)
    for x, y, color, label in lines:
        ax.plot(x, y, color=color, lw=1.8, label=label)


for i, food in enumerate(["berries", "grass"]):
    for ax, (warmer, row) in zip(axes[i], places):
        r = rows[warmer, row]
        days = [n[0] for n in r]
        near = (days, [n[1 + 2 * i] for n in r], NEAR, "near players")
        far = (days, [n[2 + 2 * i] for n in r], FAR, "far away now")
        draw(ax, f"{food}, {warmer:+d} °C", [far, near], 48)
    for ax, (band, name) in zip(axes[2, i * len(BANDS):], BANDS.items()):
        lines = [(range(25), with_animals(folder, band, food), color, label)
                 for folder, color, label in [(before, BEFORE, "far away before"), (after, FAR, "far away now")]]
        draw(ax, f"{food}, {name}", lines)
labels = [ax.get_legend_handles_labels() for ax in (axes[0, 0], axes[2, 0])]
labels = {name: line for lines, names in labels for line, name in zip(lines, names)}
fig.legend(labels.values(), labels.keys(), frameon=False, fontsize=10, loc="upper right", ncols=3)
fig.suptitle("How much is left of what there could be, by the day of the year. Winter is shaded.\n"
             "Top: over two years, if nothing eats any, by how much warmer it is than at the start. Bottom: with animals, in the last year.",
             x=0.01, ha="left", fontsize=11, color=INK)
fig.tight_layout()
fig.savefig(out, dpi=110)
