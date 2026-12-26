#!/usr/bin/env python3
"""Reads a server's /metrics every 5 seconds, keeps them, and shows them on a page that updates itself:

    tools/server-charts.py https://taigaserver.losha.dev/metrics --cap 2700

The page is at http://localhost:8245. What it reads goes to an SQLite file for 30 days, so it can answer other questions
later: each row of `reads` is a time and all numbers as JSON, or NULL if the server didn't answer.
"""

import argparse
import json
import math
import re
import sqlite3
import threading
import time
import urllib.request
from collections import Counter
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlparse

EVERY = 5
KEPT = 30 * 86400
# How many points a chart has at most.
POINTS = 360
# Those that take little are one, so that there are no more than there are colors to tell apart.
PARTS = {'Animals': ['animals'], 'Loading land': ['streaming'], 'Telling players': ['telling'], 'Heat and crops': ['heat'],
         'Water': ['water'], 'Saving': ['saving'], 'Things': ['things'], 'Other': ['weather', 'moving', 'hands']}
BUCKET = re.compile(r'(\w+)_bucket\{le="([^"]+)"\} (\S+)')


def parse(text):
    """All numbers, and of histograms how many are in each bucket that has any, by the most that fits in it."""
    numbers, below = {}, Counter()
    for line in text.splitlines():
        if bucket := BUCKET.match(line):
            name, most, count = bucket[1], bucket[2], int(float(bucket[3]))
            if count > below[name]:
                numbers.setdefault(name, {})[most] = count - below[name]
            below[name] = count
        elif line and line[0] != '#':
            name, value = line.rsplit(' ', 1)
            numbers[name] = float(value)
    return numbers


def added(new, old):
    """How much a count went up. It starts at 0 again when the server does."""
    return new - old if new >= old else new


def quantile(buckets, part):
    """The most that this part of them took, in seconds: up to 20% too much, as buckets are that wide."""
    left = part * sum(buckets.values())
    for most in sorted(buckets):
        left -= buckets[most]
        if buckets[most] and left <= 1e-9:
            return most
    return None


def point(at, reads):
    """What a chart shows for some time: `reads` are the numbers in it, after the last ones before it."""
    known = [r for r in reads[1:] if r]
    if not known:
        return {'at': at}
    ticks, sums = Counter(), Counter()
    for old, new in zip(reads, reads[1:]):
        if not old or not new:
            continue
        # Of a server that started again, everything is new.
        old = old if new['taiga_tick_seconds_count'] >= old['taiga_tick_seconds_count'] else {}
        had = old.get('taiga_tick_seconds', {})
        for most, count in new.get('taiga_tick_seconds', {}).items():
            ticks[float(most)] += count - had.get(most, 0)
        for name, value in new.items():
            if name.endswith('_total') or name == 'taiga_tick_seconds_count':
                sums[name] += added(value, old.get(name, 0))
    out = {'at': at, 'players': max(r['taiga_players'] for r in known), 'waiting': max(r['taiga_chunks_waiting'] for r in known),
           'memory': max(r['process_resident_memory_bytes'] for r in known) / 2**20}
    if count := sums['taiga_tick_seconds_count']:
        longest = quantile(ticks, 1)
        out |= {'half': quantile(ticks, .5) * 1000, 'most': quantile(ticks, .99) * 1000,
                'longest': (longest if math.isfinite(longest) else 15) * 1000, 'late': 100 * sums['taiga_late_ticks_total'] / count,
                'parts': [1000 * sum(sums[f'taiga_tick_{p}_seconds_total'] for p in parts) / count for parts in PARTS.values()]}
    return out


def points(rows, start, step):
    """Rows of a time and numbers, in order, as one point for each `step` seconds that has any."""
    bins, last = {}, None
    for at, numbers in rows:
        bins.setdefault(int((at - start) // step), [last]).append(numbers)
        last = numbers
    return [point(start + (i + 1) * step, reads) for i, reads in sorted(bins.items()) if i >= 0]


def connect(path):
    db = sqlite3.connect(path, timeout=30)
    db.execute('PRAGMA journal_mode = WAL')
    db.execute('CREATE TABLE IF NOT EXISTS reads (at REAL PRIMARY KEY, numbers TEXT)')
    return db


def read_forever(url, path):
    db = connect(path)
    while True:
        started = time.time()
        try:
            request = urllib.request.Request(url, headers={'User-Agent': 'taiga-server-charts'})
            with urllib.request.urlopen(request, timeout=EVERY) as answer:
                numbers = json.dumps(parse(answer.read().decode()))
        except (OSError, ValueError) as why:
            print(f'No answer: {why}', flush=True)
            numbers = None
        with db:
            db.execute('INSERT OR REPLACE INTO reads VALUES (?, ?)', (started, numbers))
            db.execute('DELETE FROM reads WHERE at < ?', (started - KEPT,))
        time.sleep(max(0, started + EVERY - time.time()))


def handler(path, cap):
    page = Path(__file__).with_suffix('.html').read_bytes()

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            url = urlparse(self.path)
            if url.path == '/':
                return self.answer(page, 'text/html; charset=utf-8')
            if url.path != '/points':
                return self.send_error(404)
            try:
                span = min(KEPT, max(60, int(parse_qs(url.query)['seconds'][0])))
            except (KeyError, ValueError):
                return self.send_error(400)
            step = max(EVERY, span / POINTS)
            now = time.time()
            # Whole steps, so that points stay what they are as time goes on.
            start = (now - span) // step * step
            db = connect(path)
            rows = db.execute('SELECT at, numbers FROM reads WHERE at >= ? ORDER BY at', (start - 2 * EVERY,))
            found = points(((at, numbers and json.loads(numbers)) for at, numbers in rows), start, step)
            db.close()
            body = {'start': start, 'end': now, 'step': step, 'cap': cap, 'parts': list(PARTS), 'points': found}
            self.answer(json.dumps(body).encode(), 'application/json')

        def answer(self, body, kind):
            self.send_response(200)
            self.send_header('Content-Type', kind)
            self.send_header('Content-Length', str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_):
            pass

    return Handler


if __name__ == '__main__':
    args = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    args.add_argument('url', help='where the server tells how it is doing')
    args.add_argument('--cap', type=float, help='how many MB of memory the server may use')
    args.add_argument('--db', type=Path, default=Path.home() / '.local/share/taiga-server-charts/reads.db')
    args.add_argument('--port', type=int, default=8245)
    args = args.parse_args()
    args.db.parent.mkdir(parents=True, exist_ok=True)
    connect(args.db).close()
    page = ThreadingHTTPServer(('127.0.0.1', args.port), handler(args.db, args.cap))
    threading.Thread(target=page.serve_forever, daemon=True).start()
    print(f'http://localhost:{args.port}', flush=True)
    try:
        read_forever(args.url, args.db)
    except KeyboardInterrupt:
        pass
