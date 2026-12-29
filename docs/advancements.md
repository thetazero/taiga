# Advancements

A world has them if that's switched on when it's made, or later with `"advancements": true` in the `.json` file next to it. They're off by default: then P shows only stats, which are always counted.

Players earn each of them once, when what they've done in a world reaches something. P shows a player their own, and all that they've done. Those that come with the game are in [`sim/src/advancements.json`](../sim/src/advancements.json).

A server can have others instead. Copy that file next to `taiga-server.json`, change it, have `advancements` in there be its name, and restart the server:

```json
{
  "announce": true,
  "lines": [
    {
      "name": "The hunt",
      "icon": "bow",
      "advancements": [
        {
          "name": "First hunt",
          "icon": "spear",
          "when": [{"stat": "killed", "reaches": 1}]
        },
        {
          "name": "Dragon slayer",
          "icon": "dragon egg",
          "after": "First hunt",
          "when": [{"stat": "killed", "of": "ice dragon", "reaches": 1}],
          "gives": [{"item": "copper ingot", "count": 5}]
        },
        {
          "name": "Lone wolf",
          "after": "First hunt",
          "when": [{"stat": "killed", "of": "wolf", "reaches": 1}, {"stat": "winters survived", "reaches": 1}],
          "announce": false
        }
      ]
    }
  ]
}
```

Advancements come in lines, which the screen shows one at a time. Each line has a `name` of up to 16 letters, and an `icon`, which is any item or block.

| | |
|---|---|
| `name` | It has to fit in 2 rows of 11 letters. Players who have one are known by it, so whoever earned one that's then called something else can earn it again |
| `icon` | Without it, it's the item that `when` is about, or the icon of the line |
| `after` | One before it in the same line, which it's shown under. At most 3 fit side by side. It's only how it's shown: it can be earned first |
| `when` | Up to 3 goals. All of these have to be reached. `of` is only for some stats, and without it, all of them count |
| `gives` | Up to 3 kinds of items, by the names that the game shows. Without it, it's only for bragging |
| `announce` | Whether everyone is told in the chat. The one at the top is for those that don't say, and is `true` if it's left out |

One that's new is earned at once by whoever has done enough already.

## Stats

Blocks go by their plain names: a `torch` is also one that's lit or on a wall, and a `spruce log` one that lies.

| `stat` | `of` | Counted in |
|---|---|---|
| `played` | | seconds in the game |
| `walked`, `skied`, `swum`, `ridden` (animals), `boated`, `driven` (sleds, carts and trains) | | blocks |
| `winters survived`, `died` | | times |
| `around the world` | `north to south` or `east to west` | times, all the way in one life |
| `killed` | an animal, or `player` | times |
| `caught`, `tamed` | an animal | times |
| `dug` | a block | times |
| `placed` | a block, `keel`, `sled`, `big sled`, `cart`, `engine car` or `train car` | pieces |
| `crafted`, `eaten` | an item or block | pieces |
| `smelted` | an ingot | pieces, taken or dug out of a cast |
