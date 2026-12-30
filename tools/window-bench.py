#!/usr/bin/env python3
"""How long frames take in the game's own window, on a separate server that runs a copy of a saved world, with others who
run around in it. Linux with GNOME only.

    tools/window-bench.py SAVE                   # on a 4K screen that nobody sees
    tools/window-bench.py SAVE --here            # on your own, where the window has to stay in sight
    tools/window-bench.py SAVE --game OTHER/taiga --times 3 -- --view-distance 1024

`--game` is one in a `target/release`, with the server and the walkers that were built with it. What comes after `--` goes
to `taiga bench`. Nothing in it makes a sound, and the save stays as it is. Build it first:

    cargo build --release --workspace --bins --example measure

The screen that nobody sees is a GNOME Shell of its own, without a monitor. It's drawn 60 times a second, and takes
pictures from the graphics card as a real one does, so a frame waits for it in the same way."""

import argparse
import json
import os
import secrets
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

PORT = 25543
SCREEN = "taiga-bench"
RELEASE = Path(__file__).resolve().parent.parent / "target/release"
# Without this, the shell stops drawing once nothing but the game moves, and the game waits for it forever.
KEEP_DRAWING = "imports.gi.GLib.timeout_add(0, 8, () => { global.stage.queue_redraw(); return true; });"
# How many pictures it showed that had something new from the game in them.
COUNT = """
globalThis.shown = 0;
let isNew = false;
global.display.connect("window-created", (_, window) =>
    window.get_compositor_private().connect("damaged", () => { isNew = true; }));
global.stage.connect("after-paint", () => { if (isNew) { isNew = false; globalThis.shown++; } });
1"""


class Programs:
    """What was started, to stop all of it again, with whatever it started."""

    def __init__(self):
        self.running = []

    def start(self, command, log, **more):
        with open(log, "w") as out:
            program = subprocess.Popen(command, stdout=out, stderr=out, start_new_session=True, **more)
        self.running.append(program)
        return program

    def stop(self, program):
        self.running.remove(program)
        for how in (signal.SIGTERM, signal.SIGKILL):
            try:
                os.killpg(program.pid, how)
                program.wait(5)
            except (ProcessLookupError, subprocess.TimeoutExpired):
                continue

    def stop_all(self):
        for program in reversed(self.running[:]):
            self.stop(program)


def until(is_so, what, program, log, seconds=60):
    end = time.monotonic() + seconds
    while not is_so():
        if program.poll() is not None or time.monotonic() > end:
            sys.exit(f"{what} didn't start:\n{Path(log).read_text()[-2000:]}")
        time.sleep(0.2)


def ask_shell(folder, what):
    """What this is in the desktop that nobody sees. None if it isn't there yet."""
    if not (folder / "bus").exists():
        return None
    call = ["gdbus", "call", "--session", "--dest", "org.gnome.Shell", "--object-path", "/org/gnome/Shell"]
    call += ["--method", "org.gnome.Shell.Eval", what]
    env = {**os.environ, "DBUS_SESSION_BUS_ADDRESS": (folder / "bus").read_text().strip()}
    said = subprocess.run(call, env=env, capture_output=True, text=True).stdout.strip()
    return said.removeprefix("(true, '").removesuffix("')") if said.startswith("(true") else None


def watch(folder, over, counts):
    """Look each second how many pictures were shown so far."""
    while not over.wait(1):
        if (shown := ask_shell(folder, "globalThis.shown")) is not None:
            counts.append((time.monotonic(), int(shown)))


def open_desktop(programs, folder, size, x11):
    """Returns what a program needs in its environment to be on it."""
    env = {k: v for k, v in os.environ.items() if k not in ("DISPLAY", "WAYLAND_DISPLAY")}
    # Nothing of the user's own desktop is read or changed.
    for name in ("CONFIG", "CACHE", "DATA"):
        env[f"XDG_{name}_HOME"] = str(folder / name.lower())
    env["GSETTINGS_BACKEND"] = "memory"
    bus, log = folder / "bus", folder / "desktop.log"
    shell = f"gnome-shell --headless --unsafe-mode --virtual-monitor {size} --wayland-display {SCREEN}"
    if not x11:
        shell += " --no-x11"
    command = ["dbus-run-session", "--", "sh", "-c", f'echo "$DBUS_SESSION_BUS_ADDRESS" > "$0"; exec {shell}', str(bus)]
    desktop = programs.start(command, log, env=env)

    until(lambda: ask_shell(folder, KEEP_DRAWING + COUNT) == "1", "the desktop", desktop, log)
    env = {k: v for k, v in os.environ.items() if k not in ("DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY")}
    if x11:
        there = {name: ask_shell(folder, f"imports.gi.GLib.getenv('{name}')") for name in ("DISPLAY", "XAUTHORITY")}
        return {**env, **{name: value.strip('"') for name, value in there.items() if value}}
    return {**env, "WAYLAND_DISPLAY": SCREEN}


def walkers_in(release):
    """How to start the walkers there. In older versions they're a program of their own."""
    alone = release / "examples/walkers"
    measure = release / "examples/measure"
    return [alone] if alone.is_file() and not measure.is_file() else [measure, "walkers"]


