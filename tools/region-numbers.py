#!/usr/bin/env python3
"""Work out the numbers in `sim/src/regions/kinds.rs`, and how well animals find what they eat in `sim/src/species.rs`, and
write them there. Usage: tools/region-numbers.py

Change the numbers here, never those there. What each kind eats is the list in `species.rs`: this fails if it isn't the same here. To see what a change does: run this, then `taiga regions FOLDER`, then
`tools/plot-regions.py FOLDER`.

A kind breaks even where how well it eats, times how much there is per chunk, is what one needs in a day: `dies` x `kcal` /
`keeps`, and more in the cold: see `BURNS`. Of what isn't an animal it has to eat more, as it only gets a part of
that: `gets`. So how well it eats comes from how little there may be for it to break even, and how much grows comes from how many
animals should live on it. Only for food that isn't really there, though: of grass, twigs, trees, berries, honey, fungi and cones,
there's as much as the plants and bees' nests are worth that world generation puts there, see `sim/src/regions/lie.rs`.

In caves, a chunk is 256 blocks of dark floor, however many chunks those are in.
"""
import re
from pathlib import Path

FILE = Path(__file__).parent.parent / "sim/src/regions/kinds.rs"
SPECIES = Path(__file__).parent.parent / "sim/src/species.rs"
# How many kcal animals get out of each in what they eat that isn't an animal, but for those with a `gets` of their own.
GETS = 0.5
# How much 1 kcal per square meter and year is at most in a chunk. A chunk is 256 square meters, a year is 13 days of summer
# long, and what's eaten bare grows back in 8, but for what's in `LONGER`.
AT_MOST = 256 * 8 / 13
# How well things grow over a year, where they do best.
SUMMER = 0.7
# In caves, it's as warm all year.
BELOW = {"Fungi", "Gnats"}
# What's eaten there takes longer to grow back, by this many times, and so do trees. Grass takes less.
LONGER = dict.fromkeys(BELOW | {"Trees"}, 1.5) | {"Grass": 1 / 2.25}

# How well each food grows on good land, of how well it does where it's best. All caves are as good.
GOOD = {
    "Grass": 0.3, "Twigs": 0.4, "Trees": 0.15, "ShorePlants": 0.4, "Buds": 0.4, "Berries": 0.2, "Honey": 0.2,
    "Nuts": 0.4, "Acorns": 0.4, "SmallSeeds": 0.3, "Worms": 0.4, "Caterpillars": 0.4, "Flies": 0.65, "Roots": 0.4,
    "Fungi": 1, "Gnats": 1, "WaterLife": 1, "Shrimp": 1,
    "Cones": 0.4,
}

# How much of what those that eat it would need it feeds, for food that's poorer than that. They find it just as easily.
FEEDS = {"Berries": 0.25}

