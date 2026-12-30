"""For a measurement only, not for main: starts launcher builds in turns with the same made-up data and compares
their start and their frame times while Library and Discover scroll.

python run.py <out folder> <rounds> <name>=<swofty-launcher.exe> ...
"""
import http.server, json, os, random, shutil, statistics, struct, subprocess, sys, threading, time, zlib
from pathlib import Path

INSTALLED, LISTED = 160, 340
WORDS = "night rain circuit classic career grid tyre livery radio telemetry weather sprint helmet camera sponsor".split()


def png(seed, size=128):
    r = random.Random(seed)
    a, b = [bytes(r.randrange(256) for _ in range(3)) for _ in "ab"]
    rows = b"".join(b"\0" + b"".join(a if (x * y + seed) % 97 < 48 else b for x in range(size)) for y in range(size))
    chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")


def words(seed, n):
    r = random.Random(seed)
    return " ".join(r.choice(WORDS) for _ in range(n)).capitalize()


def catalog(base):
    out = []
    for i in range(LISTED):
        id = f"speed.addon-{i:03}"
        v = {"version": "1.0.0", "launcher": ">=1.5.3", "game": "f1_25", "size": 90000 + i, "sha256": f"{i:064x}",
             "url": f"{base}/v1/addons/{id}/versions/1.0.0/download", "published_at": "2026-12-01T00:00:00Z", "changelog": "",
             "native": i % 3 == 0, "yanked": False, "status": "approved", "requires": []}
        out.append({"id": id, "game": "f1_25", "name": words(i, 3), "author": words(i + 9, 1), "summary": words(i, 28), "description": words(i, 60),
                    "category": ["gameplay", "utility", "tracks", "visual"][i % 4], "kind": ["native"] if i % 3 == 0 else ["database"],
                    "icon": f"{base}/v1/addons/{id}/icon", "downloads": 9000 - i * 7, "downloads_30d": 900 - i, "stars": i % 40, "comments": i % 9,
                    "created_at": "2026-11-01T00:00:00Z", "updated_at": "2026-12-01T00:00:00Z", "latest": v, "versions": [v]})
    return json.dumps({"addons": out}).encode()


class Server(http.server.BaseHTTPRequestHandler):
    icons, listing = {}, b""
    def do_GET(self):
        path = self.path.split("?")[0]
        body = self.icons.get(path.split("/")[3]) if path.endswith("/icon") else self.listing if path == "/v1/addons" and "game=" not in self.path else None
        self.send_response(200 if body else 404)
        self.send_header("Content-Type", "image/png" if path.endswith("/icon") else "application/json")
        self.send_header("Content-Length", str(len(body or b"")))
        self.end_headers()
        self.wfile.write(body or b"")
    def do_POST(self):
        self.send_response(404); self.send_header("Content-Length", "0"); self.end_headers()
    def log_message(self, *_): pass


def data(root):
    shutil.rmtree(root, ignore_errors=True)
    (root / "profiles").mkdir(parents=True)
    (root / "config.json").write_text(json.dumps({"appearance": "dark", "ui_mode": "pc", "onboarding": 2, "data_version": 4, "active_profile": "speed",
        "updates": {"check": False}, "tours_seen": ["game-picker"], "dismissed_cards": ["discord-banner"], "discord_rich_presence": False}))
    entries = []
    for i in range(INSTALLED):
        id = f"speed.addon-{i:03}"
        d = root / "addons" / id
        d.mkdir(parents=True)
        (d / "icon.png").write_bytes(png(i))
        (d / "swofty.json").write_text(json.dumps({"schema_version": 1, "id": id, "name": words(i, 3), "version": "1.0.0", "author": words(i + 9, 1),
            "description": words(i, 28), "license": "MIT", "icon": "icon.png", "category": "gameplay", "kind": ["database"], "compat": {"game": "f1_25", "launcher": ">=1.5.3"}}))
        entries.append({"id": id, "enabled": i % 2 == 0})
    (root / "profiles" / "speed.json").write_text(json.dumps({"schema_version": 2, "name": "speed", "addons": entries}))


