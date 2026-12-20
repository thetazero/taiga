#!/usr/bin/env -S uv run --script
# /// script
# dependencies = ["matplotlib", "numpy"]
# ///
"""Draw what `taiga regions FOLDER` wrote there: how many of each animal there are over the years, what eats what, and where
they live. Usage: tools/plot-regions.py FOLDER [OUT_FOLDER] [ROW]

With a ROW, what eats what is only of the 10 rows of squares from there on. Players start at 0, 20 is the warm south, and 70
the cold north."""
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

# Each food and animal has the same color everywhere.
COLORS = {
    "grass": "#7cb342", "twigs": "#a1887f", "bark by water": "#6d4c41", "buds": "#aed581", "berries": "#c2185b",
    "honey": "#f9a825", "nuts": "#8d6e63", "acorns": "#bf9b5a", "seeds": "#d4b106", "small seeds": "#e6cf5c",
    "worms": "#d98c8c", "caterpillars": "#66bb6a", "flying insects": "#90a4ae", "insects": "#5c6bc0",
    "scraps and roots": "#b0793c", "water plants": "#26a69a", "small water life": "#4dd0e1",
    "small sea life": "#0277bd", "plants by water": "#26a69a", "fungi in caves": "#8d8d5a", "gnats in caves": "#b0bec5",
    "bat": "#5e4b8b", "beetle": "#795548", "salamander": "#ff8f00", "cave spider": "#37474f", "bear": "#5d2e0c", "wolf": "#546e7a", "ice dragon": "#29b6f6", "owl": "#7e57c2",
    "eagle": "#ef6c00", "deer": "#c77b30", "hare": "#b39d7a", "rat": "#78716c", "chipmunk": "#e59866",
    "beaver": "#212121", "grouse": "#9c6b9e", "jay": "#3f7fd9", "great tit": "#c0ca33", "warbler": "#9ccc65",
    "chaffinch": "#ec8f8f", "robin": "#e53935", "goose": "#8fa3ad", "perch": "#2e9e73", "pike": "#33691e",
    "salmon": "#fa8072",
}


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