# Players need 2,000 kcal a day, and all else is in proportion to that. So animals have about a ninth of what real ones do.
# - `goes`, `kcal`, `keeps`, `dies`, `grows`, `flows` and `starts` are as in `Kind`.
# - `gets` is as in `Kind` too. Of squirrels, chipmunks and robins, it's half as much as of others, so that half as many live
#   on the same food. Hares are worth twice as much instead, as wolves live on them: half as many feed as many wolves.
# - `supports`: how many should live on good land, per chunk, if nothing hunts them. The food grows to be enough for that.
# - `eats`: how much of what one needs it gets from each food when there's only `scarce` of all that there can be. It breaks
#   even there if these add up to 1.
#   Or it's that and how many kcal there are per chunk then, for what's in patches that it goes from one to the next of.
# - `hunts`: the same, and how many of those there are per chunk then.
KINDS = [
    dict(name="deer", goes="Walks", kcal=15600, keeps=0.5, dies=0.01, grows=0.03, flows=0,
         starts=65, supports=0.035, scarce=0.325,
         eats={"Grass": 0.9, "Twigs": 0.1}),
    dict(name="hare", goes="Walks", kcal=800, keeps=0.5, dies=0.04, grows=0.07, flows=1.5,
         starts=0.525, supports=0.25,
         eats={"Grass": 0.1, "Twigs": 0.9}),
    dict(name="wolf", goes="Walks", kcal=6440, keeps=0.12, dies=0.02, grows=0.03, flows=12,
         starts=0.008,
         hunts={"deer": (0.5, 0.05), "hare": (1, 0.1125), "beaver": (0.05, 0.015), "sheep": (0.3, 0.05),
                "moose": (0.05, 0.006)}),
    # Like brown bears in Sweden, which get about 45% of their energy from berries, 14-30% from moose, mostly calves and
    # carcasses, 14-22% from insects and 12-18% from greens (Dahle et al. 1998), but with salmon, as in Alaska. Honey stands
    # for insects, too. They find less of each than these parts say, so those add up to over 1: `taiga regions` tells what
    # they eat in the end. Where there are pines, bears eat a lot of their seeds, mostly out of what squirrels stored. One needs 1,100 kcal a day. It lives mostly on plants, so it keeps nearly as much of what it eats
    # as those that only do.
    dict(name="bear", goes="Walks", kcal=33300, keeps=0.45, dies=0.015, grows=0.03, flows=5,
         starts=0.017, supports=0.0075,
         eats={"Berries": (0.45, 4.1), "Honey": 0.12, "Cones": 0.15, "Grass": 0.06},
         hunts={"deer": (0.5, 0.025), "salmon": (0.6, 0.05), "moose": (0.05, 0.006)}),
    dict(name="beaver", goes="Walks", kcal=3330, keeps=0.5, dies=0.04, grows=0.05, flows=1.5,
         starts=0.17, supports=0.025,
         eats={"Trees": 0.9, "Grass": 0.05}),
    dict(name="rat", goes="Walks", kcal=43.3, keeps=0.5, dies=0.08, grows=0.07, flows=1.5,
         starts=0.355, supports=0.15,
         eats={"Roots": 0.94, "Berries": 0.06, "Grass": 0.03}),
    dict(name="chipmunk", goes="Walks", kcal=43.3, gets=0.25, keeps=0.5, dies=0.06, grows=0.07, flows=1.5,
         starts=0.1875, supports=0.0625,
         eats={"Nuts": 0.94, "Berries": 0.06, "Grass": 0.03}),
    dict(name="grouse", goes="Flies", kcal=111, keeps=0.5, dies=0.06, grows=0.07, flows=1.5,
         starts=0.185, supports=0.06,
         eats={"Buds": 0.94, "Berries": 0.06, "Grass": 0.03}),
    dict(name="jay", goes="Flies", kcal=12.2, keeps=0.5, dies=0.06, grows=0.07, flows=1.5,
         starts=0.3, supports=0.075,
         eats={"Acorns": 0.94, "Berries": 0.06, "Grass": 0.03}),
    dict(name="great tit", goes="Flies", kcal=2.89, keeps=0.5, dies=0.06, grows=0.07, flows=1.5,
         starts=0.37, supports=0.1,
         eats={"Caterpillars": 1}),
    dict(name="warbler", goes="Flies", kcal=2.89, keeps=0.5, dies=0.06, grows=0.07, flows=1.5,
         starts=0.225, supports=0.1,
         eats={"Flies": 1}),
    dict(name="chaffinch", goes="Flies", kcal=2.89, keeps=0.5, dies=0.06, grows=0.07, flows=1.5,
         starts=0.55, supports=0.1,
         eats={"SmallSeeds": 1}),
    dict(name="robin", goes="Flies", kcal=2.89, gets=0.25, keeps=0.5, dies=0.06, grows=0.07, flows=1.5,
         starts=0.19, supports=0.05,
         eats={"Worms": 1}),
    dict(name="owl", goes="Flies", kcal=156, keeps=0.08, dies=0.04, grows=0.05, flows=12,
         starts=0.00425,
         hunts={"rat": (0.7, 0.06), "chipmunk": (0.15, 0.06), "hare": (0.05, 0.0375), "grouse": (0.05, 0.05),
                "jay": (0.03, 0.05), "great tit": (0.01, 0.05), "warbler": (0.01, 0.05), "chaffinch": (0.01, 0.05), "robin": (0.01, 0.05)}),
    # Small ones it finds about as easily as squirrels, so they're a small part of what it eats, as they weigh little.
    dict(name="eagle", goes="Flies", kcal=778, keeps=0.1, dies=0.02, grows=0.03, flows=4,
         starts=0.01,
         hunts={"perch": (0.45, 0.09), "salmon": (0.3, 0.05), "goose": (0.2, 0.025), "hare": (0.3, 0.05),
                "grouse": (0.35, 0.055), "squirrel": (0.015, 0.05), "chipmunk": (0.012, 0.05), "jay": (0.004, 0.05),
                "great tit": (0.001, 0.05), "warbler": (0.001, 0.05), "chaffinch": (0.001, 0.05), "robin": (0.001, 0.05)}),
    dict(name="goose", goes="Flies", kcal=556, keeps=0.5, dies=0.04, grows=0.05, flows=0,
         starts=43, supports=0.06,
         eats={"ShorePlants": 0.97, "Grass": 0.03}),
    dict(name="perch", goes="Swims", kcal=111, keeps=0.5, dies=0.04, grows=0.15, flows=6,
         starts=1.35, supports=1.25,
         eats={"WaterLife": 1}),
    dict(name="pike", goes="Swims", kcal=1110, keeps=0.3, dies=0.0078, grows=0.026, flows=10,
         starts=0.0275,
         hunts={"perch": (1, 0.325)}),
    dict(name="salmon", goes="Swims", kcal=889, keeps=0.5, dies=0.04, grows=0.05, flows=6,
         starts=0.2, supports=0.1475,
         eats={"Shrimp": 1}),
    # Those in caves go to others by another rule: see `sim/src/regions/caves.rs`.
    dict(name="bat", goes="Flies", kcal=4.44, keeps=0.5, dies=0.06, grows=0.07, flows=0,
         starts=1.1, supports=1.5,
         eats={"Gnats": 1}),
    # Few fungi grow in a cave, so whatever is big there has to live slowly: it needs little, and has few young.
    dict(name="beetle", goes="Walks", kcal=1110, keeps=0.5, dies=0.002, grows=0.03, flows=0,
         starts=1.2, supports=3,
         eats={"Fungi": 1}),
    dict(name="salamander", goes="Walks", kcal=444, keeps=0.4, dies=0.002, grows=0.02, flows=0,
         starts=0.45,
         hunts={"beetle": (1, 0.65), "bat": (0.02, 0.35)}),
    dict(name="cave spider", goes="Walks", kcal=2670, keeps=0.4, dies=0.0008, grows=0.01, flows=0,
         starts=0.15,
         hunts={"beetle": (1, 0.85), "bat": (0.02, 0.35), "salamander": (0.05, 0.175)}),
    # Only bears eat cones too, or squirrels and chipmunks couldn't both live in the same woods.
    dict(name="squirrel", goes="Walks", kcal=55.6, gets=0.25, keeps=0.5, dies=0.06, grows=0.07, flows=1.5,
         starts=0.15, supports=0.05,
         eats={"Cones": 1}),
    # They eat the same as deer, but only live high up: see `Habits::high` in `sim/src/regions/herds.rs`.
    # What grows there is thin, so they need more of it than deer, or there'd be more and more of them.
    dict(name="sheep", goes="Walks", kcal=5560, keeps=0.5, dies=0.015, grows=0.03, flows=0,
         starts=12, supports=0.06, scarce=0.6,
         eats={"Grass": 1}),
    # It eats what deer do, but more of it is twigs, as they grow where few deer come through. One is worth four deer.
    # These add up to less than 1, as it only does well where little else eats them: or it crowds out hares.
    dict(name="moose", goes="Walks", kcal=62200, keeps=0.5, dies=0.01, grows=0.02, flows=5,
         starts=0.012, supports=0.006,
         eats={"Grass": 0.22, "Twigs": 0.41}),
]
SCARCE = 0.35
# As `grows` has it for the others. Of these, there's as much as the plants are worth, so who eats them doesn't change that.
COUNTED = {"Grass": 70.0, "Twigs": 12.2, "Trees": 6.2, "Berries": 3.8, "Honey": 1.2, "Fungi": 1.94, "Cones": 1.44}
# How many times as much food each needs as where it's warm, on average over a year and all that there are: see `burns` in
# `sim/src/cold.rs`. `taiga regions FOLDER 1 2` measures it, in year 1 of `burns.csv`: copy it from there if the climate,
# `SHIVERS`, what a kind stands or where it shelters changes. These are from before there was more food for the cold, and
# since then it's up to 0.02 more, as others live elsewhere: that little doesn't matter.
BURNS = {
    "deer": 1.11, "hare": 1.18, "wolf": 1.1, "bear": 1.1, "beaver": 1.06, "rat": 1.22, "chipmunk": 1.23, "grouse": 1.18,
    "jay": 1.14, "great tit": 1.14, "warbler": 1.14, "chaffinch": 1.12, "robin": 1.12, "owl": 1.09, "eagle": 1.1,
    "goose": 1.08, "perch": 1.07, "pike": 1.05, "salmon": 1.02, "bat": 1.02, "beetle": 1.02, "salamander": 1.01,
    "cave spider": 1.01, "squirrel": 1.14, "sheep": 1.12, "moose": 1.11,
}


