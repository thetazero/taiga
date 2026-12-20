# Editing a world

To try something out, like a bridge to walk on or a cabin to spend the night in, write a script, and don't change any code for it. `taiga` below is `cargo run --release --`, or `target/release/taiga` if that's built.

```
taiga edit (--save FILE | --seed SEED) --script FILE [--out NEW] [--player ID]
taiga play NEW
```

- `--save` is the world to start from, which isn't changed. `--seed` is for a new one.
- `NEW` mustn't exist yet, and ends in `.taiga`. Without `--out`, nothing is saved: that's for looking around.
- The player is whoever plays on this computer. For someone else, give their `--player`, which `taiga house look` lists.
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
| `copy A B TO` | To where its lowest corner goes. What's in chests isn't copied |
| `clear-trees X,Z,RADIUS` | |
| `bed X,Y,Z WAY` | Its foot, and where its head is: `north`, `east`, `south` or `west` |
| `door X,Y,Z` | Its bottom |
| `fire X,Y,Z HOURS` | A campfire, and how long it burns. Indoors, it needs a hole in the roof for its smoke |
| `chest X,Y,Z 8 coal, 2 torch` | Or `stone-chest` |
| `player X,Y,Z YAW,PITCH` | Where they stand, like `0.5,0,0.5`. The second part can be left out |
| `give 12 arrow` | |
| `wear fur coat` | |
| `empty` | Take all they have, and wear |
| `heal` | |
| `hour 10.5` | The next time that it's this late |
| `cheats on` | |
| `wait SECONDS` | Let it all go on for a while, which doesn't harm the player. Chunks load, and what can't stand falls |
| `show A B` | Print what's there, layer by layer |
| `who` | Print where the player is, and what they have |
