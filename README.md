# taiga

A block game about surviving a taiga winter, alone or with friends. Download it for Windows, Mac or Linux from [taiga.losha.dev](https://taiga.losha.dev).

## Build

With [Rust](https://rustup.rs), and on Linux, ALSA's headers (`libasound2-dev` on Debian and Ubuntu):

```
cargo run --release
```

## Run a server

```
taiga-server "World 1"
```

That's one of your worlds, or a new one. The server comes with the game; to build it, `cargo run --release -p taiga-server -- "World 1"`. A password and the like go in `taiga-server.json`, which it writes next to the world. For others to join from the internet, open TCP port 24543. More, and the container: [`docs/server.md`](docs/server.md).

## Your files

| | |
|---|---|
| Windows | `%APPDATA%\taiga` |
| Mac | `~/Library/Application Support/taiga` |
| Linux | `~/.local/share/taiga` |

Worlds are in `saves`. Never give anyone `player.key`: whoever has it can play as you.

## More

- [`docs/design.md`](docs/design.md): what the game is
- [`docs/editing-worlds.md`](docs/editing-worlds.md): try something out in a world
- [`docs/releasing.md`](docs/releasing.md): make a release