def pct(v, p):
    v = sorted(v)
    return v[min(len(v) - 1, int(len(v) * p))]


def slowest(v):
    v = sorted(v)[-max(1, len(v) // 100):]
    return sum(v) / len(v)


def main():
    out, rounds = Path(sys.argv[1]).resolve(), int(sys.argv[2])
    builds = [a.split("=", 1) for a in sys.argv[3:]]
    # A launcher looks for installed games by itself and places its files in them, whatever its data folder is.
    if os.environ.get("GITHUB_ACTIONS") != "true":
        sys.exit("only for GitHub's machines, which have no games")
    for name, exe in builds:
        if b"SWOFTY_SPEED_OUT" not in Path(exe).read_bytes():
            sys.exit(f"{name} has no measuring switch")
    out.mkdir(parents=True, exist_ok=True)
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Server)
    base = f"http://127.0.0.1:{server.server_port}"
    Server.icons = {f"speed.addon-{i:03}": png(i) for i in range(LISTED)}
    Server.listing = catalog(base)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    seen = {name: [] for name, _ in builds}
    for r in range(rounds):
        for name, exe in builds if r % 2 == 0 else builds[::-1]:
            root, result = out / "data", out / f"{name}-{r}.jsonl"
            data(root)
            result.unlink(missing_ok=True)
            env = {k: v for k, v in os.environ.items() if "proxy" not in k.lower()}
            env |= {"SWOFTY_DATA_DIR": str(root), "SWOFTY_REGISTRY_URL": base, "SWOFTY_SPEED_OUT": str(result), "SWOFTY_SPEED_T0": str(time.time() * 1000)}
            p = subprocess.Popen([exe], env=env)
            try:
                p.wait(420)
            except subprocess.TimeoutExpired:
                p.kill()
            log = root / "state/launcher-app.log"
            if log.exists():
                shutil.copy(log, out / f"{name}-{r}.log")
            if not result.exists():
                print(f"{name} round {r}: no result (exit {p.returncode})", flush=True)
                print(log.read_text(errors="replace")[-3000:] if log.exists() else "no log", flush=True)
                sys.exit(1)
                continue
            rows = [json.loads(l) for l in result.read_text().splitlines()]
            seen[name].append(rows)
            print(f"{name} round {r}: window filled after {rows[0]['shell_drawn_ms']:.0f} ms; "
                  + ", ".join(f"{x['page']} {x['pass']}: {statistics.mean(x['draw_us']) / 1000:.2f} ms ({x['furthest']}/{x['items']})" for x in rows[1:]), flush=True)
    print(f"\n{'build':12} {'exe MB':>7} {'start ms':>9} | " + " | ".join(f"{p + ' avg':>12} {'median':>7} {'slowest 1%':>10} {'frame gap':>9} {'gap 1%':>7}" for p in ("Library", "Discover")))
    for name, exe in builds:
        runs = seen[name]
        if not runs:
            continue
        line = f"{name:12} {os.path.getsize(exe) / 1e6:7.1f} {statistics.median(x[0]['shell_drawn_ms'] for x in runs):9.0f}"
        for page in ("addons", "browser"):
            # The first pass loads pictures and measures rows for the first time.
            passes = [x for rows in runs for x in rows[1:] if x["page"] == page and x["pass"] > 0]
            t = [(a + b) / 1000 for x in passes for a, b in zip(x["draw_us"], x["input_us"])]
            g = [a / 1000 for x in passes for a in x["gap_us"]]
            line += f" | {statistics.mean(t):12.2f} {statistics.median(t):7.2f} {slowest(t):10.2f} {statistics.mean(g):9.2f} {slowest(g):7.2f}"
        print(line)
        per = [[statistics.mean(x["draw_us"]) / 1000 for x in rows[1:] if x["page"] == p and x["pass"] > 0] for rows in runs for p in ("addons", "browser")]
        print("   per round, Library then Discover:", " ".join(f"{statistics.mean(v):.2f}" for v in per), "| starts:", " ".join(f"{x[0]['shell_drawn_ms']:.0f}" for x in runs))


main()
