#!/usr/bin/env python3
"""How many lines of Rust there were after each commit on main: a chart, as a page to open in a browser.

    tools/lines.py              # writes target/lines.html, and prints its link
    tools/lines.py --rev main   # rather than origin/main
    tools/lines.py --json       # only the numbers
    tools/lines.py --self-test

Each line that isn't blank is one of these, in every `.rs` file in git:

- test: in a directory called `tests`, or in what's under `#[cfg(test)]`, comments too
- comment: nothing else is on it
- code: any other
"""

import argparse
import concurrent.futures as cf
import datetime as dt
import hashlib
import html
import json
import os
import re
import subprocess
import sys
import threading
import time
from zoneinfo import ZoneInfo

TEST_ATTR = re.compile(r"^#\[cfg\((?:all\(|any\()?\s*test\s*[,)]")

# A line with none of these has no block comment and no literal, which is most lines, and much faster to count.
PLAIN_LINE = re.compile(r"""/\*|["']""")


RAW_OPEN = re.compile(r'b?r(#*)"')
IDENT = re.compile(r"\w")


def strip_line(line, state):
    """(what is left of the line once comments are taken out, new state).

    `state` is `(block, string)`: how deep the nested `/* */` comments are, and
    whether a string literal is open — `None`, `-1` for a plain one, or the
    hash count of a raw one (`r#"…"#`). Both carry across lines.

    A literal's contents are dropped but leave a `"` behind, so a line that is
    nothing but a string is still a line of code."""
    block, string = state
    out = []
    i, n = 0, len(line)
    if string is not None:
        out.append('"')
    while i < n:
        if string is not None:
            if string < 0:
                if line[i] == "\\":
                    i += 2
                    continue
                if line[i] == '"':
                    string = None
                i += 1
            else:
                close = '"' + "#" * string
                j = line.find(close, i)
                i, string = (n, string) if j < 0 else (j + len(close), None)
            continue
        if block:
            if line.startswith("/*", i):
                block += 1
                i += 2
            elif line.startswith("*/", i):
                block -= 1
                i += 2
            else:
                i += 1
            continue
        if line.startswith("//", i):
            break
        if line.startswith("/*", i):
            block += 1
            i += 2
            continue
        raw = RAW_OPEN.match(line, i) if line[i] in "br" and not (i and IDENT.match(line[i - 1])) else None
        if raw:
            out.append('"')
            string = len(raw.group(1))
            i = raw.end()
        elif line[i] == '"':
            out.append('"')
            string = -1
            i += 1
        elif line[i] == "'" and (line.startswith("'\\", i) or (i + 2 < n and line[i + 2] == "'")):
            # A char literal. A lone `'` is a lifetime and is just a character.
            out.append("'")
            j = line.find("'", i + 2)
            i = n if j < 0 else j + 1
        else:
            out.append(line[i])
            i += 1
    return "".join(out), (block, string)


def count_source(text):
    """(test, comment, code) for one file's text, by the rules above."""
    test = comment = code = 0
    state = (0, None)  # (nested /* */ depth, open string literal)
    mode, depth = "plain", 0  # plain | await (attribute seen) | inside
    for raw in text.splitlines():
        stripped = raw.strip()
        if not stripped:
            continue
        # Three shortcuts that reach the same answer as the scan below.
        if state == (0, None) and mode != "await":
            if stripped.startswith("//"):
                # A line comment swallows the rest of the line, whatever is in
                # it, so no state can change here.
                if mode == "inside":
                    test += 1
                else:
                    comment += 1
                continue
            if not PLAIN_LINE.search(raw):
                if mode == "plain":
                    if not TEST_ATTR.match(stripped):
                        code += 1
                        continue
                else:
                    body = raw.split("//", 1)[0]
                    closes = body.count("}")
                    if depth > closes:
                        # The item cannot close on this line, so only the net
                        # brace count matters and the order does not.
                        depth += body.count("{") - closes
                        test += 1
                        continue
        src, state = strip_line(raw, state)
        was_test = mode != "plain"
        if mode == "plain" and TEST_ATTR.match(src.strip()):
            mode, was_test = "await", True
        for ch in src:
            if mode == "await":
                if ch == "{":
                    mode, depth = "inside", 1
                elif ch == ";":  # `#[cfg(test)] mod tests;` — one line, no block
                    mode = "plain"
            elif mode == "inside":
                if ch == "{":
                    depth += 1
                elif ch == "}":
                    depth -= 1
                    if depth == 0:
                        mode = "plain"
        if was_test:
            test += 1
        elif not src.strip():
            comment += 1
        else:
            code += 1
    return test, comment, code


