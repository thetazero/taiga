#!/bin/bash
# Takes the page's pictures of the house that house.py builds: site/pictures.sh [NAME...], from the repo's root.
# With SIZE=1280,720 and OUT=folder, it's quick and only to look at. It needs Pillow.
set -euo pipefail

size=${SIZE:-2560,1440}
out=${OUT:-site/pictures}
temp=$(mktemp -d)
trap 'rm -r "$temp"' EXIT

# The scenes are in src/picture/scenes.rs, and have the house there.
rm -f target/house.taiga
site/house.py target/house.taiga

names=("$@")

# take NAME OPTION...
take() {
  local name=$1
  shift
  if [[ ${#names[@]} -gt 0 && " ${names[*]} " != *" $name "* ]]; then return; fi
  cargo run -q --release -- picture "$name" "$temp/$name.png" --size "$size" "$@"
  python3 - "$temp/$name.png" "$out/$name" <<'PYTHON'
import sys
from PIL import Image

picture = Image.open(sys.argv[1]).convert("RGB")
picture.save(f"{sys.argv[2]}.webp", quality=82, method=6)
picture.resize((1200, 675), Image.LANCZOS).save(f"{sys.argv[2]}-small.webp", quality=80, method=6)
PYTHON
}

for name in rain greenhouse ice house house-heat inside buried; do take $name; done
take lights --field-of-view 90