def short(number):
    return float(f"{number:.2g}")


def needs(kind):
    """How much one needs in a day, in kcal, on average over a year."""
    return kind["dies"] * BURNS[kind["name"]] * kind["kcal"] / kind["keeps"]


def gets(kind):
    """How many kcal it gets out of each that it eats."""
    return kind.get("gets", GETS)


def grows():
    """How much of each food grows in a year where it's best, in kcal per square meter."""
    most = dict.fromkeys(GOOD, 0)
    for kind in KINDS:
        for food, part in kind.get("eats", {}).items():
            if food in COUNTED:
                continue
            warm = 1 if food in BELOW else SUMMER
            left = 1 - kind.get("scarce", SCARCE)
            most[food] += part * kind["supports"] * needs(kind) / gets(kind) / (256 / 13 * GOOD[food] * warm * left)
    return {food: COUNTED.get(food, short(kcal)) for food, kcal in most.items()}


def finds(kind, foods):
    """How well it finds each that it eats, by what that is in `species.rs`."""
    kcal = {k["name"]: k["kcal"] for k in KINDS}
    all = {}
    for food, part in kind.get("eats", {}).items():
        part, there = part if isinstance(part, tuple) else (part, None)
        there = there or foods[food] / FEEDS.get(food, 1) * AT_MOST * LONGER.get(food, 1) * GOOD[food] * kind.get("scarce", SCARCE)
        all[f"Wild(Wild::{food}"] = short(part * needs(kind) / gets(kind) / there)
    for prey, (part, there) in kind.get("hunts", {}).items():
        all[f"Prey(Kind::{prey.title().replace(' ', '')}"] = short(part * needs(kind) / (there * kcal[prey]))
    return all