def is_test_path(path):
    return any(part == "tests" for part in path.split("/")[:-1])


def git_lines(args, root="."):
    out = subprocess.run(["git", *args], cwd=root, check=True, capture_output=True, text=True).stdout
    return out.splitlines()


PACIFIC = ZoneInfo("America/Los_Angeles")


def day(when):
    """The Pacific calendar day a timestamp fell on, from an ISO-8601 string or
    an aware datetime: git writes `%cI` in the committer's own offset."""
    if isinstance(when, str):
        when = dt.datetime.fromisoformat(when.replace("Z", "+00:00"))
    return when.astimezone(PACIFIC).date()


def is_counted(path, mode):
    """Only a file's own bytes count: a `.rs` blob, not a
    submodule and not the side of a change where the file is absent."""
    return mode not in ("000000", "160000") and path.endswith(".rs")


def history(rev, root):
    """[(sha, day, [(path, old blob or None, new blob or None), …])] for every
    commit on `rev`'s first-parent chain, oldest first, each with its diff
    against its first parent (the root's against nothing). One `git log`
    replaces a `git ls-tree` per commit: a commit's totals are its parent's
    plus what it changed."""
    lines = git_lines(["log", "--first-parent", "--reverse", "--raw", "--no-renames", "--no-abbrev",
                       "--root", "--diff-merges=first-parent", "--format=@%H\t%cI", rev], root)
    commits = []
    for line in lines:
        if line.startswith("@"):
            sha, _, when = line[1:].partition("\t")
            commits.append((sha, day(when).isoformat(), []))
        elif line.startswith(":"):
            meta, _, path = line.partition("\t")
            old_mode, new_mode, old, new = meta[1:].split()[:4]
            old = old if is_counted(path, old_mode) else None
            new = new if is_counted(path, new_mode) else None
            if old or new:
                commits[-1][2].append((path, old, new))
    return commits


def blob_counts(shas, root):
    """{blob → (test, comment, code)} read straight out of git's objects, one
    `cat-file --batch` for all of them. A file that did not change between two
    commits is the same object, so each one is counted once."""
    shas = list(shas)
    proc = subprocess.Popen(["git", "cat-file", "--batch"], cwd=root, stdin=subprocess.PIPE, stdout=subprocess.PIPE)

    def feed():
        proc.stdin.write(("\n".join(shas) + "\n").encode())
        proc.stdin.close()

    # A writer thread: the request list is far bigger than a pipe buffer, so
    # writing it all before reading would deadlock.
    threading.Thread(target=feed, daemon=True).start()
    counts = {}
    for sha in shas:
        header = proc.stdout.readline().split()
        size = int(header[2])
        body = proc.stdout.read(size)
        proc.stdout.read(1)  # the newline git writes after the object
        counts[sha] = count_source(body.decode("utf-8", "replace"))
    proc.stdout.close()
    proc.wait()
    return counts


def count_blobs(shas, root):
    """`blob_counts` split across processes when there is enough to split."""
    shas = sorted(shas)
    workers = min(8, os.cpu_count() or 1)
    if len(shas) < 400 or workers == 1:
        return blob_counts(shas, root)
    chunks = [shas[i::workers] for i in range(workers)]
    counts = {}
    with cf.ProcessPoolExecutor(max_workers=workers) as pool:
        for part in pool.map(blob_counts, chunks, [root] * workers):
            counts.update(part)
    return counts


def cache_file(name, key):
    """Where a cache of `name` lives: outside the repo, shared by every
    worktree, and safe to delete, since the next run makes it again. `key` is
    everything its entries were made by, hashed into the file name, so a change
    to it starts a new file rather than trusting the old one."""
    base = os.environ.get("XDG_CACHE_HOME") or os.path.join(os.path.expanduser("~"), ".cache")
    return os.path.join(base, "taiga", f"{name}-{hashlib.sha256(key).hexdigest()[:16]}.json")


