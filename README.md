# taiga

An open-world block game about surviving winter in the taiga, then expanding. Rust, wgpu and winit. `taiga` is a working name.

What it is and what v0 contains: [`docs/design.md`](docs/design.md).

## Play

```
cargo run --release
```

Needs [Rust](https://rustup.rs). Start a new world from the main menu, or load a saved one. Worlds are saved in `saves/`, a file each, every minute and whenever the game is paused or closed.

| | |
|---|---|
| Mouse | Look |
| W A S D | Walk |
| Left Shift | Run |
| Space | Jump, or swim up |
| Left mouse button | Dig, held down |
| Right mouse button | Place, eat, pick, open a door, or feed a fire |
| Scroll, or 1 to 9 | Choose what's in hand |
| E | Craft: W and S choose, a click makes it |
| Esc | Pause, or go back to the main menu from there |
| F11 | Full screen |
