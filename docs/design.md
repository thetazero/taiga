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
- You build with wood, mud, clay and leaves.
- No punching trees. Sticks fall from trees and lie on the ground, breaking tall grass gives fiber, and a hatchet is made of sticks, fiber and rocks (see "Early game").
- Tools wear out. Remaking a hatchet is fine; grinding for hours to explore one more chunk isn't.
- Order of work: blocks, rendering and player movement first, to be walking around as soon as possible; then the more complex mechanics.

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

## Order of the mechanics: proposed by Claude

After the user's first step, a block world to walk around in:

1. World and far view
2. Heat, fire, foraging and crafting: survive one night
3. Snow
4. Hunting and wolves
5. Farming and the full winter

## Early game

Suggested by Claude and agreed to by the user, except for what's under "Decided by the user":

- Bare hands gather sticks, rocks, fiber and berries, and dig soft things: leaves, mud, clay. They can't break trunks at all.
- The first night can be survived without a hatchet, roughly: a stick fire, which burns fast, in a hut of leaves and mud.
- The hatchet gets you logs. The pick and shovel are made from the same ingredients.
- Chopping a trunk fells the whole tree.
- Winter: snow buries the sticks and the grass dies back, so it pays to stock up in autumn. Nobody is ever stuck, though: a few sticks still drop on top of the snow, more after storms, and dead grass still gives a little fiber.

## Snow

- Thin stepped layers, eight to a full snow block, which can be dug and tunneled.
- It drifts against walls.
- Steep roofs shed it; flat ones collapse under it.
- It insulates.
- Walking packs it into trails.
- Animals walk up a deep drift and over a fence.
- You shovel it a layer at a time.
- Grass (agreed with the user): sprouts and short grass are replaced by the first snow. Full-block grass becomes snowy grass until the snow is a block deep; the top of two-block grass is left standing on that. It starts over as sprouts when the snow melts.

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

- Stone is hard to break: is the journey building a proper quarry?
