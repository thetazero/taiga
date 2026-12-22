# Moving a house to another world

A world is a `.taiga` file, which keeps its land when world generation changes. To have a house on new land, Claude moves it, and the player, to a new world by hand when asked to, with the commands in `docs/editing-worlds.md`. None of it opens a window, and none of it changes the old save: work on a copy anyway, outside of the folder that the game has its worlds in: `saves` in the one that the README gives.

`taiga` below is `cargo run --release --`.

## Older saves

A `.txt` file with a `.land` file next to it has its land too: copy both. One without is only a seed and what the player changed, so the land moves under their house if world generation has changed since. Also if the save is from before there were `.land` files, and was opened since: that file has land of then, so leave it out of the copy.

For those, generate the land with the last version it was played on. World generation is what's in `sim/src/chunk_manager/generator.rs`, `sim/src/generate.rs` and the modules it uses, like `rivers.rs`, `noise.rs` and `caves.rs`: look at when the file was changed, and at `git log` for those files.

```
tools/old-land.sh COMMIT SAVE land.txt
```

Then save the world anew, with an empty script, and go on with that: `taiga edit --save SAVE --land land.txt --script empty.txt --out old.taiga`. If the house floats or is buried in screenshots of it, that's the wrong land, so try another commit.

## 1. Look

`players` lists everyone who ever played there, where they are, and what they have. `find crate`, `find chest`, `find door` or `find bed` tell where houses are. `who` tells the seed and the date.

Take screenshots, from several sides and inside:

```
taiga --screenshot out.png --save SAVE --eye X,Y,Z --look YAW,PITCH
```

`--eye` can be anywhere that isn't inside a block, also in the air or indoors. A yaw of 0 looks along -z, 90 along +x, and a pitch of -20 a bit down. From above and far enough away, branches are less in the way. `--hour` changes the date too, so leave it out.

`show` tells exactly where the walls, the floor and the cellar are, and `list` what's in it.

## 2. Export

From the lowest floor or cellar up to the roof and the chimney, with the yard if that has something in it. Take little of the ground around it: that's as it was in the old world.

```
origin X,Y,Z
clear-trees 5,5,12
export 0,0,0 11,8,9 house.schematic
```

`clear-trees` is for trees whose branches are in it. They'd come along otherwise.

## 3. Find a spot

In the new world, with the same seed as the old one or another. `taiga scout SEED X Z BLOCKS` tells of rivers and lakes, screenshots from above how it looks, and this prints how high the ground is in each column:

```
taiga --screenshot none.png --save WORLD --ground X,Z,X,Z
```

For a world that isn't there yet, use `--seed` instead of `--save`.

## 4. Paste

```
date 0,20 9            # only if the new world is to have the old one's
origin X,Y,Z           # where its lowest corner goes: its floor level with the ground
clear-trees 5,5,12
fill -2,1,-2 13,9,11 air
fill -2,-3,-2 13,0,11 dirt
paste 0,0,0 house.schematic turns 1 skip snow
bring-player ID SAVE 4.5,1,4.5
own-bed ID 3,1,2
```

- First make the ground fit: raise or lower it with `fill`, in steps of a block or two so that it meets the land around it, with `lush grass` or whatever is on the land there on top.
- Then paste, and bring everyone, or only some. The game on their computer is the same player in every world and version, so they have their things in the new one.
- Tame animals in it come along. For those that are outside, see the end of `docs/editing-worlds.md`.
- `cheats on` if it had them. Whether it's hardcore is in the `.json` file next to the world.
- Marks on the map stay behind.

Another house goes in the same way, with `--save` instead of `--seed`.

## 5. Check

Take the same screenshots of the new world, and compare them, and what `list` and `players` tell. Look for snow that floats or is indoors, and for holes under the walls. Then put the new save in the game's `saves`, under a name that isn't taken.
