#!/usr/bin/env -S uv run --script
# /// script
# dependencies = ["matplotlib", "numpy"]
# ///
"""Draw what `taiga animals FOLDER` wrote there: how many of each animal there are over the years, what eats what, and where
they live. Usage: tools/plot-animals.py FOLDER [OUT_FOLDER]"""
import csv, sys
from collections import defaultdict
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np
from matplotlib.colors import LinearSegmentedColormap, LogNorm

BLUE, ORANGE, INK, DIM, GRID = "#257de0", "#f47230", "#191919", "#666666", "#e4e4e4"
RAMP = LinearSegmentedColormap.from_list("blue", ["#b6d5f8", "#6aabf1", "#257de0", "#1757ac", "#0a2a58"])
plt.rcParams.update({"font.family": "DejaVu Sans", "text.color": INK, "axes.labelcolor": DIM, "xtick.color": DIM,
                     "ytick.color": DIM, "axes.edgecolor": GRID, "font.size": 9})


def table(folder, name):
    with open(folder / f"{name}.csv") as f:
        return list(csv.DictReader(f))


def short(n):
    for size, letter in ((1e12, "T"), (1e9, "G"), (1e6, "M"), (1e3, "k")):
        if n >= size:
            return f"{n / size:.3g}{letter}"
    return f"{n:.0f}"


def bare(ax):
    ax.spines[["top", "right", "left"]].set_visible(False)


