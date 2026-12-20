# Moving a house to another world

A world is a `.taiga` file, which also has the land that was generated in it. Older ones are a `.txt` file, and have their land in a `.land` file next to it. Those from before that have none: they're a seed and what the player changed, so when world generation changes, the land moves under their house. The game doesn't adapt those. Instead, Claude moves the house, and the player, to a new world by hand when asked to. To find the house, the land is generated again: the house is what differs from it. None of this opens a window, and none of it changes the old save: work on a copy anyway, outside of the folder that the game has its worlds in: `saves` in the one that the README gives.

`taiga` below is `cargo run --release --`.

## 1. Get the land that the world was played on

For a `.taiga` file, or if there's a `.land` file next to the save, there's nothing to do. Copy both. But if the save is from before there were any, and was opened since, that file has land of then: leave it out of the copy.

World generation is what's in `sim/src/generate.rs` and the modules it uses, like `rivers.rs`, `noise.rs` and `caves.rs`. If it has changed since the save was last played (look at when the file was changed, and at `git log` for those files), generate its land with the last version it was played on:

```
tools/old-land.sh COMMIT SAVE land.txt
```

Give every command below `--land land.txt`. Without it or a `.land` file, they take the save to be on the land of today.

## 2. Look

```
taiga house look --save SAVE [--land land.txt]
```

It lists what was built and where, what's in it, and everyone who ever played there, with what they have. It also says whether what lies on the ground does: if not, that's the wrong land, so try another commit.

Then take screenshots, from several sides and inside:

```
taiga --screenshot out.png --save SAVE [--land land.txt] --eye X,Y,Z --look YAW,PITCH
```

`--eye` can be anywhere that isn't inside a block, also in the air or indoors. A yaw of 0 looks along -z, 90 along +x, and a pitch of -20 a bit down. From above and far enough away, branches are less in the way. Land that isn't in either file is that of today. `--hour` changes the date too, so leave it out.

## 3. Find a spot

```
taiga house find --save SAVE [--land land.txt] --from X,Z,X,Z [--seed SEED] [--near X,Z] [--radius BLOCKS]
```

`--from` is two corners of what to move, at any height: the ones that `look` gives, or wider to bring items that lie around it. `--seed` is the new world's: the same as the old one's if it's left out, which also keeps the weather. It looks for similar land near where the house was, or near `--near`.

## 4. Move

```
taiga house move --save SAVE [--land land.txt] --from X,Z,X,Z [--seed SEED] --at X,Z [--turns N] [--up BLOCKS] --out NEW
```

- `--at` is where the middle of `--from` goes, and `--turns` how many quarter turns to the right.
- It's put level with most of the ground there. `--up` is for when that isn't right: how much higher than in the old world.
- The ground is raised or lowered to meet it, and trees in the way are gone.
- It brings the blocks, what's in crates and chests and on racks, the bed, fires, engines, torches, crops, items lying there, sleds, carts, boats, bees in beehives, tame animals and their names, the eggs in their beds and how warm it is, the date, whether the world is hardcore and has cheats on, and everyone who ever played there, with their inventory, health and bed. Snow is as it should be in the new world, but never indoors. Wild animals, marks on the map, and things built or dropped elsewhere, stay behind.
- Everyone has their things in the new world too: the game on their computer is the same player in every world and version.
- `NEW` mustn't exist yet, and ends in `.taiga`.

To bring another house along, do it again with `--into NEW` instead of `--seed`, and another `--out`. Then the players and the date are already there.

Take the same screenshots of the new world, compare them, and try another spot if it doesn't look right. Then put the new save in the game's `saves`, under a name that isn't taken.