def read_cache(path):
    try:
        with open(path) as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def write_cache(path, value):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    tmp = f"{path}.{os.getpid()}.tmp"
    with open(tmp, "w") as f:
        json.dump(value, f, separators=(",", ":"))
    os.replace(tmp, path)


def loc_history(rev, root="."):
    """One row per commit: {n, sha, day, test, comment, code}."""
    start = time.monotonic()
    commits = history(rev, root)
    blobs = {b for _, _, changes in commits for _, _, b in changes if b}
    # A blob's bytes never change, so its counts change only when this file does.
    with open(__file__, "rb") as f:
        cached = cache_file("lines", f.read())
    counts = {sha: tuple(v) for sha, v in read_cache(cached).items()}
    missing = blobs - counts.keys()
    if missing:
        counts.update(count_blobs(missing, root))
        write_cache(cached, counts)
    rows = []
    test = comment = code = 0
    for i, (sha, when, changes) in enumerate(commits, 1):
        for path, old, new in changes:
            for blob, sign in ((old, -1), (new, 1)):
                if not blob:
                    continue
                t, m, c = counts[blob]
                if is_test_path(path):
                    # Every line of a file under `tests/` is a test line, comments
                    # in it included — see the class definitions above.
                    test += sign * (t + m + c)
                else:
                    test, comment, code = test + sign * t, comment + sign * m, code + sign * c
        rows.append({"n": i, "sha": sha[:8], "day": when, "test": test, "comment": comment, "code": code})
    return {
        "rev": rev,
        "rows": rows,
        "blobs": len(blobs),
        "seconds": round(time.monotonic() - start, 2),
    }


SELF_TEST_SRC = '''\
//! A module.

/// Doc comment.
pub fn f(x: i32) -> i32 {
    let s = "a { brace } in a string";  // trailing comment
    /* a block
       comment */
    assert!(
        x > 0,
        "a line that is only a string is a line of code"
    );
    let page = r#"<style>/* css, not Rust */</style>
// not a Rust comment either
"#;
    x + s.len() as i32 + page.len() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested() {
        // a comment inside a test
        if true { let _ = '}'; }
    }
}

pub const AFTER: u8 = 1;
'''


def self_test():
    cases = [
        (SELF_TEST_SRC, (9, 4, 12)),
        ('let s = "a string continued \\\n     // over two lines";\n', (0, 0, 2)),
        ("#[cfg(test)]\nmod tests;\npub fn g() {}\n", (2, 0, 1)),
        ("#[cfg(all(test, not(target_arch = \"wasm32\")))]\nmod t {\n}\nfn h() {}\n", (3, 0, 1)),
        ("/* nested /* still */ open */ code();\n", (0, 0, 1)),
    ]
    for src, want in cases:
        got = count_source(src)
        if got != want:
            print(f"self-test FAILED: {got} != {want} for\n{src}", file=sys.stderr)
            return False
    # The day boundary is Pacific's in either half of the year, so a UTC
    # small-hours timestamp — and today, the datetime `main` passes — is the day before.
    for when, want in (("2026-09-20T00:30:00Z", "2026-09-19"), ("2026-01-05T07:30:00Z", "2026-01-04"),
                       ("2026-09-20T07:30:00Z", "2026-09-20"), (dt.datetime(2026, 9, 20, 3, tzinfo=dt.timezone.utc), "2026-09-19")):
        if day(when).isoformat() != want:
            print(f"self-test FAILED: {when} is {day(when)} Pacific, not {want}", file=sys.stderr)
            return False
    if not is_test_path("sim/tests/core/state_hash.rs") or is_test_path("sim/src/tests.rs"):
        print("self-test FAILED: tests/ directory rule", file=sys.stderr)
        return False
    print(f"lines: self-test ok ({len(cases)} snippets, 4 Pacific days).")
    return True


