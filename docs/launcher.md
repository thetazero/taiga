# The launcher

It gets the game, keeps several versions of it, and starts the one that's picked. It does little on purpose: servers and worlds are the game's. How to release it: [`releasing.md`](releasing.md).

- **Its own updates:** it shows that it's getting a newer one, then starts that and closes. Nothing can be played until then, unless the update can't be had or doesn't work. Play never waits to hear whether there's a newer one, and a game that's already on its way isn't held up: then the newer one is for the next time. The launcher that someone downloaded is never changed: it starts the newest there is, and waits until that works. If it doesn't, the one before is started, and the broken one isn't tried again. This has to go on working with every launcher that's out: the rules are at the top of `launcher/src/start.rs`.
- **Versions of the game:** those whose release has the launcher's mark in its notes, which the release workflow puts there.
- **Checks:** a download is only unpacked if it has the size and the SHA-256 that GitHub tells for it.
- **Macs:** only what a browser downloads has to be allowed by hand, so only the launcher, once.
- **Applications:** the first run adds a copy of it to the computer's applications, without asking: the Start menu on Windows, and `Applications` in the user's own folder on a Mac. From then on, only the button under the list of versions adds or removes it. See `launcher/src/applications.rs`.
- **Its window** has no border: it draws its own buttons to hide, maximize and close it, and is moved by the picture and resized by its edges. A Mac puts its own buttons on it.
- **Its files:** in `launcher` in the game's folder. See the top of `launcher/src/store.rs`.

## Try it out

`cargo run -p taiga-launcher`. One that isn't built as a release never updates itself. `--screenshot out.png` draws it without a window, `--click X,Y` clicks somewhere first, and `--after SECONDS` is how long the pictures have been changing. `--updating 0.4` draws it while it's getting a newer one.

`TAIGA_RELEASES` is another place to get the list of releases from, in the way that GitHub gives it. `launcher/try.py` uses that to try out installing, updating and a broken update. CI does so on Windows, Mac and Linux for each PR that changes the launcher.
