# taiga

A block game about surviving a taiga winter. Design: `docs/design.md`.

- Rust, wgpu and winit. No Bevy.
- `sim/` has no graphics in it. It has the server, which runs the world and saves it, and the client's side of talking to it.
- `server/` runs a world without a game, for others to join.
- `site/` is the page at https://taiga.losha.dev: a container that `projects/taiga.yml` in thetazero/box runs, pinned by digest.
- The server at taigaserver.losha.dev is the last release's, as a container (`server/Dockerfile`), in `projects/taigaserver.yml` there. Its password is in that file, and may never be in this repo, its issues, PRs or logs, which are public.
- `src/` draws what `Client` knows, and changes the world only through `Action`. Single player works the same way.
- The world wraps around, and nothing is ever moved for that: keep things by `ChunkPos`, in `Places`, or at a `Point`. Work with how far things are from each other, not with `raw` coordinates. Read the top of `sim/src/torus.rs` before adding what stays somewhere, or is random by place.
- Mostly unit tests, and few but good integration tests. Put a rule, like a rate, a threshold or what becomes of something, in a small function, and test that next to it, in `mod tests`. What runs a whole world is only to test that parts work together, about once per feature, and stops once it knows.
- Test: run only the tests for what you changed, like `cargo test --workspace sled`. Never run the full suite locally: push, and CI runs it.
- No test takes over 5 seconds in CI, except those in `slow-tests.txt`, which only the user approves. First make it faster: load less land, simulate less time, or test a small function.
- Screenshot without a window: `cargo run --release -- --screenshot out.png`. Options are in `src/screenshot.rs`.
- Move a house, and the player, from an old world to a new one: `docs/moving-houses.md`.
- Keep existing worlds working when that's simple, as when blocks or items are added or removed. Don't do anything crazy for it: major changes may break them.
- Before marking a PR ready, look at its screenshots and fix anything obviously wrong, above all snow: floating, missing or in towers.
- This file and `docs/design.md` hold only rules and the user's decisions. No lists of what's built, history, dates or suggestions.
