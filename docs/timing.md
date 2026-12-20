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
