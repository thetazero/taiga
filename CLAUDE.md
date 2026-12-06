# Notes for Claude

A cube-world survival game: get through a taiga winter. **Read `docs/design.md` first.** It separates what the user decided from what Claude only suggested: follow the first, ask before relying on the second.

- **Rust, wgpu, winit. No Bevy** (the user's call, 2026-12-06).
- **Simulation and rendering are split:** the simulation has no graphics in it, and the renderer only reads it.
- Nothing is built yet. The first step is the world and the far view.
