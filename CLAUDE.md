# Notes for Claude

A cube-world survival game: get through a taiga winter. **Read `docs/design.md` first.** It separates what the user decided from what Claude only suggested: follow the first, ask before relying on the second.

- **Rust, wgpu, winit. No Bevy or other ECS:** the world is nearly all grids (the user's call, 2026-12-06).
- Desktop first. This machine has Intel Iris Xe and an RTX 3050 laptop GPU, 20 threads and 14 GB of RAM.
- **wgpu 30's API is newer than you may remember.** Working code on this machine, to copy from: `~/Documents/tankit/src/render/mod.rs` (device, pipelines, reverse Z, headless PNG renders), `~/Documents/retrox/crates/client/src/main.rs` (winit 0.30 loop, mouse capture).
- Nothing is built yet. The first step is the world and the far view.
