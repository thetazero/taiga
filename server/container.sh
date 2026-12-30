#!/usr/bin/env bash
# container.sh PROGRAM IMAGE [OPTIONS]: put a taiga-server that's been built in a container image, and try that like a box runs
# it. The options are for `docker build`.
set -euo pipefail
program=$1 image=$2
shift 2
context=$(mktemp -d)
name=taiga-server-trial-$$
clean() {
  docker rm -f "$name" > /dev/null 2>&1 || true
  docker volume rm "$name" > /dev/null 2>&1 || true
  rm -r "$context"
}
trap clean EXIT

cp "$program" "$context/taiga-server"
docker build -t "$image" -f "$(dirname "$0")/Dockerfile" --label "org.opencontainers.image.source=https://github.com/thetazero/taiga" "$@" "$context"

# If it did start, it would go on until it's stopped.
code=0
timeout 20 docker run --rm --name "$name" "$image" || code=$?
if [ $code = 0 ] || [ $code = 124 ]; then
  echo "It started without a password."
  exit 1
fi

# How many lines of its log have this.
said() { docker logs "$name" 2>&1 | grep -c "$1" || true; }
# Wait until it has said this so many times. It takes a while until a new world has its animals.
wait_for() {
  for _ in $(seq 120); do
    if [ "$(said "$1")" = "$2" ]; then return; fi
    sleep 1
  done
  docker logs "$name"
  echo "It didn't say \"$1\" $2 times."
  exit 1
}

# Not the real password, of course.
docker run -d --name "$name" -e TAIGA_PASSWORD=trial -v "$name:/data" -p 127.0.0.1::24544 \
  --read-only --tmpfs /tmp --cap-drop ALL --security-opt no-new-privileges "$image"
wait_for "with its password" 1
# Releases that are out already may not have that, and their containers can still be built.
if [ "$(said "/metrics")" != 0 ]; then
  address=$(docker port "$name" 24544/tcp | head -n 1)
  if ! curl -fsS --max-time 5 "http://$address/metrics" | grep "^taiga_tick_seconds_count"; then
    echo "It didn't tell how it's doing."
    exit 1
  fi
fi
# The same.
if [ "$(said "taiga-server animals")" != 0 ] && ! docker exec "$name" taiga-server animals moose | grep "^moose: "; then
  echo "It didn't tell how many moose there are."
  exit 1
fi
docker stop "$name"
wait_for "^Saved" 1
docker start "$name"
wait_for "with its password" 2
if [ "$(said "Starting a new world")" != 1 ]; then
  docker logs "$name"
  echo "Its world was gone after a restart."
  exit 1
fi
echo "It runs, and keeps its world."
