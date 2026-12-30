# Timing ticks

To see whether a change makes the simulation faster or slower, run it in a saved world, before and after:

```
cargo run --release -p taiga-sim --example measure -- ticks SAVE [ROUNDS] [HOUR]
```

- The world isn't saved. Still, copy a save that someone plays in, and use the copy.
- Each round is 10 seconds of the world, with nobody moving. 60 ticks a second have to fit, so over 16 ms on average is too slow, and a slowest one far over that is a stutter.
- `HOUR` is what time of day it starts at. Animals do other things at night.
- Leave out the first rounds: chunks still load then. What was warm in the save takes about 80 seconds to be let go of.
- It varies a lot with what else the computer does. Build both versions first, then run them in turns.

# Checking heat

Only land with noticeable extra heat in it is simulated. How far off that is from simulating all land around rooms and fires, in a saved world:

```
cargo run --release -p taiga-sim --example measure -- heat SAVE [ROUNDS]
```

Both are worked out from the same world, side by side, so it takes much longer than playing it.

# Timing new land

How fast land is made, as far as so many chunks around a few places, and how long ticks take while someone flies:

```
cargo run --release -p taiga-sim --example measure -- land [SEED] [RADIUS]
```

`cargo run --release -p taiga-sim --example measure -- known FILE` does the same for land that's known already: how long it takes to see all of it, how much memory it takes then, and how long the ticks are while someone flies over it. If there's no such file, it's made first, which tells how long saving takes and how big the file is.

What it's like to fly over it as a spectator, so many blocks per second:

```
cargo run --release -- bench --fly 25 --seconds 20
```

- It tells how much of the land was there, near and far, besides how long frames took. `--known true` flies over land that was made before.
- When there's a limit on how much of the CPU a program gets, everything stops for a while once it's used up. Give it whole cores instead, with `taskset`.

# Timing frames

How long frames take in a saved world, on the processor and on the graphics card:

```
cargo run --release -- bench --save SAVE --size 3840,2160 --view-distance 2048 --seconds 20
```

- It plays a copy, so the save stays as it is. The player walks in circles: `--walk false` has them stand still, and `--fly 6` takes them out over the land.
- What the graphics card takes for each part of a frame is measured even when nothing waits for it. Frames are late once either it or the processor takes longer than a frame.
- With `--frame-rate 1000`, nothing waits for the screen, which shows how many frames there could be.

# Timing frames in a window

`bench` without a window can't tell what waiting for the screen costs, nor what a separate server does. This can, on Linux with GNOME:

```
cargo build --release --workspace --bins --example measure
tools/window-bench.py SAVE
```

- It runs a server with a copy of the save, 2 others who run around in it, and the game in a 4K window, on a desktop that nobody sees. With `--here`, it's on your own screen, where the window has to stay in sight.
- `shown on the screen` is what counts: some frames may be drawn, but too late to be seen.
- `busy` is what the processor did in a frame. If frames are few while that and the graphics card are both quick, look at how one waits for the other.
- To compare two versions, give `--game` for each: they take turns. Each needs the server and the walkers next to it, built from the same code, as a server only lets in its own version.
- It's silent. On other systems, run a server and `taiga bench --join ADDRESS --size WIDTH,HEIGHT` by hand.
