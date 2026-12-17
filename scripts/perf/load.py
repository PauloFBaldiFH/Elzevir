#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Read-only load battery for an Elzevir server on Linux.

Sends GET requests only. It never starts, stops, restarts or changes the server: point it
at a test instance on its own port, over a copy of the data directory.

For each scenario and each level of simultaneous clients it records the median and p95
latency, requests per second, errors, CPU per request, and the server's memory (RSS) and
thread count at their peak. At the end it waits and records the memory again.

    python3 -I scripts/perf/load.py --base http://127.0.0.1:7399

Uses only the Python standard library. See scripts/perf/README.md.
"""

import argparse
import http.client
import os
import re
import socket
import sys
import threading
import time
import urllib.parse

BROAD = "a,de,o"
NARROW = "memorias do subsolo,paulo freire,galeano,folclore,anarquismo,fundamentos da fisica"
NOTHING = "xyzqwkj,plimbozarq tregu"
SORTS = ["newest", "date", "title", "author"]
TIMEOUT = 120
TICK = os.sysconf("SC_CLK_TCK")
PAGE_KB = os.sysconf("SC_PAGE_SIZE") // 1024


def enc(text):
    return urllib.parse.quote_plus(text)


class Server:
    """The measured server: where it listens and which process it is."""

    def __init__(self, base, pid):
        parsed = urllib.parse.urlsplit(base.rstrip("/"))
        if parsed.scheme != "http" or not parsed.hostname or not parsed.port:
            raise SystemExit(f"--base must look like http://127.0.0.1:7399, got {base}")
        self.host, self.port = parsed.hostname, parsed.port
        self.pid = pid or pid_listening_on(self.port)

    def connection(self):
        return http.client.HTTPConnection(self.host, self.port, timeout=TIMEOUT)

    def get(self, path, htmx=False):
        """Status and body of one GET on a fresh connection."""
        conn = self.connection()
        try:
            conn.request("GET", path, headers={"HX-Request": "true"} if htmx else {})
            response = conn.getresponse()
            return response.status, response.read().decode("utf-8", "replace")
        finally:
            conn.close()

    def cpu_ms(self):
        """User and system CPU time the process has used, in milliseconds."""
        with open(f"/proc/{self.pid}/stat", encoding="ascii") as stat:
            fields = stat.read().rsplit(")", 1)[1].split()
        return (int(fields[11]) + int(fields[12])) * 1000.0 / TICK

    def rss_mb(self):
        with open(f"/proc/{self.pid}/statm", encoding="ascii") as statm:
            return int(statm.read().split()[1]) * PAGE_KB / 1024.0

    def threads(self):
        with open(f"/proc/{self.pid}/status", encoding="ascii") as status:
            return int(re.search(r"^Threads:\s+(\d+)", status.read(), re.M).group(1))


def pid_listening_on(port):
    """The process that listens on `port`, found through /proc; needs the same user or root."""
    inodes = set()
    for table in ("tcp", "tcp6"):
        try:
            with open(f"/proc/net/{table}", encoding="ascii") as rows:
                for row in rows.readlines()[1:]:
                    cols = row.split()
                    if cols[3] == "0A" and int(cols[1].rsplit(":", 1)[1], 16) == port:
                        inodes.add(cols[9])
        except OSError:
            pass
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            for fd in os.listdir(f"/proc/{pid}/fd"):
                link = os.readlink(f"/proc/{pid}/fd/{fd}")
                if link.startswith("socket:[") and link[8:-1] in inodes:
                    return int(pid)
        except OSError:
            continue
    raise SystemExit(f"No process of yours listens on port {port}; pass --pid.")


class Sampler(threading.Thread):
    """Reads the server's memory and threads ten times a second, keeping the peaks."""

    def __init__(self, server):
        super().__init__(daemon=True)
        self.server, self.rss, self.threads, self.stop = server, 0.0, 0, threading.Event()

    def run(self):
        while not self.stop.is_set():
            try:
                self.rss = max(self.rss, self.server.rss_mb())
                self.threads = max(self.threads, self.server.threads())
            except OSError:
                return
            self.stop.wait(0.1)


def client(server, paths, htmx, offset, deadline, took, errors):
    """One simultaneous client: requests in turn over one kept connection until `deadline`."""
    conn, at = server.connection(), offset
    headers = {"HX-Request": "true"} if htmx else {}
    while time.monotonic() < deadline:
        path = paths[at % len(paths)]
        at += 1
        started = time.monotonic()
        try:
            conn.request("GET", path, headers=headers)
            response = conn.getresponse()
            response.read()
            ok = response.status == 200
        except (OSError, http.client.HTTPException, socket.timeout):
            conn.close()
            conn, ok = server.connection(), False
        if ok:
            took.append((time.monotonic() - started) * 1000.0)
        else:
            errors.append(path)
    conn.close()