def with_finds(code, kind, foods):
    """`species.rs` with the numbers of a kind in it."""
    start = code.index(f'const {kind["name"].upper().replace(" ", "_")}: Species')
    start = code.index("eats: &[", start)
    end = code.index("]", start)
    numbers, its = finds(kind, foods), code[start:end]
    listed = re.findall(r"Food::((?:Wild|Prey)\(\w+::\w+)", its)
    assert sorted(listed) == sorted(numbers), f'{kind["name"]}: {sorted(set(listed) ^ set(numbers))} is only here or there'
    its = re.sub(r"Food::((?:Wild|Prey)\(\w+::\w+), [\d.e-]+", lambda m: f"Food::{m[1]}, {numbers[m[1]]}", its)
    return code[:start] + its + code[end:]


def row(kind):
    """What `Kind` it is."""
    return (
        f'    Kind {{ name: "{kind["name"]}", goes: Goes::{kind["goes"]}, kcal: {float(kind["kcal"])}, '
        f'gets: {gets(kind)}, keeps: {kind["keeps"]}, dies: {kind["dies"]}, grows: {kind["grows"]},\n'
        f'        flows: {float(kind["flows"])}, starts: {float(kind["starts"])} }},\n'
    )


def main():
    foods, code = grows(), FILE.read_text()
    order = re.findall(r"^    (\w+),$", code[code.index("pub enum Food"):code.index("pub const FOOD:")], re.M)
    assert order == list(GOOD), "the foods here are in another order than in `Food`"
    start = code.index("pub const FOODS")
    end = code.index("];", start)
    kcal = iter(foods.values())
    listed = re.sub(r'(\("[^"]+", )[\d.]+', lambda m: f"{m[1]}{next(kcal)}", code[start:end])
    code = code[:start] + listed + code[end:]
    start = code.index("= [\n", code.index("pub static KINDS")) + 4
    code = code[:start] + "".join(row(kind) for kind in KINDS) + code[code.index("];", start):]
    FILE.write_text(code)
    species = SPECIES.read_text()
    for kind in KINDS:
        species = with_finds(species, kind, foods)
    SPECIES.write_text(species)


if __name__ == "__main__":
    main()
