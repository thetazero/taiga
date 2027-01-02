# Design

An open world where you build because you need to. You survive winter in a huge taiga, then expand with more bases and rails. **v0 is one winter.** What comes after it, roughly: `docs/progression.md`.

## Principles

- It's a block game: simple, block-based mechanics.
- Building is quick.
- Nothing knows or asks who placed a block. Only what it is and its shape matter.
- Harsh: storms and scarce food, always on top of hostile mobs.
- Placing blocks must not make mobs trivial, and living in a hole must not be the best strategy. What's against holes is that stone is slow to mine; they aren't made cold on purpose.
- Exploring is risky and hard while encumbered, with resources in different places, so infrastructure pays off.
- Mechanics reward building: crops, furnaces that need space, storage that is a place.
- Tools do wear out.
- Show, don't tell: no explanatory text on screen. Cold is shown on the view itself, besides the warmth bar.
- Simulate things for real. Behavior follows from a few uniform rules, not from scripts.
- The player is just another animal.
- Whatever hurts, hurts any living thing the same way, players too. No weapon or danger has a rule of its own for whom it can hurt.
- Fix root causes. No special cases, magic thresholds, timers or hand-kept lists to hide a problem.

## Systems

- **World:** a torus. The north is cold, and the south is a warm ocean with scattered islands. Climate decides what lives and grows where. How it's generated: `docs/worldgen.md`.
- **Weather:** storms are the main threat, and you can see them coming. The server works out the weather and all that comes of it, like how much snow and ice there is all over the world. Clients only draw what they're told.
- **Heat:** really simulated, block by block. Shelter, fires, clothes and forges all follow from it.
- **Water:** really flows, from springs to rivers to lakes, and freezes by temperature. It only moves in loaded chunks. Past their edge it's frozen in place, and loaded water runs against it as if it were real water that never changes. What flows into it is gone, and it never runs out. When a chunk loads, its water goes on from how it was frozen. So a river that's dammed runs on farther down until someone follows it from the dam: that's accepted, to keep the model simple. Generated rivers don't flood, because their beds are right, not because the water code hides it. Players can flood a valley. Big lakes and oceans keep their level, whatever flows in or out.
- **Snow:** piles up, drifts and insulates. Loose snow works like thick water, for players and animals alike: they float near its surface, get through it any way, and are slower the more of them is in it. Players go down by crouching. Only crafting packs it, into a solid block to build with.
- **Structure:** a block with anything under it is fine. One with nothing under it only reaches so many steps sideways from one that is, or it falls and breaks. Weight doesn't matter. Same rule for buildings, mines and land.
- **Hauling:** everything has weight, so moving a lot takes sleds, boats, and carts and trains on rails.
- **Power:** water, wind and steam turn axles, which do work like grinding grain and blowing on fires.
- **Boats:** you design and build your own, and their shape and weight decide how they handle.
- **Animals:** real populations all over the world that eat, breed, hunt and starve, whether you're there or not. Places that are hunted or fished out recover slowly. They notice others by closeness and noise, even through walls.
- **Ecology:** there so that players can change their surroundings and see the knock-on effects. It's simple, and keeps things interesting. Animals may die out in a place, but not worldwide. Animals are easy to understand: from what players see around them, they can tell why animals are there, or gone.
- **Herds:** some animals live in herds, which stay together and travel with the seasons.
- **Ice dragons:** at the top of what eats what, and animals, not evil. They melt above 0°C, so they keep away from warmth. They hunt as far from home as they need to. Their number is limited by how they defend territory, and by how slowly they breed. They mostly avoid each other, and fight a little.
- **Digging:** animals break blocks in one way, as the player does: as fast as their strength allows, and what's dug drops its item. Most get through soft things: snow, leaves, thin ice and earth. Cave spiders get through all that's softer than stone. Small ones that fit within a block burrow. Only beavers fell trees.
- **Beavers** build their lodges themselves, log by log, where players can see it. On land that isn't loaded, they do nothing: as it loads, all is as if they had lived there meanwhile.
- **Food:** scarce, and it spoils. Getting through winter means storing it. Each food has one number for how much it feeds, for players and all animals, wherever they get it.
- **Dangers:** the strongest creatures live where you choose to go, like dragons in the far north, and what lives in rare, deep caves.
- **Old mines:** the dungeons of the north, found by seeing the entrance. Magic went wrong in them, and still holds the dead miners together, who kill anything alive that comes near. The fights are hard, and one goes there by choice. They show how people lived and smelted. The magic is small, and nothing explains it. What they found in the last room keeps making more miners, but only while it's cold: a fire next to it stops it. All else in a mine can be taken home.
- **Progress:** stone, then metals.
- **Worlds:** in a hardcore one, dying keeps you out for a while. Cheats, like spectating, are off unless a world allows them, or you're an op on its server.
