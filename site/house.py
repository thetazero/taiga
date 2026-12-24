#!/usr/bin/env python3
"""Builds the house on the page in a new world, to take its pictures of: `site/house.py WORLD.taiga`, from the repo's root.

It's by a lake in the world with seed 1. North is -z, and the lake is to the east. How the pictures are taken is in
`site/pictures.sh`."""

import subprocess
import sys
import tempfile

blocks = {}  # What's where, in the order that it's put there.
things = []  # What's in or on something: how many of what, and where.

FLOOR = 54  # People stand on top of that.
WATER = 48
FULL = 999


def put(block, x, y, z):
    blocks.pop((x, y, z), None)
    blocks[x, y, z] = block


def fill(block, xs, ys, zs):
    for x in xs:
        for y in ys:
            for z in zs:
                put(block, x, y, z)


def to(a, b):
    """From one to the other, with both."""
    return range(a, b + 1)


def stairs(of, way):
    """Those that go up that way. The names of spruce ones are shorter."""
    of = of.removesuffix("s")  # Like shingles.
    if way == "north":
        return f"{of} stairs"
    return f"{of.removeprefix('spruce ')} stairs up to the {way}"


def store(item, count, *at):
    things.append(f"{item},{count},{','.join(map(str, at))}")


def foundation(xs, zs, top=FLOOR):
    fill("stone bricks", xs, to(WATER - 2, top), zs)


def roof(of, middle, half, eaves, zs):
    """Two slopes that meet over x = middle, with the eaves half as wide as that away from it."""
    for z in zs:
        for i in range(half):
            put(stairs(of, "east"), middle - half + i, eaves + i, z)
            put(stairs(of, "west"), middle + half - i, eaves + i, z)
        put(of, middle, eaves + half - 1, z)
        put(f"{of.removesuffix('s')} slab", middle, eaves + half, z)


def gable(wall, middle, half, eaves, z, floor):
    """The wall under the end of such a roof."""
    for x in to(middle - half + 1, middle + half - 1):
        fill(wall, [x], range(floor, eaves + half - abs(x - middle)), [z])


# Room for it all, in the hill too.
fill("air", to(241, 259), to(FLOOR + 1, 72), to(504, 537))

# --- The hall: spruce frame, birch walls, and a roof of larch shingles. ---
foundation(to(243, 253), to(514, 526))
foundation(to(254, 255), to(517, 523))
fill("pine planks", to(244, 252), [FLOOR], to(515, 525))
fill("pine planks", to(253, 254), [FLOOR], to(518, 522))

RIDGE = 248
for z in (514, 526):
    gable("birch planks", RIDGE, 6, 59, z, FLOOR + 1)
for x in (243, 253):
    fill("birch planks", [x], to(55, 59), to(515, 525))
# Posts and beams.
for z in (514, 526):
    for x in (243, 253):
        fill("spruce log", [x], to(55, 59), [z])
    fill("spruce log along x", to(244, 252), [58], [z])
    fill("spruce log", [RIDGE], to(59, 63), [z])
for x in (243, 253):
    fill("spruce log along z", [x], [58], to(515, 525))
    for z in (518, 522):
        fill("spruce log", [x], to(55, 59), [z])
# The floor upstairs, on beams.
fill("pine planks", to(244, 252), [58], to(515, 525))
for z in (517, 520, 523):
    fill("spruce log along x", to(244, 252), [58], [z])
roof("larch shingles", RIDGE, 6, 59, to(513, 527))
fill("spruce log along z", [RIDGE], [63], to(515, 523))

# --- The bay, with a gable to the lake. ---
BAY = 520
for z in to(518, 522):
    fill("air", to(249, 254), range(59, min(63, 64 - abs(z - BAY))), [z])
fill("air", to(253, 254), to(55, 57), to(518, 522))
fill("spruce log along z", [253], [58], to(517, 523))
fill("pine planks", [254], [58], to(518, 522))
for z in (517, 523):
    fill("birch planks", [254], to(55, 60), [z])
    fill("spruce log", [253], to(55, 60), [z])
    fill("spruce log", [255], to(55, 60), [z])
fill("spruce log along z", [255], [58], to(518, 522))
fill("glass", [255], to(55, 57), to(518, 522))
for z in to(518, 522):
    fill("glass", [255], range(59, min(63, 64 - abs(z - BAY))), [z])
put("pine door", 255, 55, BAY)
put("top of a pine door", 255, 56, BAY)
put("birch planks", 255, 57, BAY)
put("glass", 254, 56, 517)
put("glass", 254, 56, 523)
for i, y in enumerate(to(60, 63)):
    for x in to(RIDGE + 66 - y, 256):
        put(stairs("larch shingles", "south"), x, y, BAY - 4 + i)
        put(stairs("larch shingles", "north"), x, y, BAY + 4 - i)
fill("larch shingles", to(251, 256), [63], [BAY])
fill("larch shingle slab", to(250, 256), [64], [BAY])

