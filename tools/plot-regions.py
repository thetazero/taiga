#!/usr/bin/env -S uv run --script
# /// script
# dependencies = ["matplotlib", "numpy"]
# ///
"""Draw what `taiga regions FOLDER` wrote there: how many of each animal there are over the years, why that changes, what eats
what, where they live, how herds do, and how a place that's hunted empty fills up again.
Usage: tools/plot-regions.py FOLDER [OUT_FOLDER] [ROW]

Hunting a place empty is only tried with `taiga regions FOLDER SEED YEARS trials`. With a ROW, why numbers change and what
eats what is also drawn for only the 10 rows of squares from there on. Players start at 0, 20 is the warm south, and 70 the
cold north."""
import csv, sys
from collections import defaultdict
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np
from matplotlib.animation import FuncAnimation, PillowWriter
from matplotlib.colors import LinearSegmentedColormap, LogNorm

BLUE, ORANGE, INK, DIM, GRID = "#257de0", "#f47230", "#191919", "#666666", "#e4e4e4"
RAMP = LinearSegmentedColormap.from_list("blue", ["#b6d5f8", "#6aabf1", "#257de0", "#1757ac", "#0a2a58"])
# More of them, starved, eaten and frozen.
GREW, STARVED, EATEN, FROZE = "#6aabf1", "#c9ccd1", "#f47230", "#0a2a58"
plt.rcParams.update({"font.family": "DejaVu Sans", "text.color": INK, "axes.labelcolor": DIM, "xtick.color": DIM,
                     "ytick.color": DIM, "axes.edgecolor": GRID, "font.size": 9})

