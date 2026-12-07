#!/bin/bash
# usage: tools/old-land.sh COMMIT SAVE OUT
# Writes the land of a save as that version of the game generates it. See docs/moving-houses.md.
set -euo pipefail
[ $# = 3 ] || { sed -n 2,3p "$0"; exit 2; }
tools=$(dirname "$(realpath "$0")")
root=$(dirname "$tools")
commit=$(git -C "$root" rev-parse --verify "$1^{commit}")
save=$(realpath "$2") out=$(realpath "$3")
[ ! -e "$out" ] || { echo "$out already exists" >&2; exit 1; }
old=$root/target/old-land/$commit
rm -rf "$old" && mkdir -p "$old"
git -C "$root" archive "$commit" sim Cargo.lock | tar -x -C "$old"
mkdir -p "$old/sim/examples"
cp "$tools/old-land.rs" "$old/sim/examples/old-land.rs"
mv "$old/Cargo.lock" "$old/sim/"
printf '\n[workspace]\n' >> "$old/sim/Cargo.toml"
cd "$old/sim"
CARGO_TARGET_DIR=$root/target/old-land/target cargo run --quiet --release --example old-land -- "$save" "$out"
echo "wrote $out"
