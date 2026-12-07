# taiga

A block game about surviving a taiga winter. Design: `docs/design.md`.

- Rust, wgpu and winit. No Bevy.
- `sim/` has no graphics in it; `src/` only reads it.
- Test: `cargo test --workspace`.
- Screenshot without a window: `cargo run --release -- --screenshot out.png`. Options are in `src/screenshot.rs`.
- Existing worlds must always load and keep working, whatever is added, changed or removed. Only when world generation changes, do nothing to fit what's built to the new land.
- Before marking a PR ready, look at its screenshots and fix anything obviously wrong, above all snow: floating, missing or in towers.
- This file and `docs/design.md` hold only rules and the user's decisions. No lists of what's built, history, dates or suggestions.
