# Timing ticks

To see whether a change makes the simulation faster or slower, run it in a saved world, before and after:

```
cargo run --release -p taiga-sim --example ticks -- SAVE [ROUNDS] [HOUR]
```

- The world isn't saved. Still, copy a save that someone plays in, and use the copy.
- Each round is 10 seconds of the world, with nobody moving. 60 ticks a second have to fit, so over 16 ms on average is too slow, and a slowest one far over that is a stutter.
- `HOUR` is what time of day it starts at. Animals do other things at night.
- Leave out the first rounds: chunks still load then. What was warm in the save takes about 80 seconds to be let go of.
- It varies a lot with what else the computer does. Build both versions first, then run them in turns.

# Timing new land

How fast land is made, as far as so many chunks around a few places, and how long ticks take while someone flies:

```
cargo run --release -p taiga-sim --example land -- [SEED] [RADIUS]
```

`cargo run --release -p taiga-sim --example known FILE` does the same for land that's known already: how long it takes to see all of it, how much memory it takes then, and how long the ticks are while someone flies over it. If there's no such file, it's made first, which tells how long saving takes and how big the file is.

What it's like to fly over it as a spectator, so many blocks per second:

```
cargo run --release -- bench --fly 25 --seconds 20
```

- It tells how much of the land was there, near and far, besides how long frames took. `--known true` flies over land that was made before.
- When there's a limit on how much of the CPU a program gets, everything stops for a while once it's used up. Give it whole cores instead, with `taskset`.
