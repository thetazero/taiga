#!/usr/bin/env python3
"""Tries out a launcher on this computer, with a server of its own in place of GitHub:

    launcher/try.py OLD NEW VERSION DOWNLOAD [--window]

OLD is the program of a launcher that's version 0.0.1. NEW is that of a later VERSION, and DOWNLOAD is what's released of it.
OLD has to get the game and play it, add itself to the applications, and from there update itself to NEW and go on as that,
and still work when the update can't be had or is broken. On a Mac, both are in an app. With --window, NEW also has to open one, which takes a screen."""

import hashlib
import http.server
import io
import json
import os
import shlex
import shutil
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
import zipfile
from pathlib import Path

SYSTEM = {"win32": "windows", "darwin": "mac"}.get(sys.platform, "linux")
GAME = "0.0.1-rc.1"
# Where "Play" is in a window of the size that it opens with.
PLAY = "120,638"
# Opens the list of versions, and in there, the button to add it to the applications or remove it.
PICK, APPLICATION = "330,638", "320,541"

old, new, version, download = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), sys.argv[3], Path(sys.argv[4])
folder = Path(tempfile.mkdtemp(prefix="taiga-launcher-"))
served = {}
asked = []
is_offline = False


class Server(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if is_offline:
            self.close_connection = True
            return
        asked.append(self.path.split("?")[0])
        answer = served.get(asked[-1])
        self.send_response(200 if answer else 404)
        self.send_header("Content-Length", str(len(answer or b"")))
        self.end_headers()
        self.wfile.write(answer or b"")

    def log_message(self, *_):
        pass


server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Server)
threading.Thread(target=server.serve_forever, daemon=True).start()
at = f"http://127.0.0.1:{server.server_port}"


def release(tag, name, content):
    served[f"/{name}"] = content
    digest = "sha256:" + hashlib.sha256(content).hexdigest()
    asset = {"name": name, "size": len(content), "digest": digest, "browser_download_url": f"{at}/{name}"}
    notes = "- It's cold\n\n<!-- launcher -->"
    return {"tag_name": tag, "published_at": "2027-01-01T00:00:00Z", "body": notes, "assets": [asset]}


def game():
    """Something that only ends well, packed like the game."""
    top = f"taiga-{GAME}-{SYSTEM}/taiga"
    packed = io.BytesIO()
    if SYSTEM == "windows":
        with zipfile.ZipFile(packed, "w") as archive:
            archive.write(Path(os.environ["SystemRoot"], "System32", "whoami.exe"), top + ".exe")
        return release(f"v{GAME}", f"taiga-{GAME}-windows.zip", packed.getvalue())
    script = b'#!/bin/sh\necho played > "$HOME/played"\n'
    if SYSTEM == "mac":
        with zipfile.ZipFile(packed, "w") as archive:
            entry = zipfile.ZipInfo(top)
            entry.create_system, entry.external_attr = 3, 0o100755 << 16
            archive.writestr(entry, script)
        return release(f"v{GAME}", f"taiga-{GAME}-mac.zip", packed.getvalue())
    with tarfile.open(fileobj=packed, mode="w:gz") as archive:
        entry = tarfile.TarInfo(top)
        entry.size, entry.mode = len(script), 0o755
        archive.addfile(entry, io.BytesIO(script))
    return release(f"v{GAME}", f"taiga-{GAME}-linux.tar.gz", packed.getvalue())


env = {**os.environ, "TAIGA_RELEASES": f"{at}/releases", "HOME": str(folder), "APPDATA": str(folder)}
env["XDG_DATA_HOME"] = str(folder / "data")
place = {"windows": "taiga", "mac": "Library/Application Support/taiga", "linux": "data/taiga"}[SYSTEM]
store = folder / place / "launcher"
launched = store / "launchers" / version


def run(program, *options):
    picture = folder / "picture.png"
    picture.unlink(missing_ok=True)
    subprocess.run([program, "--screenshot", picture, *options], env=env, check=True, timeout=90)
    # An update may still be drawing it, as whoever started it only waits until it works.
    for _ in range(600):
        if picture.exists() and picture.stat().st_size > 0:
            break
        time.sleep(0.05)
    assert picture.exists(), "it drew nothing"


def added():
    """The program that's started from the applications. None if it isn't there."""
    if SYSTEM == "mac":
        program = folder / "Applications/Taiga.app/Contents/MacOS/taiga-launcher"
        return program if program.exists() else None
    if SYSTEM == "windows":
        entry = folder / "Microsoft/Windows/Start Menu/Programs/Taiga.lnk"
        if not entry.exists():
            return None
        # Windows itself has to understand it.
        ask = "(New-Object -ComObject WScript.Shell).CreateShortcut($env:ENTRY).TargetPath"
        told = subprocess.run(["powershell", "-NoProfile", "-Command", ask], env={**os.environ, "ENTRY": str(entry)},
                              check=True, capture_output=True, text=True, timeout=90).stdout
        return Path(told.strip())
    entry = folder / "data/applications/taiga-launcher.desktop"
    if not entry.exists():
        return None
    lines = dict(line.split("=", 1) for line in entry.read_text().splitlines() if "=" in line)
    assert Path(lines["Icon"]).is_file(), "it has no icon"
    return Path(*shlex.split(lines["Exec"]))


