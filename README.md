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

### Together

Choose “Open to LAN” in the pause menu, and it shows up for others on your network under “Join a world”. If it doesn't, as some networks don't allow it, they can type in the address that the pause menu shows. A firewall has to let port 24543 through, UDP to see worlds and TCP to have others join yours. With `ufw` on Linux: `sudo ufw allow 24543`. They can play for as long as you're in the world. Until you open it, nobody can join, and it's closed again the next time you play it.

To have a world that's there for everyone at any time, run it on a server.

## Run a server

`taiga-server` runs a world without anyone's game. It comes with the game, and needs no graphics or sound, so it runs on any computer:

```
taiga-server "saves/World 1.taiga"
```

That can be a world you've played alone, or one that isn't there yet, which it starts. Without a file, it's `saves/Server.taiga`. To build and run it: `cargo run --release -p taiga-server -- "saves/World 1.taiga"`.

- **Join** it under “Join a world”, where it's listed on the same network. From elsewhere, type in its address. Everyone needs the same version of the game as the server.
- **Stop** it with Ctrl+C. It saves the world then, every minute, and when the last player leaves. Don't have the same world open in the game meanwhile.
- **While nobody's there**, the world stands still. While anyone is, it goes on, even if they pause.
- **From the internet**, TCP port 24543 has to be open, or forwarded to that computer. `--port` picks another, which goes after the address: `example.org:25000`. Anyone who can reach it can join, and the connection isn't encrypted, so only give the address to friends, or use a VPN.
- **Your things** are saved under your number in `player.txt`, next to `settings.txt`, wherever the world is run. Without that file, you're someone new, so keep it.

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
