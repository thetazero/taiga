# Design

An open world where you build because you need to. You survive winter in a huge taiga, then expand with more bases and rails. **v0 is one winter.** What comes after it, roughly: `docs/progression.md`.

A line belongs here only if it would settle an argument about a feature that nobody has thought of yet. How one feature works goes at the top of its code.

## How it should feel

- **The first hour:** late summer, and there's enough of everything but time. You find out what the land has, and pick a place to stay. Winter is far off, but you already know that it's coming.
- **The first winter:** what you built and stored is what you live on. You see a storm coming, and decide whether you'll make it home. If you die, you know what you should have done.
- **After it:** the same land is no longer out to kill you, because of what you built. You want what's far away, so you build your way there.
- **What you're afraid of:** being far from shelter when the weather turns, and running out of food in the middle of winter.
- **What you're proud of:** a place that's warm in a storm, and that it's all your own work.

## Principles

When two of these clash, the higher one wins.

1. **Building is the answer.** It's quick, and pays off: crops, furnaces that need space, storage that is a place. Neither placing blocks to make mobs trivial nor living in a hole may be the best strategy. Holes aren't made cold on purpose: stone is slow to mine.
2. **You can understand it by looking.** Show, don't tell: no explanatory text on screen. From what's around you, you can tell why something happened.
3. **Simple rules, the same for all.** Behavior follows from a few uniform rules, not from scripts. The player is just another animal: what hurts, feeds or slows one does so to any. Nothing knows or asks who placed a block.
4. **Simulated for real.** What happens has a cause in the world, and goes on whether you're there or not. Where that would take complicated rules, a simpler model with some oddities is better.
5. **Harsh, but fair.** Storms and scarce food, always, on top of hostile mobs. Tools wear out. The strongest creatures live where you choose to go.
6. **Distance matters.** Resources are in different places, and everything has weight, so roads, boats and rails pay off.

Fix root causes: no special cases, magic thresholds, timers or hand-kept lists to hide a problem.

## Systems

Why each is there, and what it lets you decide.

- **World:** a torus, with a cold north and a warm southern ocean. Climate decides what lives and grows where, so where you settle matters. How it's generated: `docs/worldgen.md`.
- **Weather:** storms are the main threat, and you can see them coming: go home, or risk it?
- **Heat:** shelter, fires, clothes and forges all follow from it, so how you build decides how warm you are.
- **Water:** really flows and freezes, so you can dam a river or flood a valley. It's a barrier in summer, and a road in winter.
- **Snow:** hides, slows and insulates.
- **Structure:** what's built, dug or grown needs something to hold it up, by one rule that you can learn by eye.
- **Food:** scarce, and it spoils. Getting through winter means storing it.
- **Animals:** real populations that eat, breed, hunt and starve, so that you can change your surroundings and see what comes of it. A kind may die out in a place, but not worldwide. No kind gets rules of its own unless players would notice and care.
- **Hauling and power:** sleds, boats, trains, and later wind, water and steam. They're the reward for building, and the reason to build more.
- **Progress:** stone, then metals. Each is a small step up.

## What we won't do

- Scripted events, quests, or a story that tells you what to do.
- Rules that only hold for players, or go by who made something.
- Monsters that are evil, or there only to be fought. Even ice dragons are animals.
- Dangers that nobody could have seen coming.
- Shortcuts that make distance or winter not matter, unless a world allows cheats.
