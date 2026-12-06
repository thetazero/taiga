# Design

From a conversation between the user and Claude, 2026-12-06.

## The idea

An open world where you build infrastructure because you need it. In Minecraft you build mostly for fun: the infrastructure you need is small and ugly, and building takes so long that gameplay can't be gated on it. Factorio has the reason to build, but it's a factory game.

Here you survive winter in a massive taiga: cold, hunger, storms, snow and wolves. The first leg is genuinely just survival (a house, food), won locally. After that you expand, with more bases and rails. **v0 is only the first leg: one winter.**

## Decided by the user

- Open world, 3D, Minecraft-style cubes. The flexibility and expressiveness are the point.
- Building has to be quick.
- Harshness: storms and food scarcity, **on top of** hostile mobs. Never without mobs.
- Exploring is brutal, risky and hard while encumbered, with resources in different places. That's what motivates infrastructure.
- Mechanics should encourage building: crops to plant, furnaces that are big and need space, storage that is a place.
- The player can be the conveyor belt, at least at first.
- Snow looks like Minecraft's: thin stepped layers, not a smooth surface.
- No tethers or beacons to keep refueling: a grindy chore.
- Two Minecraft problems to avoid: placing blocks makes mobs trivial, and living in a hole is the best strategy. Making stone hard to break pushes people onto the surface or into caves, which are both good.

## v0

1. **Heat** the player can understand: automatic room detection, reasonable heat transfer, each room a single cell at one temperature.
2. **World gen:** taiga with trees, mountains, rivers and lakes.
3. **Far view:** nearby chunks simulated in full; faraway ones still rendered, with basic snow, so you can see the mountains.
4. **Farming**, with crops that freeze.
5. **Foraging.**
6. **Hunting.**
7. **Wolves** that hunt you.
8. **Crafting**, up to rudimentary stone tools.
9. **Snow** (below).

Plus a season clock (starting in late summer), campfires and firewood, and saving.

Not in v0: carts, rails, chutes, other biomes' bases.

## How: proposed by Claude

The user asked for snow "as described", so that section is agreed. The rest got no objection, but the details are Claude's.

### Order

1. World and far view
2. Heat, fire, foraging and crafting: survive one night
3. Snow
4. Hunting and wolves
5. Farming and the full winter

### Data

Two crates: a simulation with no graphics, so heat, snow and world gen can be unit tested, and a renderer that only reads it.

| Data | Structure |
|---|---|
| Blocks | 32³ sections in a hash map, palette-compressed |
| Snow | One byte of depth per column, beside the blocks, so a storm doesn't rewrite them |
| Rooms | A short list (temperature, volume, leakiness), rebuilt only when a block in or next to one changes |
| Far terrain | Height map tiles straight from world gen, coarser with distance, never loaded as chunks; white above a snow line that moves with the season |
| Animals | A plain list |

World gen and meshing run on background threads over read-only copies of sections.

### Heat

At rest, **degrees above outside = fire ÷ leakiness**. Leakiness is the sum over wall and roof faces of how badly each leaks: logs 1 W/K a face, stone 2, a roof face under snow 0.4. The floor loses nothing. With a 2,500 W fire at −30°:

| Building (inside size) | Leakiness | Inside |
|---|---|---|
| Log cabin, 5×4×3 | 74 | +4° |
| Same, snow on the roof | 62 | +10° |
| Same, in stone | 148 | −13° |
| Log hall, 10×10×4 | 260 | −20° |

These make good unit tests. Show the player the sum.

A room is connected air under a roof (leaves don't count). It doesn't need a perfect seal: openings just leak a lot, so caves and lean-tos are bad shelter instead of none.

### Snow (agreed)

Depth is one number per column, drawn and walked on in steps of an eighth of a block; eight layers are a real snow block, so drifts can be tunneled.

- **Falls** by adding to the number. A chunk that was away catches up when it loads.
- **Drifts:** look upwind. Spots sheltered by a wall or hill collect more, exposed ones less.
- **Roofs:** steep ones shed (a column much higher than its neighbor slides). Flat ones collapse: depth is weight, and a roof block is weaker the farther it is from a wall.
- **Insulates** what it lies on.
- **Trails:** walking packs it down.
- **Fences:** animals walk on ground plus snow, so a deep drift is a ramp over.
- **Shoveling** takes a layer at a time.
- **Trees** let about half through to the ground.

An all-white field has no depth, so blue shadows, low sun, footprints and dark trees matter.

### Cold against the Minecraft exploits

Pillar up to escape wolves and they wait while you freeze. In winter the ground is frozen too hard to dig a hole.

## Later: suggested by Claude, not agreed

- The taiga has everything you need; other places lack something (mountains no food, tundra no wood), so bases there need a supply line. A base is conquered when it gets through a winter without you.
- Rivers freeze into roads: the winter that nearly killed you becomes when you haul.
- If it's sitting still it's a block; if it's moving it's an entity. A pile is just blocks.
- Hauling you can build your way out of: arms, wheelbarrow, chute, cart.
- Build in strokes (drag a wall); function comes from shape (a taller chimney is a hotter furnace).
- Blocks don't fit in your pocket: you build only near a hauled stockpile, and what you haul unpacks into many blocks.
- The player never gets stronger, only the world does.
- Food is cargo, competing with the load. Wood, then brick, then quarried stone.
- Each kind of mob is beaten by a different structure.

## Open

- What do you build with if stone is hard to break? Is the journey building a proper quarry?