PAGE = """<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>taiga: lines of code</title>
<style>
:root {
  --surface: #ffffff; --surface-1: #f4f4f1; --text: #1a1a19; --text-2: #5c5b55; --muted: #8a897f;
  --grid: #e3e2dc;
  /* Told apart by the colour-blind too, on both backgrounds. */
  --code: #2f6fd0; --test: #c06a1f; --comment: #8a5cd0;
}
@media (prefers-color-scheme: dark) {
  :root { --surface: #1a1a19; --surface-1: #242422; --text: #ffffff; --text-2: #c3c2b7; --muted: #8a897f;
          --grid: #35342f;
          --code: #5a8ee0; --test: #cc8030; --comment: #9a72dd; }
}
* { box-sizing: border-box; }
body { margin: 0; padding: 24px 16px 48px; background: var(--surface); color: var(--text);
       font: 14px/1.45 system-ui, -apple-system, "Segoe UI", sans-serif; }
main { max-width: 960px; margin: 0 auto; }
h1 { font-size: 20px; font-weight: 600; margin: 0 0 4px; }
.sub { color: var(--text-2); margin: 0 0 24px; }
section { margin: 0 0 40px; }
.stats { color: var(--text-2); margin: 0 0 8px; display: flex; gap: 16px; flex-wrap: wrap; }
.stats b { color: var(--text); font-weight: 600; }
.chart { position: relative; }
svg { width: 100%; height: auto; display: block; overflow: visible; }
.grid line { stroke: var(--grid); stroke-width: 1; }
.axis text { fill: var(--muted); font-size: 11px; }
.dl { font-size: 11px; fill: var(--text-2); }
.hair { stroke: var(--muted); stroke-width: 1; stroke-dasharray: 3 3; display: none; }
.tip { position: absolute; pointer-events: none; display: none; background: var(--surface-1);
       border: 1px solid var(--grid); border-radius: 6px; padding: 6px 10px; font-size: 12px; min-width: 120px; }
.tip .d { color: var(--text-2); margin-bottom: 2px; }
.tip .r { display: flex; align-items: center; gap: 6px; }
.tip .k { width: 10px; height: 10px; border-radius: 2px; }
.tip .k.code { background: var(--code); } .tip .k.test { background: var(--test); }
.tip .k.comment { background: var(--comment); }
.seg.code { fill: var(--code); } .seg.test { fill: var(--test); } .seg.comment { fill: var(--comment); }
.hi { fill: var(--text); fill-opacity: 0.16; display: none; }
.cap { fill: var(--muted); font-size: 11px; }
.tip .v { font-weight: 600; min-width: 2ch; }
.tip .n { color: var(--text-2); }
.legend { display: flex; gap: 16px; margin: 4px 0 0; color: var(--text-2); font-size: 12px; }
.legend span { display: inline-flex; align-items: center; gap: 6px; }
.legend i { width: 12px; height: 12px; border-radius: 2px; display: inline-block; }
.legend i.code { background: var(--code); } .legend i.test { background: var(--test); }
.legend i.comment { background: var(--comment); }
details { margin-top: 8px; color: var(--text-2); font-size: 12px; }
summary { cursor: pointer; }
table { border-collapse: collapse; margin-top: 6px; }
td, th { padding: 2px 12px 2px 0; text-align: right; font-variant-numeric: tabular-nums; }
th { color: var(--muted); font-weight: 500; }
td:first-child, th:first-child { text-align: left; }
</style>
</head>
<body>
<main>
<h1>taiga: lines of code</h1>
<p class="sub">Non-blank lines of Rust after each commit on main. Days are Pacific. Made on __GENERATED__ by <code>tools/lines.py</code>.</p>
<div id="loc"></div>
</main>
<script>
const LOC = __LOC__;
const W = 960, H = 300;
const svgNS = "http://www.w3.org/2000/svg";
function el(tag, attrs, parent) {
  const e = document.createElementNS(svgNS, tag);
  for (const [k, v] of Object.entries(attrs || {})) e.setAttribute(k, v);
  if (parent) parent.appendChild(e);
  return e;
}
function h(tag, cls, parent, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  if (parent) parent.appendChild(e);
  return e;
}
const LOC_KEYS = ["code", "test", "comment"];
const LOC_NAME = {code: "code", test: "tests", comment: "comments"};
const LM = {l: 60, r: 84, t: 12, b: 34};  // l leaves room for "250k" *and* the axis caption
function kfmt(v) {
  if (v < 1000) return String(v);
  const k = v / 1000;
  return (k >= 10 || Number.isInteger(k) ? Math.round(k) : k.toFixed(1)) + "k";
}
function niceStep(max, want) {
  const raw = max / want, p = Math.pow(10, Math.floor(Math.log10(raw)));
  for (const m of [1, 2, 2.5, 5]) if (raw <= m * p) return m * p;
  return 10 * p;
}
function locChart(loc) {
  const rows = loc.rows, n = rows.length;
  if (!n) return;
  const last = rows[n - 1], total = r => r.code + r.test + r.comment;
  const sec = h("section", null, document.getElementById("loc"));
  const stats = h("div", "stats", sec);
  for (const [label, val] of [["code", last.code], ["tests", last.test], ["comments", last.comment],
                              ["lines", total(last)], ["commits", n]]) {
    const s = h("span", null, stats); h("b", null, s, val.toLocaleString());
    s.appendChild(document.createTextNode(" " + label));
  }
  const wrap = h("div", "chart", sec);
  const svg = el("svg", {viewBox: `0 0 ${W} ${H}`, role: "img",
    "aria-label": "lines of Rust per commit, code tests and comments stacked"}, wrap);
  const maxY = Math.max(1, ...rows.map(total));
  const bw = (W - LM.l - LM.r) / n;
  const x = i => LM.l + i * bw;
  const y = v => LM.t + (H - LM.t - LM.b) * (1 - v / maxY);
  const grid = el("g", {class: "grid"}, svg), axis = el("g", {class: "axis"}, svg);
  const step = niceStep(maxY, 6);
  for (let v = 0; v <= maxY; v += step) {
    el("line", {x1: LM.l, x2: W - LM.r, y1: y(v), y2: y(v)}, grid);
    const t = el("text", {x: LM.l - 6, y: y(v) + 4, "text-anchor": "end"}, axis);
    t.textContent = kfmt(Math.round(v));
  }
  const every = Math.max(1, Math.ceil(n / 8));
  rows.forEach((r, i) => {
    if (i % every === 0 || i === n - 1) {
      const t = el("text", {x: x(i) + bw / 2, y: H - 18,
        "text-anchor": i === n - 1 ? "end" : i === 0 ? "start" : "middle"}, axis);
      t.textContent = r.n;
    }
  });
  const cap = el("text", {class: "cap", x: (LM.l + W - LM.r) / 2, y: H - 4, "text-anchor": "middle"}, svg);
  cap.textContent = "commit # on main (" + rows[0].day + " → " + last.day + ")";
  const ycap = el("text", {class: "cap", x: 12, y: (LM.t + H - LM.b) / 2, "text-anchor": "middle",
    transform: `rotate(-90 12 ${(LM.t + H - LM.b) / 2})`}, svg);
  ycap.textContent = "lines of Rust";
  // One path for each kind, not an element for each bar, which would scroll badly.
  const bars = el("g", null, svg);
  for (const k of LOC_KEYS) {
    let d = "";
    rows.forEach((r, i) => {
      let base = 0;
      for (const j of LOC_KEYS) { if (j === k) break; base += r[j]; }
      const y0 = y(base + r[k]), y1 = y(base);
      const w = bw > 3 ? bw - 1 : bw;
      d += `M${x(i).toFixed(2)} ${y0.toFixed(2)}h${w.toFixed(2)}V${y1.toFixed(2)}h${(-w).toFixed(2)}Z`;
    });
    el("path", {class: "seg " + k, d}, bars);
    let base = 0;
    for (const j of LOC_KEYS) { if (j === k) break; base += last[j]; }
    const t = el("text", {class: "dl", x: W - LM.r + 6, y: (y(base) + y(base + last[k])) / 2 + 4}, svg);
    t.textContent = kfmt(last[k]) + " " + LOC_NAME[k];
  }
  const hi = el("rect", {class: "hi", y: LM.t, height: H - LM.t - LM.b, width: Math.max(bw, 2)}, svg);
  const hair = el("line", {class: "hair", y1: LM.t, y2: H - LM.b}, svg);
  const tip = h("div", "tip", wrap);
  const tipHead = h("div", "d", tip);
  const tipRows = {};
  for (const k of LOC_KEYS.slice().reverse()) {
    const r = h("div", "r", tip); h("span", "k " + k, r);
    tipRows[k] = h("span", "v", r, ""); h("span", "n", r, LOC_NAME[k]);
  }
  const totalRow = h("div", "r", tip); h("span", "k", totalRow);
  const tipTotal = h("span", "v", totalRow, ""); h("span", "n", totalRow, "lines");
  function show(i) {
    const r = rows[i];
    hi.setAttribute("x", x(i)); hi.style.display = "block";
    hair.setAttribute("x1", x(i) + bw / 2); hair.setAttribute("x2", x(i) + bw / 2); hair.style.display = "block";
    for (const k of LOC_KEYS) tipRows[k].textContent = r[k].toLocaleString();
    tipTotal.textContent = total(r).toLocaleString();
    tipHead.textContent = "#" + r.n + " · " + r.sha + " · " + r.day;
    tip.style.display = "block";
    const box = svg.getBoundingClientRect(), px = x(i) / W * box.width;
    tip.style.left = (px > box.width / 2 ? px - tip.offsetWidth - 12 : px + 12) + "px";
    tip.style.top = "8px";
  }
  function hide() { hi.style.display = "none"; hair.style.display = "none"; tip.style.display = "none"; }
  svg.addEventListener("pointermove", ev => {
    const box = svg.getBoundingClientRect();
    const px = (ev.clientX - box.left) / box.width * W;
    show(Math.max(0, Math.min(n - 1, Math.floor((px - LM.l) / bw))));
  });
  svg.addEventListener("pointerleave", hide);
  svg.tabIndex = 0;
  let focusI = n - 1;
  svg.addEventListener("focus", () => show(focusI));
  svg.addEventListener("blur", hide);
  svg.addEventListener("keydown", ev => {
    if (ev.key === "ArrowLeft") { focusI = Math.max(0, focusI - 1); show(focusI); ev.preventDefault(); }
    if (ev.key === "ArrowRight") { focusI = Math.min(n - 1, focusI + 1); show(focusI); ev.preventDefault(); }
  });
  const legend = h("div", "legend", sec);
  for (const k of LOC_KEYS) {
    const s = h("span", null, legend); h("i", k, s);
    s.appendChild(document.createTextNode(LOC_NAME[k]));
  }
  h("span", null, legend, "stacked: the top edge is every non-blank line of Rust");
  const det = h("details", null, sec); h("summary", null, det, "Table");
  const table = h("table", null, det);
  const cols = ["n", "sha", "day", "code", "test", "comment"];
  const tr = h("tr", null, h("thead", null, table));
  for (const c of [...cols, "total"]) h("th", null, tr, c === "n" ? "commit" : c);
  const tb = h("tbody", null, table);
  for (const r of rows) {
    const row = h("tr", null, tb);
    for (const c of cols) h("td", null, row, String(r[c]));
    h("td", null, row, String(total(r)));
  }
}
locChart(LOC);
</script>
</body>
</html>
"""


def js(value):
    """JSON for a <script>, which a `</` in it would end."""
    return json.dumps(value).replace("</", "<\\/")


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--rev", default="origin/main")
    ap.add_argument("--out", default="target/lines.html")
    ap.add_argument("--json", action="store_true", help="only print the numbers")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()
    if args.self_test:
        sys.exit(0 if self_test() else 1)
    lines = loc_history(args.rev)
    if args.json:
        print(json.dumps(lines, indent=1))
        return
    os.makedirs(os.path.dirname(args.out) or ".", exist_ok=True)
    today = day(dt.datetime.now(dt.timezone.utc)).isoformat()
    with open(args.out, "w") as f:
        f.write(PAGE.replace("__LOC__", js(lines)).replace("__GENERATED__", html.escape(today)))
    last = lines["rows"][-1]
    print(f"{last['code']} code, {last['test']} tests, {last['comment']} comments, after {len(lines['rows'])} commits")
    print(f"file://{os.path.abspath(args.out)}")


if __name__ == "__main__":
    main()