# --- Windows, with shutters. ---
def window(x, ys, zs, out, shutters="larch"):
    fill("glass", [x], ys, zs)
    side = "west" if out > 0 else "east"
    for z in (min(zs) - 1, max(zs) + 1):
        for y in ys:
            put(f"open {shutters} trapdoor hinged on the {side}", x + out, y, z)


window(253, to(56, 57), [515], 1)
window(253, to(56, 57), [525], 1)
window(243, to(56, 57), [516], -1)
window(243, to(56, 57), [520], -1)
for z in (514,):
    fill("glass", to(245, 246), to(60, 61), [z])
    fill("glass", to(250, 251), to(60, 61), [z])
fill("glass", [246, 250], [62], [526])

# --- The fireplace, with a chimney through the ridge. ---
fill("clay bricks", to(247, 249), to(FLOOR, 68), to(524, 526))
fill("air", [248], to(55, 69), [525])
fill("air", to(247, 249), to(55, 56), [524])
put("lit campfire", 248, 55, 525)
fill("clay brick slab", to(247, 249), [69], to(524, 526))
put("air", 248, 69, 525)
fill("stone bricks", to(247, 249), [FLOOR], [523])

# --- In the hall. ---
fill("fur rug", to(247, 249), [55], to(519, 522))
put("larch chair facing east", 246, 55, 523)
put("birch chair facing west", 250, 55, 522)
fill("birch table", to(247, 248), [55], [517])
put("pine chair facing east", 246, 55, 517)
put("larch chair facing west", 249, 55, 517)
put("weathered chair facing west", 254, 55, 522)
put("pine chair facing west", 254, 55, 518)
for y, z in ((56, 518), (56, 522), (56, 523)):
    put("pine shelf facing east", 244, y, z)
put("birch chest", 244, 55, 524)
put("weathered crate", 245, 55, 525)
put("larch crate", 244, 55, 525)
for x in (246, 250):
    put("lit candle on a wall to the south", x, 57, 525)
for y in (57, 60):
    put("lit torch on a wall to the north", 254, y, 518)
    put("lit torch on a wall to the south", 254, y, 522)
# Up through the floor.
for y in to(55, 57):
    put("pine ladder", 252, y, 515)
# Shut, or it would all be too big to be one room, which keeps warm.
put("pine trapdoor", 252, 58, 515)
# Upstairs.
put("bed", 246, 59, 517)
put("head of a bed", 246, 59, 516)
put("bed", 250, 59, 517)
put("head of a bed", 250, 59, 516)
fill("fur rug", to(247, 249), [59], to(516, 518))
put("larch table", 248, 59, 515)
put("birch chair facing east", 252, 59, 520)

# --- The kitchen, of logs, under thatch. ---
foundation(to(244, 252), to(527, 535))
fill("larch planks", to(245, 251), [FLOOR], to(527, 534))
for x in (244, 252):
    fill("pine log along z", [x], to(55, 57), to(527, 534))
gable("pine log along x", RIDGE, 5, 57, 535, FLOOR + 1)
for x in (244, 252):
    fill("spruce log", [x], to(55, 57), [535])
    fill("spruce log", [x], to(55, 57), [527])
fill("spruce log along x", to(245, 251), [58], [535])
roof("thatch", RIDGE, 5, 57, to(527, 536))
fill("spruce log along z", [RIDGE], [60], to(527, 534))
for z in (532,):
    window(252, [56], [z], 1, "pine")
    put("spruce rawhide window", 244, 56, z)
fill("glass", to(247, 249), [56], [535])
fill("pine rawhide window", [248], [59], [535])
# From the hall, and out to the deck.
for x, z in ((250, 526), (252, 529)):
    put("larch door", x, 55, z)
    put("top of a larch door", x, 56, z)
for z in to(528, 530):
    put("spruce table", 245, 55, z)
for z, wood in ((532, "birch"), (533, "pine"), (534, "weathered")):
    put(f"{wood} crate", 245, 55, z)
for x in to(246, 250):
    put("pine rack", x, 57, 534)

# --- The greenhouse. ---
foundation(to(245, 252), to(505, 513))
fill("tilled dark earth", to(246, 251), [FLOOR], to(506, 513))
fill("weathered planks", to(248, 249), [FLOOR], to(506, 513))
WALLS = [(x, z) for x in to(245, 252) for z in to(505, 513) if x in (245, 252) or z == 505]
for x, z in WALLS:
    fill("glass", [x], to(55, 57), [z])
for i in range(4):
    for z in to(505, 513):
        for x in (245 + i, 252 - i):
            put("glass", x, 58 + i, z)
for x in to(246, 251):
    fill("glass", [x], range(58, 58 + min(x - 245, 252 - x)), [505])
for z in (505, 509, 513):
    for x in (245, 252):
        fill("larch log", [x], to(55, 57), [z])
for x in (247, 250):
    fill("larch log", [x], to(55, 57), [505])
