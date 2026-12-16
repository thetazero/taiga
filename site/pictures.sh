#!/bin/bash
# Takes the page's pictures of the house that house.py builds: site/pictures.sh [NAME...], from the repo's root.
# With SIZE=1280,720 and OUT=folder, it's quick and only to look at. It needs Pillow.
set -euo pipefail

size=${SIZE:-2560,1440}
out=${OUT:-site/pictures}
temp=$(mktemp -d)
trap 'rm -r "$temp"' EXIT

site/house.py "$temp/house.taiga"

# By winter, torches have burned down, and someone has shoveled the deck and the steps.
winter="air,256,55,513,258,58,530;air,259,55,519,259,58,521"
for i in 0 1 2 3 4 5; do
  winter+=";air,$((260 + i)),$((55 - i)),519,$((260 + i)),$((57 - i)),521"
done
for z in 512 518 522 531; do winter+=";lit torch,259,56,$z,259,56,$z"; done
for x in 265 271 277 283; do for z in 518 522; do winter+=";lit torch,$x,51,$z,$x,51,$z"; done; done
for y in 57 60; do
  winter+=";lit torch on a wall to the north,254,$y,518,254,$y,518;lit torch on a wall to the south,254,$y,522,254,$y,522"
done

# What falls is only drawn: hours at which it really snows hard would put torches out.
names=("$@")

# take NAME OPTION...
take() {
  local name=$1
  shift
  if [[ ${#names[@]} -gt 0 && " ${names[*]} " != *" $name "* ]]; then return; fi
  cargo run -q --release -- --screenshot "$temp/$name.png" --save "$temp/house.taiga" --size "$size" --wait 60 "$@"
  python3 - "$temp/$name.png" "$out/$name" <<'PYTHON'
import sys
from PIL import Image

picture = Image.open(sys.argv[1]).convert("RGB")
picture.save(f"{sys.argv[2]}.webp", quality=82, method=6)
picture.resize((1200, 675), Image.LANCZOS).save(f"{sys.argv[2]}-small.webp", quality=80, method=6)
PYTHON
}

take rain --eye 283,52.5,505 --look -115,7 --weather rain \
  --boats "271,513,-70,wood,-.r-.lf.sr" \
  --friends "270,510,0,0,stand,fur coat;270,512,0,0,stand,fur hat,leather coat"
take greenhouse --eye 248,57,512.6 --look 4,-10 --hour 446 --put "$winter" --weather storm \
  --friends "248.6@55,506.5,180,-10,stand,leather coat,leather trousers,turnip"
# A hole in the ice, with little snow around it.
shoveled="thick ice,266,48,503,284,48,516;air,266,49,503,284,52,516"
hole="2 snow layers,266,49,503,284,49,516;air,272,49,507,277,49,512;lit torch,277,49,512,277,49,512"
hole+=";water,274,48,509,275,48,510"
take ice --eye 281.5,51.2,505.5 --look -119,1 --hour 425.6 --put "$winter;$shoveled" --weather snow \
  --friends "273@49,509.8,90,-40,stand,fur hat,fur coat,fur trousers,fishing rod;275@49,511.9,0,-40,stand,leather coat,leather trousers,fishing rod" \
  --last-put "air,266,49,503,284,52,516;$hole" --friends-cast 2
take house --eye 274,55,507 --look -121,9 --hour 424 --put "$winter" --weather "light snow" \
  --animals "deer,262,505,120"
take house-heat --eye 274,55,507 --look -121,9 --hour 424 --put "$winter" --weather "light snow" --thermal true \
  --animals "deer,262,505,120"
take inside --eye 252.5,57,516.6 --look -144,-12 --hour 452 --put "$winter" --weather storm \
  --friends "247.6@55,522.5,-132,-37,use,linen shirt,leather trousers;249.3@55,520.8,145,-28,use,fur hat,fur coat,fur trousers,fur boots"
take buried --eye 274,57,507 --look -118,5 --hour 446 --snow 30 --weather clear \
  --friends "265,513,-120,-20,dig,fur coat,fur trousers,fur boots,fur hat,stone shovel"
take lights --eye 284,52.5,562 --look -42,24 --hour 338 --put "$winter" --field-of-view 90 \
  --animals "wolf,280,555,-40;wolf,276,556,-10;wolf,281.5,551,-70"
