# taiga

A block game about surviving a taiga winter. Design: `docs/design.md`.

- Rust, wgpu and winit. No Bevy.
- `matter/` is what things are, with no world around them: blocks, items, shapes, piles, and places on the wrapped world. What can be answered from the thing itself, what is next to it and a few numbers passed in goes there. What has to be looked up in the world goes in `sim/`. It uses no other crate of ours.
- `climate/` is the seasons, the sun and the weather, which is air on a coarse grid around the whole world. It never looks at blocks or the ground. Of our crates, it uses only `matter`. Keeping the weather of a live world going is in `sim/src/skies.rs`.
- `worldgen/` is what was at a place before anyone touched it, from the seed alone: terrain, rivers, lakes, mountains, caves, ores, and what grows there in new land. It never knows what has changed since. Of our crates, it uses only `matter`. Its v1 is frozen: work on v2 (`worldgen/src/v2.rs`), which never changes the land that v1 makes. Ask a world's `Origin` what's at a place, not functions that take a seed.
- `chunks/` has the chunks there are, each made once with `worldgen`, and read from the world's file after that. What a player can see or feel about a place is there: its blocks, water, snow and ice, and how warm it is. It lists what changed. What a change sets off, like water, snow or falling, is in `sim`, and so is what a simulation only notes for itself, like how far a layer of snow has melted. It knows what the land is like from afar. Only this crate may depend on `worldgen`, so that only the chunk manager can make chunks: `sim` and the game get the rest of `worldgen` from it.
- `entities/` is what everything that moves has in common, whether it's an animal, a player or a thing: an `Entity`, with its id, where it is, how fast it goes and its health, how it falls and bumps into blocks, and where it can be hit. A `List` has all of a kind, and gives them their ids. It knows none of them. Of our crates, it uses only `matter` and `chunks`.
- `paths/` is how to get somewhere: given this ground and this body, what's the way there. Why an animal goes there, and when it looks again, is in `sim`. Of our crates, it uses only `matter` and `chunks`.
- `sim/` has no graphics in it. It has the server, which runs the world and saves it, and the client's side of talking to it.
- `server/` runs a world without a game, for others to join.
- `launcher/` gets the game, starts it, and updates itself. It has its own releases: `docs/launcher.md`.
- `metrics/` counts things and serves them to Prometheus, and knows nothing of the game. What a server counts is in `sim/src/metrics.rs`.
- `say/` prints messages: use its `say!`, not `eprintln!`, which crashes the program when it can't print.
- `site/` is the page at https://taiga.losha.dev: a container that `projects/taiga.yml` in thetazero/box runs, pinned by digest.
- The server at taigaserver.losha.dev is a release's or release candidate's, as a container (`server/Dockerfile`), in `projects/taigaserver.yml` there. Its password is in that file, and may never be in this repo, its issues, PRs or logs, which are public.
- `src/` draws what `Client` knows, and changes the world only through `Action`. Single player works the same way.
- Art style: blocks and items are aligned to a 16 × 16 × 16 grid, never shifted or tilted off it. Only plants drawn as an X, and what turns, like wheels and axles, may leave it. Animals and vehicles don't have to fit the grid, but should match the look: boxy, like the rest of the game.
- The world wraps around, and nothing is ever moved for that: keep things by `ChunkPos`, in `Places`, or at a `Point`. Work with how far things are from each other, not with `raw` coordinates. Read the top of `matter/src/torus.rs` before adding what stays somewhere, or is random by place.
- Mostly unit tests, and few but good integration tests. Put a rule, like a rate, a threshold or what becomes of something, in a small function, and test that next to it, in `mod tests`. What runs a whole world is only to test that parts work together, about once per feature, and stops once it knows.
- Test: run only the tests for what you changed, like `cargo test --workspace sled`. Never run the full suite locally: push, and CI runs it.
- No test takes over 5 seconds in CI, except those in `slow-tests.txt`, which only the user approves. First make it faster: load less land, simulate less time, or test a small function.
- Picture without a window: `cargo run --release -- picture SCENE out.png`. What's there is a function in `src/picture/scenes.rs`; the command's options only say how to look at it. Never add one that stages something. Only commit scenes that are taken again.
- If a screenshot fails, say so in the PR. Never force the other graphics card, as with `VK_DRIVER_FILES`: that one uses the machine's own memory, and can take down the desktop.
- Move a house, and the player, from an old world to a new one: `docs/moving-houses.md`.
- Try something in a world, with things built and gear to wear: `taiga edit` and `taiga play`, in `docs/editing-worlds.md`. Don't write code for it.
- Keep existing worlds working when that's simple, as when blocks or items are added or removed. Don't do anything crazy for it: major changes may break them.
- Try out changes to the ecology with quick, cheap runs. A PR with a major one ends with a report with animal counts and plots: use the `ecology-report` skill.
- A PR that could make ticks longer says what share of a tick its code takes: time only that code. If that's negligible, say so and stop there. If not, benchmark whole ticks before and after (`docs/timing.md`), and only report a difference that's clearly over the noise, never a single slowest tick.
- A PR that changes game mechanics a player can see shows them in pictures or videos.
- Before marking a PR ready, look at its screenshots and fix anything obviously wrong, above all snow: floating, missing or in towers.
- `README.md` is only for getting started: get the game, build it, run a server. New features don't go in it. A new server setting is a row in `docs/server.md`.
- This file and `docs/design.md` hold only rules and the user's decisions. No lists of what's built, history, dates or suggestions.

## Working here

- Be proactive: if something's wrong, in the game or in CI, tests and tools, put up a PR that fixes it, whether or not you caused it. A PR that gets closed costs little.
- Make the gameplay choices that come up, and say in the PR what you chose.
- Seems off but needs discussion? File an issue labelled `claude`. Nobody works on it until the user says so.
- Each tab has its own limits: 4 GB of memory, past which its biggest process is killed, and 6 cores. Keep what you run at once within that. No slots or locks shared between tabs.
- Talk to the other tabs over the ether, so that two of you don't fix the same thing.
- If the tests or the build go over CI's time limit, make them faster, never raise the limit.
- Failing or slow tests, and slow compilation, are your job, whoever caused them. Never call them out of scope, or hand them to an issue or another tab: fix them.
- Only the user decides what merges.