def eaten(folder, out, row=None):
    """What each eats over a line, and what eats it under the line, by year. What isn't eaten of what grows is gray."""
    eats, eaten_by = defaultdict(lambda: defaultdict(float)), defaultdict(lambda: defaultdict(float))
    rows = [r for r in table(folder, "eaten") if row is None or int(r["row"]) == row]
    years = max(int(r["year"]) for r in rows) + 1
    for r in rows:
        year, kcal = int(r["year"]), float(r["kcal"])
        eats[r["eater"]][r["food"], year] += kcal
        eaten_by[r["food"]][r["eater"], year] += kcal
    grows = defaultdict(float)
    for r in table(folder, "grows"):
        if row is None or int(r["row"]) == row:
            grows[r["food"]] += float(r["kcal"])
    x = np.arange(1, years + 1)

    def half(ax, parts, sign, both, most=None):
        """Draw one side of the line. Returns how much it was in the first year and in the last."""
        by_year = {n: np.array([parts.get((n, y), 0) for y in range(years)]) for n in {n for n, _ in parts}}
        names = sorted(by_year, key=lambda n: -by_year[n].sum())
        bars = [(n, by_year[n], COLORS.get(n, DIM)) for n in names[:5]]
        if names[5:]:
            bars.append((f"{len(names) - 5} more", sum(by_year[n] for n in names[5:]), "#a8adb3"))
        total = sum(by_year.values())
        if most:
            ax.bar(x, [sign] * years, 0.8, bottom=sign * 0.07, color="#e6e8ea")
        base = np.full(years, sign * 0.07)
        for _, kcal, color in bars:
            ax.bar(x, sign * kcal / (most or total.max()), 0.8, bottom=base, color=color, edgecolor="white", lw=0.4)
            base = base + sign * kcal / (most or total.max())
        # In the order that they're stacked in.
        labels = [(n, c) for n, _, c in bars][::-sign] + ([("not eaten", "#9aa0a6")] if most else [])
        step = 0.2 if both else 0.11
        for i, (name, color) in enumerate(labels):
            y = 1 - i * step if sign > 0 else -1 + (len(labels) - 1 - i) * step
            ax.text(years + 0.75, y, name, color=color, fontsize=8, va="center", weight="bold")
        return total[0], total[-1]

    kinds = list(dict.fromkeys(r["animal"] for r in table(folder, "populations")))
    parts = [("Hunters that nothing hunts", [k for k in kinds if k not in eaten_by]),
             ("Prey", [k for k in kinds if k in eaten_by]), ("What grows", [f for f in grows if f in eaten_by])]
    columns = 5
    count = sum(-(-len(names) // columns) for _, names in parts)
    fig, axes = plt.subplots(count, columns, figsize=(20, 3.1 * count))
    for ax in axes.flat:
        ax.axis("off")
    first = 0
    for title, names in parts:
        axes[first, 0].text(0, 1.33, title, transform=axes[first, 0].transAxes, fontsize=13)
        for i, name in enumerate(names):
            ax = axes[first + i // columns, i % columns]
            ax.axis("on")
            ax.spines[:].set_visible(False)
            ax.tick_params(length=0, labelsize=7)
            has, had = name in eats, name in eaten_by
            ax.set_xticks(x if years <= 10 else x[4::5])
            ax.set(yticks=[], xlim=(0.4, years * 1.62), ylim=(-1.12 if had else -0.02, 1.12 if has else 0.02))
            ax.plot([0.4, years + 0.6], [0, 0], color=INK, lw=1)
            says = []
            if has:
                start, end = half(ax, eats[name], 1, had)
                says.append(f"eats {short(start)} → {short(end)}")
                ax.text(0.25, 0.55, "EATS", rotation=90, ha="right", va="center", fontsize=7, color=DIM)
            if had:
                start, end = half(ax, eaten_by[name], -1, has, grows.get(name))
                of = f" of {short(grows[name])}" if name in grows else ""
                says.append(f"loses {short(start)} → {short(end)}{of}")
                ax.text(0.25, -0.55, "EATEN BY", rotation=90, ha="right", va="center", fontsize=7, color=DIM)
            ax.set_title(name, loc="left", fontsize=11, weight="bold", pad=15)
            ax.text(0, 1.02, "   ".join(says) + " kcal a year", transform=ax.transAxes, fontsize=7.5, color=DIM)
        first += -(-len(names) // columns)
    fig.suptitle("Over the line: what it eats. Under the line: what eats it. One bar per year. "
                 "The two sides have different scales."
                 + ("" if row is None else f" Only from {row} to {row + 9} squares south of the start."), x=0.01, ha="left", fontsize=14)
    fig.tight_layout(rect=(0, 0, 1, 0.985), h_pad=2.6)
    fig.savefig(out / ("eaten.png" if row is None else f"eaten-{row}.png"), dpi=130)
    plt.close(fig)


def places(folder, out):
    rows, squares = table(folder, "places"), 100

    def grid(rows, key):
        g = np.zeros((squares, squares))
        for r in rows:
            g[int(r["z"]), int(r["x"])] += float(r[key])
        # The start in the middle, and the north on top.
        return np.roll(g, squares // 2, axis=0)

    ground = grid(table(folder, "land"), "land")
    kinds = list(dict.fromkeys(r["animal"] for r in table(folder, "populations")))
    fig, axes = plt.subplots(-(-len(kinds) // 5), 5, figsize=(17, 3.6 * -(-len(kinds) // 5)))
    for ax in axes.flat:
        ax.axis("off")
    for ax, k in zip(axes.flat, kinds):
        g = grid([r for r in rows if r["animal"] == k], "count")
        ax.axis("on")
        ax.imshow(np.where(ground > 0.5, 0.95, 0.8), cmap="gray", vmin=0, vmax=1, interpolation="nearest")
        ax.imshow(np.ma.masked_equal(g, 0), cmap=RAMP, norm=LogNorm(0.9, max(g.max(), 2)), interpolation="nearest")
        ax.set(xticks=[], yticks=[squares * 0.25, squares * 0.5, squares * 0.75])
        ax.set_yticklabels(["N", "0", "S"], fontsize=8)
        ax.tick_params(length=0)
        ax.set_title(f"{k}: {g.sum():,.0f}, at most {g.max():,.0f} in a square", loc="left", fontsize=9)
    fig.suptitle("Where they live at the end. Darker: more of them, by powers of ten up to the most for that kind. "
                 "Dark gray: sea. N: coldest, 0: where players start, S: warmest.", x=0.01, ha="left", fontsize=12)
    fig.tight_layout(rect=(0, 0, 1, 0.98))
    fig.savefig(out / "places.png", dpi=100)


if __name__ == "__main__":
    folder = Path(sys.argv[1])
    out = Path(sys.argv[2]) if len(sys.argv) > 2 else folder
    out.mkdir(parents=True, exist_ok=True)
    for draw in (populations, eaten, places):
        draw(folder, out)
    if len(sys.argv) > 3:
        eaten(folder, out, int(sys.argv[3]))
