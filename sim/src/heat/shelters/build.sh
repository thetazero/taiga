#!/bin/sh
# Builds what's here in new worlds, and exports each once what can't stand has fallen, which only happens in a world that's
# loaded, and around a player: build.sh TAIGA FOLDER [NAME...]. The worlds go in the folder.
set -e
taiga=$(realpath "$1") worlds=$(realpath "$2")
shift 2
cd "$(dirname "$0")"
[ $# -gt 0 ] || set -- $(basename -s .txt ./*.txt)
for name; do
    rm -f "$worlds/$name.built.taiga" "$worlds/$name.taiga" "$name.schematic"
    "$taiga" edit --seed 1 --script "$name.txt" --out "$worlds/$name.built.taiga"
    printf 'origin %s\nplayer 0.5,0,0.5\nwait 12\nexport -16,-8,-16 16,12,16 %s\n' \
        "$(sed -n 's/^# Inside: //p' "$name.txt")" "$name.schematic" > "$worlds/$name.settle.txt"
    "$taiga" edit --save "$worlds/$name.built.taiga" --script "$worlds/$name.settle.txt" --out "$worlds/$name.taiga"
done