def run_level(server, paths, htmx, level, seconds):
    """`level` clients for `seconds`; the numbers of that round."""
    took, errors = [], []
    sampler = Sampler(server)
    cpu_before, started = server.cpu_ms(), time.monotonic()
    sampler.start()
    deadline = started + seconds
    clients = [
        threading.Thread(target=client, args=(server, paths, htmx, n * 7, deadline, took, errors))
        for n in range(level)
    ]
    for each in clients:
        each.start()
    for each in clients:
        each.join()
    elapsed = time.monotonic() - started
    sampler.stop.set()
    sampler.join()
    took.sort()
    rank = lambda share: took[max(0, -(-len(took) * share // 100) - 1)] if took else 0.0
    done = len(took) + len(errors)
    return {
        "p50": rank(50),
        "p95": rank(95),
        "rate": len(took) / elapsed,
        "errors": len(errors),
        "cpu": (server.cpu_ms() - cpu_before) / done if done else 0.0,
        "rss": sampler.rss,
        "threads": sampler.threads,
    }


def scenarios(server, args):
    """The addresses of each scenario; those the catalog cannot fill are left out."""
    broad = [enc(word) for word in args.broad.split(",")]
    narrow = [enc(word) for word in args.narrow.split(",")]
    nothing = [enc(word) for word in NOTHING.split(",")]
    status, page = server.get(f"/search?q={broad[0]}")
    if status != 200:
        raise SystemExit(f"GET /search?q={broad[0]} answered {status}; is this an Elzevir?")
    records = sorted(set(re.findall(r'href="(/record/\d+)"', page)))
    # A facet value the advanced search panel offers, a language if it has one.
    values = re.findall(r'name="f"[^>]*value="([a-z_]+:[^"]+)"', page)
    offered = next((v for v in values if v.startswith("language:")), values[0] if values else None)
    found = [
        ("home", ["/"], False),
        ("broad search, page 1", [f"/search?q={q}" for q in broad], False),
        ("broad search, page 1, htmx", [f"/search?q={q}" for q in broad], True),
        ("broad search, pages 2 to 40", [f"/search?q={broad[0]}&page={n}" for n in range(2, 41)], False),
        ("broad search, sorted", [f"/search?q={broad[0]}&sort={s}" for s in SORTS], False),
        ("live count", [f"/search/contagem?q={q}" for q in broad], False),
        ("year filter", [f"/search?q={q}&year_from=1970&year_to=2020" for q in ["", broad[0]]], False),
        ("narrow search", [f"/search?q={q}" for q in narrow], False),
        ("no result", [f"/search?q={q}" for q in nothing], False),
        ("whole catalog, no words", ["/search?q="], False),
    ]
    if offered:
        value = enc(offered)
        found.insert(7, ("facet filter", [f"/search?q=&f={value}", f"/search?q={broad[0]}&f={value}"], False))
    else:
        print("No facet value found in the search page: the facet filter scenario is left out.")
    if records:
        found.append(("record page", records, False))
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--base", required=True, help="the test server, such as http://127.0.0.1:7399")
    parser.add_argument("--pid", type=int, help="the server's process, when it cannot be found by its port")
    parser.add_argument("--levels", default="1,10,30,60", help="simultaneous clients per round")
    parser.add_argument("--seconds", type=float, default=10.0, help="length of each round")
    parser.add_argument("--rest", type=float, default=30.0, help="wait before the last memory reading")
    parser.add_argument("--broad", default=BROAD, help="words most records have, comma-separated")
    parser.add_argument("--narrow", default=NARROW, help="searches with few results, comma-separated")
    parser.add_argument("--only", help="run only the scenarios whose name contains this text")
    parser.add_argument("--out", help="also write the Markdown report to this file")
    args = parser.parse_args()
    server = Server(args.base, args.pid)
    levels = [int(level) for level in args.levels.split(",")]
    lines = []

    def say(line=""):
        print(line, flush=True)
        lines.append(line)

    say(f"Server process {server.pid} at {args.base}; {os.cpu_count()} cores; rounds of {args.seconds:g} s.")
    say(f"At rest before the load: {server.rss_mb():.0f} MB, {server.threads()} threads.")
    say()
    say("| Scenario | Clients | p50 ms | p95 ms | Requests/s | Errors | CPU ms/request | Peak RSS MB | Peak threads |")
    say("|---|---|---|---|---|---|---|---|---|")
    worst = 0.0
    for name, paths, htmx in scenarios(server, args):
        if args.only and args.only not in name:
            continue
        for level in levels:
            r = run_level(server, paths, htmx, level, args.seconds)
            worst = max(worst, r["rss"])
            say(
                f"| {name} | {level} | {r['p50']:.1f} | {r['p95']:.1f} | {r['rate']:.0f} | {r['errors']} "
                f"| {r['cpu']:.1f} | {r['rss']:.0f} | {r['threads']} |"
            )
    say()
    say(f"Highest RSS of the run: {worst:.0f} MB.")
    time.sleep(args.rest)
    say(f"{args.rest:g} s after the load: {server.rss_mb():.0f} MB, {server.threads()} threads.")
    if args.out:
        with open(args.out, "w", encoding="utf-8") as out:
            out.write("\n".join(lines) + "\n")


if __name__ == "__main__":
    sys.exit(main())