put("birch door", 248, 55, 514)
put("top of a birch door", 248, 56, 514)
for x, crop in ((246, "ripe turnip"), (247, "ripe cabbage"), (250, "ripe barley"), (251, "flax in bloom")):
    fill(crop, [x], [55], to(506, 513))
put("lit campfire", 249, 55, 508)

# --- The deck, and steps to the pier. ---
for x in to(253, 259):
    for z in to(512, 531):
        if (x, FLOOR, z) not in blocks:
            put("weathered planks", x, FLOOR, z)
for z in (512, 516, 524, 528, 531):
    fill("spruce log", [259], to(WATER - 1, FLOOR - 1), [z])
for z in to(512, 531):
    if not 518 < z < 522:
        put("birch fence", 259, 55, z)
for x in to(254, 259):
    put("birch fence", x, 55, 512)
    put("birch fence", x, 55, 531)
for z in (512, 518, 522, 531):
    put("spruce log", 259, 55, z)
    put("lit torch", 259, 56, z)
put("larch chair facing east", 256, 55, 514)
put("birch table", 256, 55, 515)
put("pine chair facing east", 256, 55, 516)
for i in range(5):
    x, y = 260 + i, FLOOR - i
    for z in to(519, 521):
        fill("air", [x], to(y + 1, y + 4), [z])
        put(stairs("weathered", "west"), x, y, z)
        fill("stone bricks", [x], to(WATER - 1, y - 1), [z])
for x in to(265, 283):
    for z in to(519, 521):
        put("weathered slab", x, 49, z)
        put("air", x, 50, z)
        put("air", x, 51, z)
for x in (265, 271, 277, 283):
    for z in (518, 522):
        fill("spruce log", [x], to(42, WATER), [z])
        fill("thin spruce log", [x], to(WATER + 1, 50), [z])
for x in (265, 271, 277, 283):
    for z in (518, 522):
        put("lit torch", x, 51, z)

# --- The sauna on the shore, of larch, under birch shingles. ---
SAUNA = 260
fill("air", to(256, 265), to(50, 60), to(535, 544))
foundation(to(258, 262), to(536, 541), 49)
fill("birch planks", to(259, 261), [49], to(537, 540))
for x in (258, 262):
    fill("larch planks", [x], to(50, 52), to(536, 541))
for z in (536, 541):
    gable("larch planks", SAUNA, 3, 52, z, 50)
    for x in (258, 262):
        fill("spruce log", [x], to(50, 52), [z])
roof("birch shingles", SAUNA, 3, 52, to(535, 542))
put("glass", 262, 51, 538)
put("birch door", 260, 50, 536)
put("top of a birch door", 260, 51, 536)
put("lit campfire", 260, 50, 540)
for x, z in ((259, 540), (261, 540), (260, 539), (260, 541)):
    fill("clay bricks", [x], to(54, 56), [z])
fill("air", [260], to(51, 57), [540])
put("birch stairs", 260, 50, 538)
# Firewood.
fill("birch log along x", to(255, 256), to(50, 51), to(537, 540))

# --- What's on the tables and shelves, and in the rest. ---
for at, has in {
    (247, 55, 517): ("lit candle", "flatbread", "medium roast fish", "cheese"),
    (248, 55, 517): ("pot of milk", "raspberries", "flatbread", "blueberries"),
    (244, 56, 518): ("lit candle", "clay pot", "clay pot", "honey"),
    (244, 56, 522): ("clay pot", "raspberries", "lit candle", "clay pot"),
    (244, 56, 523): ("candle", "clay pot", "cheese", "blueberries"),
    (248, 59, 515): ("lit candle",),
    (245, 55, 528): ("clay pot", "flatbread"),
    (245, 55, 529): ("lit candle", "stone knife", "medium raw fish"),
    (245, 55, 530): ("turnip", "cabbage", "turnip"),
    (256, 55, 515): ("pot of milk", "flatbread"),
}.items():
    for item in has:
        store(item, 1, *at)
store("spruce log", 12, 245, 55, 525)
store("birch log", 12, 244, 55, 525)
store("turnip", 60, 245, 55, 532)
store("cabbage", 40, 245, 55, 533)
store("barley grain", 80, 245, 55, 534)
for x, meat in zip(to(246, 250), ("fish", "meat", "fish", "fish", "meat")):
    store(f"medium smoked {meat}", 4, x, 57, 534)


def main():
    out = sys.argv[1]
    with tempfile.NamedTemporaryFile("w", suffix=".txt") as file:
        # What's there now goes first, from the top down, or stones that lie there would drop.
        empty = [("air", at) for at in sorted(blocks, key=lambda at: -at[1])]
        all = empty + [(block, at) for at, block in blocks.items()]
        file.write(";".join(f"{block},{x},{y},{z},{x},{y},{z}" for block, (x, y, z) in all))
        file.flush()
        command = "cargo run --release -- --screenshot none.png --seed 1 --at 264,524 --hour 12 --clear 254,521,19".split()
        command += ["--put", f"@{file.name}", "--store", ";".join(things), "--wait", "3", "--write", out]
        subprocess.run(command, check=True)


main()