def populations(folder, out):
    counts = defaultdict(list)
    for r in table(folder, "populations"):
        counts[r["animal"]].append(int(r["count"]))
    fig, axes = plt.subplots(-(-len(counts) // 4), 4, figsize=(15, 2.1 * -(-len(counts) // 4)), sharex=True)
    for ax in axes.flat:
        ax.set_visible(False)
    for ax, (name, c) in zip(axes.flat, counts.items()):
        ax.set_visible(True)
        bare(ax)
        years = np.arange(len(c)) / 24
        ax.plot(years, c, color=BLUE, lw=1.4)
        ax.axhline(c[0], color=DIM, lw=0.8, ls=(0, (4, 3)))
        ax.set_title(f"{name}: {c[0]:,} → {c[-1]:,}", loc="left", fontsize=10, color=INK)
        ax.set_ylim(0, max(max(c), 1) * 1.08)
        ax.yaxis.set_major_locator(plt.MaxNLocator(3))
        ax.yaxis.set_major_formatter(lambda v, _: short(v))
        ax.grid(axis="y", color=GRID, lw=0.7)
        ax.tick_params(length=0, labelbottom=True)
        ax.set_xlim(0, years[-1])
    fig.suptitle("How many there are over the years, without players. Dashed: how many there were at the start.",
                 x=0.01, ha="left", fontsize=12)
    fig.supxlabel("years", color=DIM, fontsize=9)
    fig.tight_layout()
    fig.savefig(out / "populations.png", dpi=110)


def eaten(folder, out):
    rows = table(folder, "eaten")
    years = len({r["year"] for r in rows})
    kcal, animals = defaultdict(float), defaultdict(float)
    for r in rows:
        kcal[r["eater"], r["food"]] += float(r["kcal"]) / years
        animals[r["eater"], r["food"]] += int(r["animals"]) / years
    kinds = list(dict.fromkeys(r["animal"] for r in table(folder, "populations")))
    prey = {f for _, f in kcal if f in kinds}
    hunters = [k for k in kinds if any(e == k and f in kinds for e, f in kcal)]
    grows = sorted({f for _, f in kcal} - set(kinds))
    others = [k for k in kinds if k not in hunters]
    rows_of = [grows, others, hunters]
    x = {}
    for row in rows_of:
        x |= {n: (i + 0.5) / len(row) for i, n in enumerate(row)}
    # Put each over or under what it's tied to, so that fewer lines cross.
    for _ in range(12):
        for row in rows_of:
            def middle(n):
                ties = [x[b] if a == n else x[a] for a, b in kcal if n in (a, b)]
                return sum(ties) / len(ties) if ties else x[n]
            row.sort(key=middle)
            x |= {n: (i + 0.5) / len(row) for i, n in enumerate(row)}
    # Every other food is lower, so that long names don't run into each other.
    y = {n: i - (0.13 * (at % 2) if i == 0 else 0) for i, row in enumerate(rows_of) for at, n in enumerate(row)}
    fig, ax = plt.subplots(figsize=(17, 8.5))
    most = max(kcal.values())
    for (eater, food), k in kcal.items():
        if k <= 0:
            continue
        a, b = np.array([x[food], y[food] + 0.07]), np.array([x[eater], y[eater] - 0.07])
        hunts = food in prey
        width = max(0.8, 9 * (k / most) ** 0.3)
        ax.annotate("", b, a, arrowprops=dict(arrowstyle="-|>", lw=width, color=ORANGE if hunts else BLUE, alpha=0.55,
                                              shrinkA=0, shrinkB=0, mutation_scale=9 + width))
        if hunts:
            at = a + (b - a) * 0.72
            ax.text(*at, short(animals[eater, food]), ha="center", va="center", fontsize=8,
                    bbox=dict(fc="white", ec="none", pad=0.8, alpha=0.9))
    for n in x:
        ax.text(x[n], y[n], n, ha="center", va="center", fontsize=10,
                bbox=dict(boxstyle="round,pad=0.45", fc="#f9f9f9" if n in kinds else "#e9f2ea", ec="#bbbbbb"))
    ax.set(xlim=(0, 1), ylim=(-0.3, 2.25))
    ax.axis("off")
    ax.set_title("What eats what, on average in a year. Wider: more energy, not to scale. Blue: eats what grows, or cold. "
                 "Orange: hunts, with how many it catches a year.", loc="left", fontsize=12)
    fig.tight_layout()
    fig.savefig(out / "eaten.png", dpi=110)


def places(folder, out):
    rows, land = table(folder, "places"), table(folder, "land")
    step = min(int(r["x"]) for r in land if int(r["x"]) > 0)
    n = max(int(r["x"]) for r in land) // step + 1

    def grid(rows, key):
        g = np.zeros((n, n))
        for r in rows:
            g[int(r["z"]) // step, int(r["x"]) // step] += float(r[key])
        # The north, z = 1500 chunks, on top: the row above the top is the one at the bottom.
        return np.roll(g, n // 2, axis=0)

    # From the middle of the south to the middle of the south, with the coldest in the middle, would hide where the start is.
    ground = grid(land, "land")
    last = max(int(r["year"]) for r in rows)
    kinds = list(dict.fromkeys(r["animal"] for r in table(folder, "populations")))
    seen = {k: {s: grid([r for r in rows if int(r["year"]) == last and r["animal"] == k and r["season"] == s], "count")
                for s in ("summer", "winter")} for k in kinds}
    fig = plt.figure(figsize=(16, 2.75 * -(-len(kinds) // 3)))
    outer = fig.add_gridspec(-(-len(kinds) // 3), 3, wspace=0.12, hspace=0.2, left=0.03, right=0.99, top=0.95, bottom=0.01)
    for i, k in enumerate(kinds):
        inner = outer[i // 3, i % 3].subgridspec(1, 2, wspace=0.04)
        most = max(g.max() for g in seen[k].values())
        for j, (season, g) in enumerate(seen[k].items()):
            ax = fig.add_subplot(inner[j])
            ax.imshow(np.where(ground > 0.5, 0.93, 0.8), cmap="gray", vmin=0, vmax=1, interpolation="nearest")
            if most > 0:
                ax.imshow(np.ma.masked_equal(g, 0), cmap=RAMP, norm=LogNorm(0.9, max(most, 2)), interpolation="nearest")
            ax.set_xticks([])
            ax.set_yticks([n * 0.25, n * 0.5, n * 0.75], ["N", "0", "S"] if j == 0 else ["", "", ""], fontsize=8)
            ax.tick_params(length=0)
            title = f"{k}, {season}: {g.sum():,.0f}" if j == 0 else f"{season}: {g.sum():,.0f}"
            ax.set_title(title, loc="left", fontsize=9)
    fig.suptitle(f"Where they live in year {last}. Darker: more of them, by powers of ten up to the most for that kind. "
                 "Dark gray: sea. N: coldest, 0: where players start, S: warmest.", x=0.01, ha="left", fontsize=12)
    fig.savefig(out / "places.png", dpi=100)


if __name__ == "__main__":
    folder = Path(sys.argv[1])
    out = Path(sys.argv[2]) if len(sys.argv) > 2 else folder
    out.mkdir(parents=True, exist_ok=True)
    for draw in (populations, eaten, places):
        draw(folder, out)
