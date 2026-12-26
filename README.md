# taiga

An open-world block game about surviving winter in the taiga, then expanding. Rust, wgpu and winit. `taiga` is a working name.

What it is and what v0 contains: [`docs/design.md`](docs/design.md).

## Play

Download it for Windows, Mac or Linux from [taiga.losha.dev](https://taiga.losha.dev) or [Releases](https://github.com/thetazero/taiga/releases), or build it:

```
cargo run --release
```

It starts in late summer. Winter comes after nine days (a day is 16 minutes) and lasts ten more; get through it alive.

Building it needs [Rust](https://rustup.rs), and on Linux, ALSA's headers (`libasound2-dev` on Debian and Ubuntu). “Play” in the main menu has your worlds and the servers you've joined, and starts new worlds. Worlds are saved every minute and whenever the game is paused or closed.

Your worlds, a file each in `saves`, your settings and who you are are in one folder, whichever version you play and wherever it is, so updating the game keeps them:

| | |
|---|---|
| Windows | `%APPDATA%\taiga` |
| Mac | `~/Library/Application Support/taiga` |
| Linux | `~/.local/share/taiga` |

If a world was last played on another release, the game asks before opening it, and first keeps a copy of it as it was in `saves/before`. To go back to that one, move it, and the `.json` file next to it, up into `saves`, and play it on the release it's from. A world from a release that's too old can't be opened: the game says so, and leaves its file as it is.

A new world can be hardcore, where whoever dies is out for 10 minutes, and has to leave if it's someone else's or on a server, and have cheats on, which let you leave your body behind and fly around with V. Both are off unless you turn them on. To change them later, edit the small file next to the world in that folder, like `saves/World 1.json`, and load the world again:

```json
{
  "cheats": false,
  "hardcore": false
}
```

### Together

Choose “Open to LAN” in the pause menu, and it shows up for others on your network under “Play”. If it doesn't, as some networks don't allow it, they can type in the address that the pause menu shows, under “Join a server”. A firewall has to let port 24543 through, UDP to see worlds and TCP to have others join yours. With `ufw` on Linux: `sudo ufw allow 24543`. They can play for as long as you're in the world. Until you open it, nobody can join, and it's closed again the next time you play it.

To have a world that's there for everyone at any time, run it on a server.

## Run a server

`taiga-server` runs a world without anyone's game. It comes with the game, and needs no graphics or sound, so it runs on any computer:

```
taiga-server "World 1"
```

That's a world you've played alone, by its name in the game. It can also be a file, like `worlds/Ours.taiga`, and if that isn't there yet, it starts a new world in it. Without either, it's a world called Server, which is with your others. A new one is hardcore with `--hardcore`, and has cheats on with `--cheats`. Later, change those in the `.json` file next to it, like `Server.json`, and start the server again. To build and run it: `cargo run --release -p taiga-server -- "World 1"`.

- **Join** it under “Play”, where it's listed on the same network. From elsewhere, choose “Join a server” there, and type in its address. Once you've joined it, it stays in the list, with its password, so the next time takes one click. To take it off, select it and press Delete. The passwords are in `servers.txt`, next to the folder with your worlds, as plain text. Everyone needs the same version of the game as the server.
- **Its settings** are in `taiga-server.json`, which it writes next to the world when it first starts. Change them there, and start it again. Worlds in the same folder share that file: to give one its own, like to run two at once, copy it, and start that one with `--settings other.json`. What you leave out is as it is here:

  ```json
  {
    "password": null,
    "whitelist": null,
    "port": 24543,
    "metrics_port": 24544,
    "max_players": null,
    "opens": null
  }
  ```
- **With a password**, only those who know it can join: `"password": "long winter"`. The game asks for it. It's in that file as plain text, which other users of that computer can't read once the server has started with it. On Windows, that's up to the folder.
- **With a whitelist**, only those on it can join: `"whitelist": "friends.txt"`. That's a file next to the settings, with an ID on each line, and a name after it, so that you know whose it is. Everyone finds theirs in the game under “Join a server”, with “Copy my ID”, and sends it to you: it's safe to share, as nobody can join with only that. The file is read again whenever it changes, and whoever you take off it is kicked. If the file is gone, the server goes on with what it said last. It works with a password, or without one.

  ```
  34750f98bd59fcfc946da45aaabe933b Zoë
  # This is only a note.
  ```
- **With a limit of players**, only so many can play at once. Whoever comes when it's full is told so, and what the limit is. Set it like `"max_players": 8`.
- **While it starts**, which takes longest with a new world, whoever joins is told that it's starting up, and how far it is.
- **With an opening time**, nobody gets in before it. It's like `"opens": "2026-12-31T18:00:00Z"`, or `"2026-12-31T19:00:00+01:00"`, which is the same time. The world is ready before then, but its time stands still. Whoever joins early sees how long it still is and who else is waiting, and gets in by themselves when it opens. If you restart the server before then, they get back to it by themselves. They need the password and to be on the whitelist, if there are any, to wait too, and count for the limit of players. After that time, it changes nothing, so it can stay there.
- **Stop** it with Ctrl+C. It saves the world then, every minute, and when the last player leaves. Don't have the same world open in the game meanwhile.
- **While nobody's there**, the world stands still. While anyone is, it goes on, even if they pause.
- **From the internet**, TCP port 24543 has to be open, or forwarded to that computer. `port` in its settings picks another, which goes after the address: `example.org:25000`. Anyone who can reach it can join, so give it a whitelist, or a password, and a long one, as there's no limit to how often someone can guess. The password itself is never sent, but the connection isn't encrypted, so others on the way could still listen in, or take over. A VPN keeps them out. Only join servers whose owner you trust: while you join, they could pretend to be you on another server.
- **Your things** are saved with the world, wherever it's run. Every version of the game on your computer is the same player, so they're still yours after an update. What makes you that player is the secret key in `player.key`, next to the folder with your worlds. Never send it to anyone. To be the same player on another computer, copy it there together with `player.txt`, before you play there: worlds that you haven't been in since there were keys know you by the number in that one. Keep a copy of both: without the key, you'd be someone new.
- **How it's doing** is at `/metrics` on TCP port 24544, like `http://example.org:24544/metrics`, for [Prometheus](https://prometheus.io): `rate(taiga_tick_seconds_count[1m])` is the ticks per second, of which there should be 60 while anyone is there. It also tells how long ticks and new chunks take, where the time of a tick goes, and how many players there are. Anyone who can reach that port can read it. `metrics_port` in its settings picks another.
- **If it crashes**, it leaves a report in the folder `crashes` next to the world, which says what went wrong and in which version, but not the password. It also writes that to its log. In the container, that's `/data/crashes`, so it's still there after a restart.
- **In a container:** `ghcr.io/thetazero/taiga-server` has the server of the latest release, and one tagged with each version, like `:0.3.0` or `:0.8.0-rc.2`. It needs a password in the environment variable `TAIGA_PASSWORD`, listens on TCP port 24543, with `/metrics` on 24544, and keeps its world in `/data`, which has to belong to user 1000. For a whitelist too, put it there, and its path in `TAIGA_WHITELIST`, like `/data/whitelist.txt`. Those two go before what's in its settings, which are in `/data/taiga-server.json`. The website, `ghcr.io/thetazero/taiga-site`, counts down to an opening time if it's given the same one in `TAIGA_OPENS`.

| | |
|---|---|
| Mouse | Look |
| W A S D | Walk |
| Left Shift | Run |
| Ctrl | Crouch: go slowly, not over edges, and into gaps 1.5 blocks tall. In water, dive |
| Space | Jump, or swim up |
| Left mouse button | Dig or hit, held down. With a spear or a bow, hold to aim and let go |
| Right mouse button | Use or place what's in hand, or use what you look at. Hold to eat. With nothing in hand to use, name a tame animal |
| Middle mouse button | Take in hand what you look at, if you have some |
| Scroll, or 1 to 0 | Choose what's in hand from the hotbar |
| E | Inventory and crafting. Click a thing and then a slot, or drag it, to move it; or point at it and press 1 to 0. Shift-click a thing to move it to or from the hotbar at once. Click outside to throw it, or with the right button, one of it. Click a recipe to make it, or Shift-click to make as many as you can. The check mark hides those you can't make |
| F | Swap what's in the two hands. In the inventory, put what's pointed at in the off-hand |
| Q | Throw one of what's in hand, or with Ctrl, all of it |
| M | Map, with where the other players are: blue arrows with their names, at its edge if they're farther away. Click to place a waypoint, or on one to edit it: type a name, choose an icon, or remove it. Enter or a click elsewhere when done. Click on a skull to remove it. Drag to look around, and scroll to zoom |
| T | Thermal vision, on or off |
| R | Flow view of water, on or off |
| G | Stress view, on or off: blocks with something under them are gray, and those that reach out sideways go from green to yellow to orange, and are red if they fall |
| V | With cheats on, leave your body behind and fly through anything, or go back to it. Scroll to change how fast |
| Enter | Say something to everyone in the world, however far away. It shows in the bottom left, with who joined, left or died, for 10 seconds, or as long as you type. Nothing of it is saved |
| Esc | Pause, or close or leave what's open |
| F3 | Where you are, which way you look, frames per second and the block you look at, on or off |
| F3 + B | Hitboxes, on or off: what can be hit of animals, players, sleds and boats |
| F3 + G | Chunk borders, on or off: yellow around the chunk you're in, and red at the corners of those next to it |
| F11 | Full screen |

## Release

On GitHub, Actions → Release → Run workflow, and type in a new version. It builds the game for Windows, Mac and Linux, publishes Windows and Linux if both work, with the server and the site as containers, and adds the Mac download when that's built. A release candidate, like `0.8.0-rc.1`, does the same.

## Sound

All sounds are made in code (`src/sounds.rs`), so there are no sound files to license. `cargo run --release -- --sounds FOLDER` writes them to a folder to listen to.