def program_in(place):
    name = {"windows": "taiga-launcher.exe", "mac": "Taiga Launcher.app/Contents/MacOS/taiga-launcher"}
    return place / name.get(SYSTEM, "taiga-launcher")


try:
    served["/releases"] = json.dumps([game()]).encode()
    (store).mkdir(parents=True)
    (store / "settings.json").write_text('{"candidates": true}')
    # The window closes once the game has started, so there may be no picture.
    if SYSTEM == "windows":
        # As if a browser had downloaded it.
        Path(f"{old}:Zone.Identifier").write_text("[ZoneTransfer]\nZoneId=3\n")
    options = [old, "--screenshot", folder / "played.png", "--click", PLAY]
    subprocess.run(options, env=env, check=True, timeout=90)
    assert (store / "games" / GAME).is_dir(), "it didn't install the game"
    if SYSTEM != "windows":
        assert (folder / "played").exists(), "it didn't start the game"
    print("It gets the game and starts it")

    application = added()
    assert application, "it didn't add itself to the applications"
    assert application.read_bytes() == old.read_bytes(), "another program was added"
    if SYSTEM == "mac":
        app = folder / "Applications/Taiga.app"
        told = subprocess.run(["xattr", "-r", app], check=True, capture_output=True, text=True).stdout
        assert "com.apple.quarantine" not in told, "it would have to be allowed again"
        subprocess.run(["codesign", "--verify", "--deep", "--strict", app], check=True)
    if SYSTEM == "windows":
        assert not Path(f"{application}:Zone.Identifier").exists(), "Windows would warn of it again"
    # From there, as the one that was downloaded may be deleted.
    button = ["--click", PICK, "--click", APPLICATION]
    run(application, *button)
    assert not added(), "the button didn't remove it from the applications"
    run(old)
    assert not added(), "it added itself to the applications again"
    run(old, *button)
    assert added(), "the button didn't add it to the applications"
    # Also while it's what is running.
    run(application, *button, "--click", APPLICATION)
    assert added(), "it can't add itself again after it was removed"
    old = application
    print("It adds itself to the applications once, and then only the button does")

    served["/releases"] = json.dumps([game(), release(f"launcher-v{version}", download.name, download.read_bytes())]).encode()
    update = served.pop(f"/{download.name}")
    (folder / "played").unlink(missing_ok=True)
    subprocess.run(options, env=env, check=True, timeout=90)
    assert f"/{download.name}" in asked, "it didn't try to update itself"
    assert not launched.exists(), "it has an update that it can't have"
    if SYSTEM != "windows":
        assert (folder / "played").exists(), "it can't be played when there's no getting the update"
    print("It can be played when an update can't be had")

    served[f"/{download.name}"] = update
    asked.clear()
    run(old)
    assert program_in(launched).is_file(), "it didn't update itself"
    # The old one, and then the new one.
    assert asked.count("/releases") == 2, "it didn't go on as the update"
    if SYSTEM == "mac":
        for path in [store / "games", launched]:
            told = subprocess.run(["xattr", "-r", path], check=True, capture_output=True, text=True).stdout
            assert "com.apple.quarantine" not in told, f"a Mac wouldn't trust {path}"
        subprocess.run(["codesign", "--verify", "--deep", "--strict", launched / "Taiga Launcher.app"], check=True)
    # Without GitHub, too, and on a big screen.
    is_offline = True
    run(old, "--size", "3840,2160")
    assert not (launched / "broken").exists(), "the update doesn't work"
    print("It updates itself")

    # GitHub still has it, but it isn't tried a second time.
    is_offline = False
    tries = folder / "tries"
    broken = b"nonsense" if SYSTEM == "windows" else f"#!/bin/sh\necho >> '{tries}'\nexit 1\n".encode()
    # It may still be closing.
    for _ in range(200):
        try:
            program_in(launched).write_bytes(broken)
            break
        except OSError:
            time.sleep(0.05)
    run(old)
    assert (launched / "broken").exists(), "it didn't see that the update is broken"
    if SYSTEM != "windows":
        assert tries.read_text() == "\n", "it tried the broken update again"
    print("It goes back when an update is broken")

    if "--window" in sys.argv:
        up = folder / "up"
        window = subprocess.Popen([new], env={**env, "TAIGA_LAUNCHER_UP": str(up)})
        started = time.monotonic()
        while not up.exists():
            assert window.poll() is None, "the window closed"
            assert time.monotonic() - started < 60, "the window doesn't open"
            time.sleep(0.05)
        print(f"It opens a window, {time.monotonic() - started:.1f} s after it was started")
        window.kill()
        window.wait()
finally:
    shutil.rmtree(folder, ignore_errors=True)
