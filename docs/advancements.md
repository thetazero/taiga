# Advancements

Players earn each of them once, when what they've done in a world reaches something. P shows a player their own, and all that they've done. Those that come with the game are in [`sim/src/advancements.json`](../sim/src/advancements.json).

A server can have others instead. Copy that file next to `taiga-server.json`, change it, have `advancements` in there be its name, and restart the server:

```json
{
  "announce": true,
  "advancements": [
    {
      "name": "Dragon slayer",
      "when": [{"stat": "killed", "of": "ice dragon", "reaches": 1}],
      "gives": [{"item": "copper ingot", "count": 5}]
    },
    {
      "name": "Settler",
      "when": [{"stat": "placed", "reaches": 500}, {"stat": "winters survived", "reaches": 1}],
      "announce": false
    }
  ]
}
```

| | |
|---|---|
| `name` | Up to 26 letters. Players who have one are known by it, so whoever earned one that's then called something else can earn it again |
| `when` | All of these have to be reached. `of` is only for some stats, and without it, all of them count |
| `gives` | Up to 3 kinds of items, by the names that the game shows. Without it, it's only for bragging |
| `announce` | Whether everyone is told in the chat. The one at the top is for those that don't say, and is `true` if it's left out |

One that's new is earned at once by whoever has done enough already.

## Stats

Blocks go by their plain names: a `torch` is also one that's lit or on a wall, and a `spruce log` one that lies.

| `stat` | `of` | Counted in |
|---|---|---|
| `played` | | seconds, but not those of the game that go by faster when everyone sleeps |
| `walked`, `skied`, `swum`, `ridden` (animals), `boated`, `driven` (sleds, carts and trains) | | blocks |
| `winters survived`, `died` | | times |
| `around the world` | `north to south` or `east to west` | times, all the way in one life |
| `killed` | an animal, or `player` | times |
| `caught`, `tamed` | an animal | times |
| `dug` | a block | times |
| `placed` | a block, `keel`, `sled`, `cart`, `engine car` or `train car` | pieces |
| `crafted`, `eaten` | an item or block | pieces |
| `smelted` | an ingot | pieces, taken or dug out of a cast |