def play(programs, folder, options, env):
    """Once, from how the world was when it was saved. Returns whether that worked."""
    world = folder / "world"
    shutil.rmtree(world, ignore_errors=True)
    world.mkdir()
    for file in options.save.parent.iterdir():
        if file.is_file() and file.name.startswith(f"{options.save.stem}."):
            shutil.copy(file, world)
    # In a hardcore world, whoever dies couldn't go on.
    (world / f"{options.save.stem}.json").write_text(json.dumps({"cheats": False, "hardcore": False}))
    (world / "taiga-server.json").write_text(json.dumps({"port": PORT, "metrics_port": PORT + 1}))
    log = folder / "server.log"
    # Others on this network could join otherwise.
    password = {"TAIGA_PASSWORD": secrets.token_hex(16)}
    env, apart = {**env, **password}, {**os.environ, **password}
    release = options.game.parent
    server = programs.start([release / "taiga-server", world / options.save.name, "--ticks"], log, env=apart)
    # It may have to look at the whole world first.
    until(lambda: "Join it at" in log.read_text(), "the server", server, log, seconds=900)
    address = f"127.0.0.1:{PORT}"
    walkers = [*walkers_in(release), address, str(options.players)]
    walkers_log = folder / "walkers.log"
    walkers = programs.start(walkers, walkers_log, env=apart) if options.players else None
    if walkers:
        until(lambda: walkers_log.read_text().count(" is at ") == options.players, "the others", walkers, walkers_log)
    command = [options.game, "bench", "--join", address, "--size", options.size.replace("x", ",")]
    command += ["--seconds", str(options.seconds), "--warm-up", str(options.warm_up), *options.more]
    if options.key:
        command += ["--key", options.key]
    over, counts = threading.Event(), []
    if not options.here:
        threading.Thread(target=watch, args=(folder, over, counts), daemon=True).start()
    try:
        done = subprocess.run(command, env=env, timeout=options.warm_up + options.seconds + 90).returncode == 0
    except subprocess.TimeoutExpired:
        print("it took far too long, so it was stopped")
        done = False
    over.set()
    # Without the last second or two, when it's closing.
    counts = counts[-options.seconds : -2]
    if done and len(counts) > 1:
        (began, first), (ended, last) = counts[0], counts[-1]
        print(f"shown on the screen: {(last - first) / (ended - began):.1f} per second")
    for line in [line for line in log.read_text().splitlines() if line.startswith("Ticks:")][-2:]:
        print(f"on the server: {line}")
    if walkers:
        if walkers.poll() is not None:
            print(f"the others didn't stay: {walkers_log.read_text()}")
            done = False
        programs.stop(walkers)
    programs.stop(server)
    return done


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("save", type=lambda path: Path(path).resolve())
    parser.add_argument("--here", action="store_true", help="on your own screen")
    parser.add_argument("--x11", action="store_true", help="as a program for X11, through Xwayland")
    parser.add_argument("--game", type=Path, action="append", help="with this one; give more to have them take turns")
    parser.add_argument("--key", help="play as whose key is in this file")
    parser.add_argument("--players", type=int, default=2, help="how many others there are")
    parser.add_argument("--size", default="3840x2160")
    parser.add_argument("--seconds", type=int, default=20)
    parser.add_argument("--warm-up", type=int, default=10, help="for how many seconds it isn't counted yet")
    parser.add_argument("--times", type=int, default=1)
    # Older versions of Python would get what follows `--` wrong.
    given = sys.argv[1:]
    end = given.index("--") if "--" in given else len(given)
    options = parser.parse_args(given[:end])
    options.more = given[end + 1 :]
    for option in ("--seconds", "--warm-up", "--size", "--key", "--join"):
        if option in options.more:
            parser.error(f"{option} goes before the --, if anywhere")
    if options.here and options.x11:
        parser.error("--x11 is only for the screen that nobody sees")
    if not options.save.is_file():
        parser.error(f"there's no {options.save}")
    games = [game.resolve() for game in options.game or [RELEASE / "taiga"]]
    # A server only lets in the same version, so each game has its own.
    for game in games:
        for needed in (game, game.parent / "taiga-server", walkers_in(game.parent)[0]):
            if not needed.is_file():
                parser.error(f"there's no {needed}: build all three there")
    # Not in /tmp, which may be memory.
    kept = Path.home() / ".cache"
    kept.mkdir(exist_ok=True)
    programs = Programs()
    for how in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(how, lambda *_: sys.exit("stopped"))
    with tempfile.TemporaryDirectory(prefix="taiga-window-bench-", dir=kept, ignore_cleanup_errors=True) as folder:
        folder = Path(folder)
        try:
            env = dict(os.environ) if options.here else open_desktop(programs, folder, options.size, options.x11)
            done = True
            for turn in range(options.times):
                for game in games:
                    options.game = game
                    print(f"\n== {game}, {turn + 1} of {options.times}", flush=True)
                    done &= play(programs, folder, options, env)
        finally:
            programs.stop_all()
    sys.exit(not done)


if __name__ == "__main__":
    main()
