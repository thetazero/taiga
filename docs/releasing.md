# Releasing

## The game

On GitHub, Actions → Release → Run workflow, and type in a new version, like `0.8.0`, or `0.8.0-rc.1` for a release candidate. It builds and publishes the game, and the server and the site as containers. Nothing is published until Windows, Linux and Mac are all built. If GitHub has no Mac free, that's tried again for a few hours.

Once all of it is done, containers too, have thetazero/box look for new versions. It opens a pull request there, and merging that puts the version live. Box also looks by itself, but GitHub often leaves out its hourly runs, so whoever makes the release does this too, from a computer where `gh` is logged in:

```
gh run watch <the release's run> --exit-status && gh workflow run versions.yml -R thetazero/box
```

A release that's about something has a `name`, like `Ecology`, and pictures. Whoever makes the release suggests them, and the first sentences, and the owner approves them. A fix or a small release has none of that, and the launcher goes on showing those before it: 0.8.1 is still "Ecology".

What's new goes in `news`, in Markdown:

```
![Northern lights over the house](site/pictures/lights.webp)
![Fishing through the ice](site/pictures/ice.webp)

The sky is worth going out for now.

- Water around blocks freezes too

![Ice around a pier](docs/screenshots/bank.png)
```

- **The pictures at the very start** fill the launcher's window, one after another. Two to four are best, and more than four are left for the patch notes. The first is what most people see, and what's in the list of versions. They're in-game shots of what's new, best 2560 × 1440, with nothing important at the bottom left: the name and the buttons are there.
- **The first paragraph** is shown under the name. Keep it to a sentence or two.
- **The rest** is the patch notes, on a page of their own. They can have more pictures.

A picture can be any that's in the repo. Of a GIF, the launcher only shows the first frame. They can still be added on the release's page later, also by pasting them.

## The launcher

Actions → Launcher → Run workflow, with a new version, like `1.0.0`. Everyone's launcher gets it by itself the next time they open it, and goes on as the new one (1.1.0 and older only use it the time after that). How it works: [`launcher.md`](launcher.md).

The website offers the newest launcher that there is when the site is built, which each release of the game does.
