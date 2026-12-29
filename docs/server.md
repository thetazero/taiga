# Running a server

`taiga-server "World 1"` runs that world of yours, `taiga-server worlds/Ours.taiga` the one in that file, and without either, it's one called Server. If it isn't there yet, it's a new one: hardcore with `--hardcore`, with cheats with `--cheats`, and with [advancements](advancements.md) with `--advancements`. Later, change those in the `.json` file with the name of the world, next to it. Everyone needs the same version of the game as the server.

Ctrl+C saves the world and stops it. Don't have the same world open in the game meanwhile.

## Settings

They're in `taiga-server.json`, next to the world. Restart the server after changing them. `--settings other.json` uses another file, like for a second server.

| | | |
|---|---|---|
| `password` | `"long winter"` | |
| `whitelist` | `"friends.txt"` | A file with the ID of a player on each line, and a name after it if you like. Everyone copies theirs in the game, under “Join a server”. Changes to it work at once |
| `port` | `24543` | TCP |
| `metrics_port` | `24544` | For Prometheus, at `/metrics`. Anyone who can reach it can read it |
| `max_players` | `8` | |
| `public_waypoints` | `10` | How many waypoints each player can show everyone. `0` for none |
| `advancements` | `"ours.json"` | A file with your own advancements, instead of those that come with the game, for a world that has them on: [how to write one](advancements.md) |
| `opens` | `"2026-12-31T18:00:00Z"` | Whoever joins before then waits, and time stands still |

## On the internet

Give it a long password or a whitelist: there's no limit to how often someone can guess. The connection isn't encrypted, so others on the way could listen in, or take over. A VPN keeps them out.

## In a container

`ghcr.io/thetazero/taiga-server`, with a tag for each version. It needs a password in `TAIGA_PASSWORD`, and can have the path of a whitelist in `TAIGA_WHITELIST`. Everything else is in `/data`, which has to belong to user 1000: the world, `taiga-server.json`, and reports of crashes in `crashes`. `ghcr.io/thetazero/taiga-site` is the website, and counts down to the time in `TAIGA_OPENS`.
