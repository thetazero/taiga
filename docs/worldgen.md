# World gen

How the land comes to be, roughly. The code is the truth: start at `sim/src/generate.rs`.

Everything follows from the seed and the place. Land is made when someone could first see it, 2048 blocks away, and saved as it was made, so changes to world gen only show in land that nobody has seen.

Only the server does it. It sends clients a summary of each chunk, and they draw the far view from those. They don't know the seed.

It only has the land in memory that someone can see, or could until a moment ago. The rest is in the world's file, and clients no longer know of it. The map still shows it, as the server tells of that on its own: see `sim/src/atlas.rs`.

## The whole world

- **A torus**, 32,000 blocks around both ways. Keep walking and you come back to where you started. See `sim/src/torus.rs`.
- **North is cold.** Taiga thins out into tundra, and the tree line comes down until no trees grow at all.
- **The middle is taiga**, where you start.
- **South is a warm ocean.** The land sinks into it gradually, and the mountains that still stick out are scattered islands. On the way there, it gets milder: more meadows, birches and pines, and leaves that stay on in winter.
- Past the coldest north or the middle of the ocean, it turns back, as the world is round.

## Regions differ

Four numbers change slowly from place to place, over some thousands of blocks, and none goes by another. Each world leans a bit its own way in each. See `sim/src/variety.rs`, and `taiga scout SEED X Z BLOCKS` prints them for a place.

- **Steepness:** from plains and low, round hills to steep hills and mountains full of cliffs.
- **Frequency:** from few, broad hills and mountains to many small, jagged ones. As steep, broad ones are higher, up to a limit, so that the highest peaks fit in the world.
- **Wetness:** from nearly dry land, with few springs and hardly a lake, to many lakes and bogs. Huge lakes aren't in dry land.
- **River deepness:** from rivers that are level with wide, open land to gorges, up to 26 blocks deep.

## Water comes first

The water of the whole world is planned before any land, in `sim/src/plan.rs`: a net of places 128 blocks apart, which takes about a third of a second. The plan is made in this order:

1. **The ocean**, with gulfs and headlands.
2. **Lakes**, the biggest first: 3 to 5 huge ones, then big ones, and small ones that rivers run through.
3. **Craters**, away from lakes.
4. **Rivers**, from the lakes and the ocean up: each place finds the easiest way down. Where a huge lake is, a long valley with arms is easier to go through than all around it, so many rivers join there.
5. **Springs** at the tops of those, and with them how much water each river has.
6. **How high the land is** along all of that: each river falls all the way, big ones less steeply than small ones.

The land is then shaped around it: hills and mountains stay out of lakes and the valleys of rivers. Everything goes by this one plan, so what animals far away can cross or swim in is where rivers really are.

## The shape of the land

- **Lakes** are scattered in clumps, and the bigger, the rarer. The huge ones have islands, and a river as wide as 40 blocks comes into each. Big lakes and the ocean are all level.
- **Rivers** run from springs down to a big lake or the ocean. They join on the way, wind, and pass through smaller lakes. Some have wide valleys, others narrow ones, down to gorges in the mountains and where rivers cut deep.
- **Hot springs** are about 1 in 100 of those springs. Most are in clusters, where heat from deep in the ground peaks: see `sim/src/geothermal.rs`, and `taiga geothermal FILE SEED` draws where. Their water comes out hot, and cools on the way down, so it steams and stays open in winter. Worldgen only places the spring: farther down, it's cold until the heat has really flowed there.
- **Mountains** come in ranges, with cliffs, ledges, towers of rock, and clefts with bridges over them. It's colder higher up, so trees stop, then meadows, then it's bare rock.
- **Bogs** are in flat lowland near lakes, where water doesn't drain away.
- **Caves** can be anywhere on land, one every few hundred blocks. The seed alone tells where they are and what shape they have, and the land fits them: one walks in from a slope, or down a hole where it's flat, and no trees grow there. Only where water would run in, or nobody could walk there, there's none. Their walls are uneven, with benches of rock by them, but the middle of each room is level, and so is the way in, so bears fit. See `sim/src/caves.rs`.
- **Deep cave systems:** a few of those caves go on from the room at the back, down to galleries and halls near the bottom of the world. Their roofs hold by the same rule as everything else, and pillars stand in the wider parts. See `sim/src/depths.rs`, and `taiga depths FILE SEED X Z` draws the nearest. Tight ways lead down to them, and a few halls are huge. Their walls are worn unevenly in all directions, and hard layers of rock stick out as ledges.
- **Areas of deep caves** have a character of their own, about 60 blocks across each. Some halls came down and are full of rocks, some parts are tall, narrow clefts, some are muddy, and where the ground never thaws, some are full of ice. See `sim/src/areas.rs`.
- **Caves have a small ecology each.** A cave is one connected dark hole, whoever dug it: light doesn't get to it, by day or from a fire. Four rules decide what lives there, near players and far away:
  - Food grows on dark floor, at one rate, up to a cap: fungi on some spots of it, and gnats. Giant beetles eat the fungi, bats eat the gnats, salamanders eat beetles and bats, and cave spiders eat all three. You can pick and eat the fungi too.
  - At dusk, some animals move to a cave with more food per animal, if they can walk or fly there in one night: about 500 blocks on foot, and 2,000 for bats.
  - The sun hurts cave animals, so by day those outside head for the nearest dark.
  - A cave that's partly loaded counts as two.

  See `sim/src/dark.rs` and `sim/src/regions/caves.rs`.
- **Webs of cave spiders** are in some halls of deep caves. The spiders themselves live wherever there's enough for them to eat.
- **Boulders** lie alone on dry, rather flat ground, where ice left them. Most are small, and a few are as big as a house. Some regions have more than others.
- **Craters**, where meteorites hit: 5 to 10 in the whole world, of any size and shape, with a lot of iron ore in the middle. Nothing decides which are flooded: water is in those that are lower than the big lakes. Rivers go around them.
- **Nests of ice dragons** can be on any 8 × 8 patch of ground inside one chunk that's at y 160 or higher, with at most 4 blocks between its lowest and highest point. No two are closer than 1,250 blocks. A new world starts with as many as fit by its rough shape, and they're saved with it. When a chunk loads, its real ground decides: a site that doesn't fit goes, and where there's none around, one that fits is added. The first 20 to 30 dragons live in the far north, each in a ring of ice. Their young move to the closest site that's free.

## Soil, and what grows

Three things change from region to region, each on its own: how well the soil drains (clay to sand), how deep it is, and how rich. The shape of the land changes them too: hollows are deeper and wetter, ridges and slopes thinner and drier, and rivers leave rich silt.

Trees grow where the soil suits them, and as high as it lets them:

- **Spruce:** deep soil, neither dry nor soaked.
- **Pine:** dry, sandy or thin soil.
- **Larch:** wet, poor soil, like bogs.
- **Birch:** rich soil, and where there's light.

Reeds stand in dense patches on soft ground at the waterline: banks, shores and the pools of bogs, but not in tundra.

## What's in the ground

- **Rock** is in layers of stone, slate and limestone, folded and tilted, so they show as bands on cliffs and in caves. Granite came up through them here and there, and boulders are made of it. All are as hard, as strong and as good to make things of. See `sim/src/rock.rs`.
- **Copper** is in veins in the rock, with nuggets on top of the ground. Some regions have more than others.
- **Iron** is in thicker veins, also with nuggets, but only in the far north and in craters.
- **Coal** is in flat seams in the rock, everywhere, but more toward the south. Most of it is under bogs, above all warm ones, where lumps of it come up through the peat.
- **Rock salt** sticks out of the ground in small outcrops in the lowlands.
