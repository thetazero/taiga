# Notes for Claude

A cube-world survival game: get through a taiga winter. **Read `docs/design.md` first.** It separates what the user decided from what Claude only suggested: follow the first, ask before relying on the second.

- **Rust, wgpu, winit. No Bevy** (the user's call, 2026-12-06).
- **Simulation and rendering are split:** the simulation (`sim/`, its own crate) has no graphics in it, and the renderer (`src/`) only reads it.
- Built so far: a taiga to walk around in, with a far view (`src/far.rs`), and surviving a night: heat (`sim/src/heat.rs`), digging and placing, foraging, crafting and saving; sticks that fall and trees to fell (`sim/src/trees.rs`); snow (`sim/src/snow.rs`); water that floods what's dug (`sim/src/water.rs`); tall grass (`sim/src/grass.rs`); animals to hunt and wolves that hunt you (`sim/src/animals.rs`, `sim/src/paths.rs`); barley to farm (`sim/src/crops.rs`); seasons, storms and a winter to get through (`sim/src/climate.rs`); and a main menu (`src/menu.rs`) with saved worlds (`src/worlds.rs`). The order of work is in `docs/design.md`.
- `cargo test --workspace` runs the tests. `cargo run --release -- --screenshot out.png --at X,Z --look YAW,PITCH` draws a frame without a window; `--save FILE`, `--hour HOUR` (past 24 for later days), `--snow LAYERS`, `--grass HOURS` (of growth), `--dig PROGRESS` (0 to 1, of what's looked at), `--warmth WARMTH`, `--hud play` and `--animals KIND,X,Z,YAW;...` set the scene.
- **Before marking a PR ready, look at each of its screenshots for anything obviously wrong**, whether or not the PR is about it, and fix it. Snow above all: none hanging in the air or wider than what it lies on, no bare ground or pits where there should be snow (under fences, around plants and crops), no towers of it.
