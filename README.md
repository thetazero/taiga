# taiga

An open-world block game about surviving winter in the taiga, then expanding. Rust, wgpu and winit. `taiga` is a working name.

What it is and what v0 contains: [`docs/design.md`](docs/design.md).

## Play

Download it for Windows, Mac or Linux from [Releases](https://github.com/thetazero/taiga/releases), or build it:

```
cargo run --release
```

It starts in late summer. Winter comes after nine days (a day is 16 minutes) and lasts ten more; get through it alive. Grain comes from grass that's going to seed, and other seeds from turnips, cabbage and flax that grow wild among it. Sow them on bare or grassy ground, and fence them off from deer and hares. Grain is baked over a fire and turnips are roasted, salt makes cabbage into sauerkraut, and flax makes linen clothes. Berry bushes can be dug up and planted. The ground freezes late in autumn, and crops with it, except in a room with fires and a roof of leaves.

Building it needs [Rust](https://rustup.rs), and on Linux, ALSA's headers (`libasound2-dev` on Debian and Ubuntu). Start a new world from the main menu, or load a saved one. Worlds are saved in `saves/`, a file each, every minute and whenever the game is paused or closed.

To play together, choose “Let friends join” in the pause menu, and have them type in the address it shows under “Join a friend”. They need the same version of the game, and to be on the same network, or for TCP port 24543 to be forwarded to your computer.

| | |
|---|---|
| Mouse | Look |
| W A S D | Walk |
| Left Shift | Run |
| Space | Jump, or swim up |
| Left mouse button | Dig, held down, hit an animal, throw a spear or draw a bow, held down and let go, or pick up rocks and sticks |
| Right mouse button | Place, eat (hold), pick, open a door, feed a fire, roast meat, bake grain or light a torch on one, sow grain, or peel a birch |
| Middle mouse button | Take in hand what you look at, if you have some |
| Scroll, or 1 to 0 | Choose what's in hand from the hotbar |
| E | Inventory and crafting. Click a thing and then a slot, or drag it, to move it; or point at it and press 1 to 0. Shift-click a thing to move it to or from the hotbar at once. Click outside to throw it, or with the right button, one of it. Click a recipe to make it, or Shift-click to make as many as you can. The check mark hides those you can't make |
| F | Swap what's in the two hands. In the inventory, put what's pointed at in the off-hand |
| Q | Throw one of what's in hand, or with Ctrl, all of it |
| M | Map. Click to place a waypoint, or on one to edit it: type a name, choose an icon, or remove it. Enter or a click elsewhere when done. Click on a skull to remove it. Drag to look around, and scroll to zoom |
| T | Thermal vision, on or off |
| R | Flow view of water, on or off |
| G | Stress view, on or off: gray blocks carry nothing, then they're green, yellow, and red when about to fall |
| Esc | Pause, or close or leave what's open |
| F11 | Full screen |

## Release

On GitHub, Actions → Release → Run workflow, and type in a new version. It builds the game for Windows, Mac and Linux, and publishes them if all three work.

## Sound

All sounds are made in code (`src/sounds.rs`), so there are no sound files to license. `cargo run --release -- --sounds FOLDER` writes them to a folder to listen to.
