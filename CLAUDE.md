# Notes for Claude

A cube-world survival game: get through a taiga winter. **Read `docs/design.md` first.** It separates what the user decided from what Claude only suggested: follow the first, ask before relying on the second.

- **Rust, wgpu, winit. No Bevy** (the user's call, 2026-12-06).
- **Simulation and rendering are split:** the simulation (`sim/`, its own crate) has no graphics in it, and the renderer (`src/`) only reads it.
- Built so far: a taiga to walk around in, with a far view (`src/far.rs`), and surviving a night: heat (`sim/src/heat.rs`), digging and placing, foraging, crafting and saving; snow (`sim/src/snow.rs`); water that floods what's dug (`sim/src/water.rs`); and tall grass (`sim/src/grass.rs`). The order of work is in `docs/design.md`.
- `cargo test --workspace` runs the tests. `cargo run --release -- --screenshot out.png --at X,Z --look YAW,PITCH` draws a frame without a window; `--save FILE`, `--hour HOUR` (past 24 for later days), `--snow LAYERS`, `--grass HOURS` (of growth), `--dig PROGRESS` (0 to 1, of what's looked at) and `--hud play` set the scene.
