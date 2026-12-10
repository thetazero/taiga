# taiga

A block game about surviving a taiga winter. Design: `docs/design.md`.

- Rust, wgpu and winit. No Bevy.
- `sim/` has no graphics in it; `src/` only reads it.
- The world wraps around, but coordinates don't. Read the top of `sim/src/torus.rs` before adding what stays somewhere, or is random by place.
- Test: `cargo test --workspace`.
- Screenshot without a window: `cargo run --release -- --screenshot out.png`. Options are in `src/screenshot.rs`.
- Move a house, and the player, from an old world to a new one: `docs/moving-houses.md`.
- Keep existing worlds working when that's simple, as when blocks or items are added or removed. Don't do anything crazy for it: major changes may break them.
- Before marking a PR ready, look at its screenshots and fix anything obviously wrong, above all snow: floating, missing or in towers.
- This file and `docs/design.md` hold only rules and the user's decisions. No lists of what's built, history, dates or suggestions.
- Don't add to `docs/design.md` unless the user asks for that. How things work in detail is in the code.
