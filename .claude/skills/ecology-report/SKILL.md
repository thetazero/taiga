---
name: ecology-report
description: How to try out changes to the ecology with quick runs, and make the report that a major one needs, with animal counts and plots, before and after. Use when a PR changes what animals eat, need, weigh or die of, how they have young or move, or how their food grows or goes, near players or far away.
---

# Ecology report

Work with quick, cheap runs: about 3 years shows nearly every bug. A 40-year run is the last thing you do, once, when you feel good about a major change. Use your judgment on what a change needs.

The user wants a proper report in every PR with a major change to the ecology, with animal counts and plots. #921 is the first one.

## Run both worlds

Only run what the change is about. If it only changes animals near players, don't run the world far away, before or after: go straight to the run near players below.

Before is the commit your branch started from, in a worktree of its own. After is your branch. Use the same seed and years for both, and build both: an old binary writes tables that the plots can't read.

    taiga regions FOLDER SEED YEARS         # 3 years, unless you say how many
    tools/plot-regions.py FOLDER            # draws into FOLDER

- After a few years many kinds are still going up or down from the start of the world, before and after alike. So compare the two on the same day.
- Ice dragons are in the tables too, and in `dragons.csv` with what became of them. There are only a few dozen, so a few more or fewer is chance.
- Run it in the background, one world at a time, with nothing else heavy running.
- `FOLDER` goes under `~/.cache`, not `/tmp`, which is small. Don't commit the tables.
- Add `trials` after the years if the change is about hunting, fishing or herds.
- Add `OUT_FOLDER ROW` to the plot command to draw why numbers change in only one band: 0 is where players start, 20 the warm south, 70 the cold north.

This only covers animals far away, as numbers. If the change touches real ones near players, run this before and after. It's far slower, so run days, not years:

    DAYS=3 cargo test --release report_loaded_land -- --ignored --nocapture

Its options are in its comment in `sim/src/populations.rs`.

## Look at the plots

Look at every image yourself before it goes in the PR. Is a kind dying out, booming, or still going up or down in the last year? Say so. A crash isn't a reason to add a limit on numbers: the user wants to see it.

## Put it in the PR's description

If the tables of the runs far away are the same before and after, say so in one sentence, with the seed, the years and both commits. Leave out 2 to 5, and commit no images for them. Likewise, only show what changed near players. If you only ran near players, say that the change is local, and leave out 2 to 5 too.

1. In a sentence or two, what changed for the animals, and whether any kind dies out.
2. A table of all kinds at the end: before, after, and the change in percent. Give the seed, the years and both commits. The counts are in `populations.csv`: compare the same day of the year.
3. `populations.png`, before and after.
4. `changes.png`, before and after: how many more there were by enough food, and how many starved, were eaten or froze.
5. What else shows the change: `dragons.png` for ice dragons, `eaten.png` for food, `places.png` or `year.gif` for where they live, `herds.png` for herds.
6. If you ran it, the same table for animals near players, with a plot of their counts over the days.
7. What you didn't run.

Commit the images under `docs/screenshots/`, and embed them with raw GitHub URLs pinned to the commit.
