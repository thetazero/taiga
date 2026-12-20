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
- Fix root causes. No special cases, magic thresholds, timers or hand-kept lists to hide a problem.

## Systems

- **World:** a torus. The north is cold, and the south is a warm ocean with scattered islands. Climate decides what lives and grows where. How it's generated: `docs/worldgen.md`.
- **Weather:** storms are the main threat, and you can see them coming.
- **Heat:** really simulated, block by block. Shelter, fires, clothes and forges all follow from it.
- **Water:** really flows, from springs to rivers to lakes, and freezes by temperature.
- **Snow:** piles up, drifts and insulates.
- **Structure:** a block with anything under it is fine. One with nothing under it only reaches so many steps sideways from one that is, or it falls and breaks. Weight doesn't matter. Same rule for buildings, mines and land.
- **Hauling:** everything has weight, so moving a lot takes sleds, boats, and carts and trains on rails.
- **Power:** water, wind and steam turn axles, which do work like grinding grain and blowing on fires.
- **Boats:** you design and build your own, and their shape and weight decide how they handle.
- **Animals:** real populations across the whole world that eat, breed, hunt and starve, whether you're there or not. Where land is loaded they're real animals, and everywhere else they're numbers, but each is only ever one of the two. So what happens near you counts for the whole world: what you hunt is gone, and comes back only as others breed or move in. Overhunting and overfishing show, and recover slowly. Left alone, no kind dies out and none takes over. Different places have different animals.
- **Herds:** deer, geese and salmon live in big herds that travel every year, so you have to go and find them. Near you they behave as one: they stay together, move on together and flee together.
- **Digging:** animals break blocks in one way, as the player does: as fast as their strength allows, and what's dug drops its item. Most get through soft things: snow, leaves, thin ice and earth. Cave spiders get through all that's softer than stone. Loose snow slows animals down, but stops none. Small ones that fit within a block burrow. Only beavers fell trees.
- **Food:** scarce, and it spoils. Getting through winter means storing it. Each food has one number for how much it feeds, for players and all animals, wherever they get it.
- **Dangers:** the strongest creatures live where you choose to go, like dragons in the far north, and what lives in rare, deep caves.
- **Progress:** stone, then metals.
- **Worlds:** in a hardcore one, dying keeps you out for a while. Cheats, like spectating, are off unless a world allows them.