# Each food and animal has the same color everywhere.
COLORS = {
    "grass": "#7cb342", "twigs": "#a1887f", "trees by water": "#6d4c41", "buds": "#aed581", "berries": "#c2185b",
    "honey": "#f9a825", "nuts": "#8d6e63", "acorns": "#bf9b5a", "seeds": "#d4b106", "small seeds": "#e6cf5c",
    "worms": "#d98c8c", "caterpillars": "#66bb6a", "flying insects": "#90a4ae", "insects": "#5c6bc0",
    "scraps and roots": "#b0793c", "water plants": "#26a69a", "small water life": "#4dd0e1",
    "shrimp": "#0277bd", "plants by water": "#26a69a", "fungi in caves": "#8d8d5a", "gnats in caves": "#b0bec5",
    "bat": "#5e4b8b", "beetle": "#795548", "salamander": "#ff8f00", "cave spider": "#37474f", "bear": "#5d2e0c", "wolf": "#546e7a", "ice dragon": "#29b6f6", "owl": "#7e57c2",
    "eagle": "#ef6c00", "deer": "#c77b30", "hare": "#b39d7a", "rat": "#78716c", "chipmunk": "#e59866",
    "beaver": "#212121", "grouse": "#9c6b9e", "jay": "#3f7fd9", "great tit": "#c0ca33", "warbler": "#9ccc65",
    "chaffinch": "#ec8f8f", "robin": "#e53935", "goose": "#8fa3ad", "perch": "#2e9e73", "pike": "#33691e",
    "salmon": "#fa8072", "squirrel": "#b7410e", "cones": "#7b4a2b",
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
    parts = [("Hunters that nothing hunts", [k for k in kinds if k in eats and k not in eaten_by]),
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


def year(folder, out):
    """The same on each day of the last year, as an animation. What lives in caves isn't in it, nor are dragons."""
    days, squares, hidden = 24, 100, ("ice dragon", "bat", "beetle", "salamander", "cave spider")
    kinds = [k for k in dict.fromkeys(r["animal"] for r in table(folder, "populations")) if k not in hidden]
    grids = {k: np.zeros((days, squares, squares)) for k in kinds}
    for r in table(folder, "year"):
        if r["animal"] in grids:
            grids[r["animal"]][int(r["day"]), int(r["z"]), int(r["x"])] += float(r["count"])
    ground = np.zeros((squares, squares))
    for r in table(folder, "land"):
        ground[int(r["z"]), int(r["x"])] = float(r["land"])
    # The start in the middle, and the north on top.
    ground = np.roll(ground, squares // 2, axis=0)
    fig, axes = plt.subplots(-(-len(kinds) // 7), 7, figsize=(17, 2.75 * -(-len(kinds) // 7) + 0.6))
    for ax in axes.flat:
        ax.axis("off")
    maps = []
    for ax, k in zip(axes.flat, kinds):
        g = np.roll(grids[k], squares // 2, axis=1)
        ax.axis("on")
        ax.imshow(np.where(ground > 0.5, 0.95, 0.8), cmap="gray", vmin=0, vmax=1, interpolation="nearest")
        shown = ax.imshow(np.ma.masked_equal(g[0], 0), cmap=RAMP, norm=LogNorm(0.9, max(g.max(), 2)), interpolation="nearest")
        ax.set(xticks=[], yticks=[squares * 0.25, squares * 0.5, squares * 0.75])
        ax.set_yticklabels(["N", "0", "S"], fontsize=8)
        ax.tick_params(length=0)
        maps.append((ax, k, g, shown))
    title = fig.suptitle("", x=0.01, ha="left", fontsize=13)
    fig.text(0.99, 0.985, "Darker: more of them, by powers of ten. Dark gray: sea. N: coldest, 0: where players start, S: warmest.",
             ha="right", va="top", fontsize=9, color=DIM)
    fig.tight_layout(rect=(0, 0, 1, 0.96))

    def show(day):
        season = "summer" if day < 5 else "autumn" if day < 9 else "winter" if day < 19 else "spring"
        title.set_text(f"Day {day + 1} of {days}: {season}")
        for ax, k, g, shown in maps:
            shown.set_data(np.ma.masked_equal(g[day], 0))
            ax.set_title(f"{k}: {g[day].sum():,.0f}", loc="left", fontsize=9)

    FuncAnimation(fig, show, frames=days).save(out / "year.gif", writer=PillowWriter(fps=2), dpi=75)
    plt.close(fig)


def changes(folder, out, row=None):
    """Why there are more or fewer of each kind, by year."""
    rows = [r for r in table(folder, "changes") if row is None or int(r["row"]) == row]
    years = max(int(r["day"]) for r in rows) // 24 + 1
    parts = ("grew", "starved", "eaten", "froze")
    sums = defaultdict(lambda: {part: np.zeros(years) for part in parts})
    counts = defaultdict(lambda: np.zeros(years * 24))
    for r in rows:
        day = int(r["day"])
        counts[r["animal"]][day] += float(r["count"])
        for part in parts:
            sums[r["animal"]][part][day // 24] += float(r[part])
    x, high = np.arange(years) + 0.5, -(-len(counts) // 4)
    fig, axes = plt.subplots(high, 4, figsize=(17, 2.5 * high))
    for ax in axes.flat:
        ax.axis("off")
    for ax, (name, count) in zip(axes.flat, counts.items()):
        ax.axis("on")
        bare(ax)
        by = sums[name]
        ax.bar(x, by["grew"], 0.8, color=GREW)
        ax.bar(x, -by["starved"], 0.8, color=STARVED)
        ax.bar(x, -by["eaten"], 0.8, bottom=-by["starved"], color=EATEN)
        ax.bar(x, -by["froze"], 0.8, bottom=-by["starved"] - by["eaten"], color=FROZE)
        ax.plot(np.arange(years * 24) / 24, count, color=INK, lw=1.2)
        ax.axhline(0, color=INK, lw=0.8)
        ax.set_title(name, loc="left", fontsize=10, weight="bold", pad=14)
        last = " · ".join(f"{part} {short(by[part][-1])}" for part in parts)
        ax.text(0, 1.03, f"{short(count[0])} → {short(count[-1])}, last year: {last}", transform=ax.transAxes, fontsize=7.5,
                color=DIM)
        ax.yaxis.set_major_locator(plt.MaxNLocator(4))
        ax.yaxis.set_major_formatter(lambda v, _: short(abs(v)))
        ax.grid(axis="y", color=GRID, lw=0.6)
        ax.set_axisbelow(True)
        ax.tick_params(length=0, labelsize=7)
        ax.set_xlim(0, years)
    where = "" if row is None else f" Only from {row} to {row + 9} squares south of the start."
    fig.suptitle("Why there are more or fewer, by year. Black line: how many there are." + where, x=0.01, ha="left", fontsize=12)
    handles = [plt.Rectangle((0, 0), 1, 1, color=c) for c in (GREW, STARVED, EATEN, FROZE)]
    fig.legend(handles, ["had enough to eat: this many more", "starved", "eaten", "froze"], loc="upper right", ncols=4, frameon=False)
    fig.tight_layout(rect=(0, 0, 1, 0.985))
    fig.savefig(out / ("changes.png" if row is None else f"changes-{row}.png"), dpi=110)
    plt.close(fig)


def bank(folder, out):
    """How full the banks of beavers are over the last year, from north to south, and how many of them are too cold to cut trees."""
    rows = table(folder, "bank")
    last = max(int(r["day"]) for r in rows) // 24 * 24
    bands = defaultdict(lambda: np.zeros((3, 24)))
    for r in rows:
        if int(r["day"]) >= last:
            bands[int(r["row"])][:, int(r["day"]) - last] = [float(r[k]) for k in ("has", "full", "holed_up")]
    # The bank is full at the same for each of them.
    one = 35259
    bands = {row: b for row, b in bands.items() if b[1].max() > 50 * one}
    high = -(-len(bands) // 4)
    fig, axes = plt.subplots(high, 4, figsize=(15, 2.6 * high), squeeze=False)
    for ax in axes.flat:
        ax.axis("off")
    for ax, (row, (has, full, cold)) in zip(axes.flat, bands.items()):
        ax.axis("on")
        bare(ax)
        ax.bar(np.arange(24) + 0.5, cold * one / full, 1, color="#d6e6f5")
        ax.plot(np.arange(24) + 0.5, has / full, color=BLUE, lw=1.8)
        ax.axhline(1, color=DIM, lw=0.8, ls=(0, (4, 3)))
        ax.set_title(f"rows {row} to {row + 9}: {short(full[0] / one)} beavers", loc="left", fontsize=10)
        ax.set(ylim=(0, 1.25), xlim=(0, 24), yticks=[0, 0.5, 1], yticklabels=["0", "half", "full"])
        ax.tick_params(length=0)
    fig.suptitle("How full the banks of beavers are over the last year. Light blue: how many of them are where it's too cold to cut "
                 "trees.\nPlayers start at row 0, 20 is the warm south, and 70 the cold north.", x=0.01, ha="left", fontsize=12)
    fig.supxlabel("day of the year", color=DIM, fontsize=9)
    fig.tight_layout()
    fig.savefig(out / "bank.png", dpi=110)
    plt.close(fig)


def herds(folder, out):
    """How many herds there are and how big, by how far south, in the last year."""
    rows = [{**r, "year": int(r["day"]) // 24} for r in table(folder, "herds") if int(r["day"]) % 24 == 4]
    last = max(int(r["year"]) for r in rows)
    kinds = list(dict.fromkeys(r["animal"] for r in rows))
    fig, axes = plt.subplots(2, len(kinds), figsize=(17, 7), squeeze=False)
    for (top, low), name in zip(axes.T, kinds):
        of = [r for r in rows if r["animal"] == name]
        sizes = defaultdict(list)
        for r in of:
            if int(r["year"]) == last:
                sizes[int(r["z"]) // 10 * 10].append(float(r["size"]))
        # From the start south, around the world, and back to it.
        bands = range(0, 100, 10)
        some = [b for b in bands if sizes[b]]
        top.boxplot([sizes[b] for b in some], positions=some, widths=6, whis=(0, 100), patch_artist=True,
                    boxprops={"facecolor": RAMP(0.2), "edgecolor": BLUE}, medianprops={"color": INK})
        top.set_yscale("log")
        top.yaxis.set_major_formatter(lambda v, _: short(v))
        for b in some:
            top.text(b, 1.01, len(sizes[b]), transform=top.get_xaxis_transform(), ha="center", fontsize=8, color=DIM)
        top.set_xticks(bands, bands)
        top.set_xlim(-6, 96)
        top.set_title(f"{name}: sizes of herds in year {last + 1}, and how many", loc="left", fontsize=10, pad=16)
        top.set_xlabel("squares south of the start (20 to 39 is the warm south, 60 to 89 the cold north)")
        for south, color in ((True, BLUE), (False, ORANGE)):
            here = [r for r in of if (20 <= int(r["z"]) < 40) == south]
            by_year = [sum(float(r["size"]) for r in here if int(r["year"]) == y) for y in range(last + 1)]
            low.plot(range(1, last + 2), by_year, color=color, lw=1.6, label="in the warm south" if south else "elsewhere")
        low.set_ylim(0)
        low.yaxis.set_major_formatter(lambda v, _: short(v))
        low.set_title(f"{name}: how many, by year", loc="left", fontsize=10)
        low.legend(frameon=False, fontsize=8)
        for ax in (top, low):
            bare(ax)
            ax.grid(axis="y", color=GRID, lw=0.6)
            ax.tick_params(length=0)
    fig.tight_layout()
    fig.savefig(out / "herds.png", dpi=110)
    plt.close(fig)


def dragons(folder, out):
    """How many ice dragons there are, and what became of them, by year."""
    rows = table(folder, "dragons")
    years = [int(r["year"]) for r in rows]
    fig, (left, right) = plt.subplots(1, 2, figsize=(13, 3.6))
    for name, color in (("dragons", BLUE), ("nests", ORANGE)):
        left.plot(years, [int(r[name]) for r in rows], color=color, lw=1.6, label=name if name == "dragons" else "with a nest")
    for name, color in (("born", GREW), ("starved or old", DIM), ("killed", EATEN), ("melted", FROZE)):
        right.plot(years[1:], np.cumsum([int(r[name]) for r in rows[1:]]), color=color, lw=1.6, label=name)
    for ax, title in ((left, "Ice dragons"), (right, "Ice dragons: what became of them since the start")):
        bare(ax)
        ax.set_title(title, loc="left", fontsize=10)
        ax.set_ylim(0)
        ax.set_xlabel("years")
        ax.xaxis.set_major_locator(plt.MaxNLocator(8, integer=True))
        ax.grid(axis="y", color=GRID, lw=0.6)
        ax.tick_params(length=0)
        ax.legend(frameon=False, fontsize=8)
    fig.tight_layout()
    fig.savefig(out / "dragons.png", dpi=110)
    plt.close(fig)


def refill(folder, out):
    if not (folder / "refill.csv").exists():
        return
    counts = defaultdict(list)
    for r in table(folder, "refill"):
        counts[r["animal"]].append(float(r["count"]))
    counts = {name: np.array(c) for name, c in counts.items() if np.mean(c[:24]) >= 1}
    high = -(-len(counts) // 5)
    fig, axes = plt.subplots(high, 5, figsize=(17, 2.1 * high), squeeze=False)
    for ax in axes.flat:
        ax.axis("off")
    for ax, (name, count) in zip(axes.flat, counts.items()):
        ax.axis("on")
        bare(ax)
        was = np.mean(count[:24])
        ax.plot(np.arange(len(count)) / 24 - 1, count, color=BLUE, lw=1.4)
        ax.axhline(was, color=DIM, lw=0.8, ls=(0, (4, 3)))
        ax.set_title(f"{name}: of {short(was)}, {count[48] / was:.0%} are back after a year", loc="left", fontsize=9)
        ax.set_ylim(0)
        ax.yaxis.set_major_locator(plt.MaxNLocator(3))
        ax.grid(axis="y", color=GRID, lw=0.6)
        ax.tick_params(length=0, labelsize=7)
    fig.suptitle("How many live in 3 by 3 squares near the start, which are hunted empty at year 0. Dashed: how many there were.",
                 x=0.01, ha="left", fontsize=12)
    fig.tight_layout()
    fig.savefig(out / "refill.png", dpi=110)
    plt.close(fig)


if __name__ == "__main__":
    folder = Path(sys.argv[1])
    out = Path(sys.argv[2]) if len(sys.argv) > 2 else folder
    out.mkdir(parents=True, exist_ok=True)
    for draw in (populations, changes, eaten, places, year, bank, herds, dragons, refill):
        draw(folder, out)
    if len(sys.argv) > 3:
        changes(folder, out, int(sys.argv[3]))
        eaten(folder, out, int(sys.argv[3]))
