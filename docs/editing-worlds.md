# Editing a world

To try something out, like a bridge to walk on or a cabin to spend the night in, to see what's in a world, or to bring things from one to another, write a script, and don't change any code for it. `taiga` below is `cargo run --release --`, or `target/release/taiga` if that's built.

```
taiga edit (--save FILE | --seed SEED) --script FILE [--out NEW] [--player ID]
taiga play NEW
```

- `--save` is the world to start from, which isn't changed. `--seed` is for a new one: `7`, or `v2-7` for the second world gen.
- `NEW` mustn't exist yet, and ends in `.taiga`. Without `--out`, nothing is saved: that's for looking around.
- The player is whoever plays on this computer. For someone else, give their `--player`, which `players` lists.
- If anything in the script is wrong, it says which lines are, and saves nothing.

Don't write to the folder that the game has its own worlds in, unless the user asks for that.

## Scripts

One command per line, and `#` for comments. `A` and `B` are opposite corners, like `-3,0,5`. `x` is east, `y` up and `z` south, from the last `origin`. Blocks and items are called what the game calls them.

| | |
|---|---|
| `origin X,Z` | Places are from here on: on top of what's there. `origin X,Y,Z` is exact, and `origin player` is where they stand |
| `fill A B BLOCK` | Also for one block, with the same corner twice, and to dig, with `air` |
| `walls A B BLOCK` | Only the four sides |
| `replace A B BLOCK -> BLOCK` | |
| `copy A B TO` | To where its lowest corner goes. As with a schematic, all that's in it is copied too |
| `clear-trees X,Z,RADIUS` | |
| `bed X,Y,Z WAY` | Its foot, and where its head is: `north`, `east`, `south` or `west` |
| `door X,Y,Z` | Its bottom |
| `fire X,Y,Z HOURS` | A campfire, and how long it burns. Indoors, it needs a hole in the roof for its smoke |
| `chest X,Y,Z 8 coal, 2 torch` | Or `stone-chest` |
| `store X,Y,Z 12 birch log` | In a crate, a rack, a cast or a pot that's there. On a table or a shelf, each goes in the next slot |
| `write X,Y,Z To the \| lake` | On a sign that's there, like `pine sign facing west` or `birch sign on a wall to the north`. ` \| ` is where the next row starts. There can't be a comment after it, as `#` is written too |
| `tame X,Y,Z sheep Dolly` | A tame `deer`, `moose`, `sheep`, `goose`, `hare` or `wolf`, and what it's called, which can be left out. `tame X,Y,Z young sheep` is for a young one |
| `wild moose` | Bring back a kind of wild animal, or bring one to a world from before there were any: as many come, all over the world, as are missing of what a new world has. Where there are more, they stay. Those in herds, `deer`, `goose` and `sheep`, come as whole herds, about as many as it takes, and `salmon` only to water that they can reach from others. None come to the land that was loaded when the world was saved: they get there by themselves. The first time in a world takes a while |
| `player X,Y,Z YAW,PITCH` | Where they stand, like `0.5,0,0.5`. The second part can be left out |
| `give 12 arrow` | |
| `wear fur coat` | |
| `empty` | Take all they have, and wear |
| `heal` | |
| `hour 10.5` | The next time that it's this late |
| `date YEAR,DAY HOUR` | As the game shows it: years are from 0, and have 24 days. It may be before what it is. Without the hour, that stays. The weather starts anew, and all land gets the snow of that date, so do this before anything else |
| `cheats on` | |
| `wait SECONDS` | Let it all go on for a while, which doesn't harm the player. Chunks load, and what can't stand falls |
| `show A B` | Print what's there, layer by layer |
| `list A B` | Print what's in chests, in crates, on tables and lying around, what's on signs, how long fires burn, sleds, boats and tame animals |
| `ground X,Z,X,Z` | Print how high the ground is in each column between two corners, and how deep the water on it |
| `find crate` | Print where in the whole world there are blocks with that in their name |
| `who` | Print the seed, the date, where the player is, and what they have |
| `players` | Print that of everyone who ever played there |
| `export A B FILE` | To a schematic, which mustn't exist yet |
| `paste X,Y,Z FILE turns 1 skip air, snow` | Where its lowest corner goes, after so many quarter turns to the right, seen from above. Where it has a block to skip, what's there stays. Both can be left out |
| `bring-player ID SAVE X,Y,Z YAW,PITCH` | Someone from another world, with what they have and how they are. The last part can be left out |
| `own-bed ID X,Y,Z` | Have the bed there be theirs |

## Schematics

A schematic has all blocks between two corners, also air, ground and snow, and:

- what's in chests, crates and beehives, and on racks, tables and shelves
- what's written on signs
- how long fires, torches and engines still burn, and how far crops have grown
- items lying there, sleds, carts and boats
- tame animals with their names, and the eggs in their beds

It doesn't have players, wild animals, or how warm it is. Trees come as logs and leaves that no longer grow, but saplings do grow.

- Exporting works without `--out`, also after commands that change something, like `clear-trees`. The world stays as it is, and the schematic is as if it had changed.
- A file with spaces in its name has to be in quotes, like `"World 1.taiga"`.
- To skip `snow` skips all loose snow, however deep.
- To bring only a tame animal, export the one block it stands in, and skip that when pasting.
