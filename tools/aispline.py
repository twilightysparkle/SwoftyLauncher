"""AI racing line (`.aispline`, resource type AISplineData): read, edit, write byte-identically.

Fragment 0 is binary XML (`vtf.parse` / `vtf.write`, byte-identical with the record padding kept), fragment 1 its
TSMD string stats (`vtf.tsmd`). This module adds the racing-line model on top:

    <track name> gates(num_gates) / links / corner_start_lines / corner_end_lines / brake_lines / retire_lines / routes
    gate(id, name): position(x, y, z), normal(x, y, z), waypoints(num_waypoints): waypoint(id, type, length)

A waypoint length is the lateral offset along the gate normal, in metres, from the gate position. An edit rewrites only
the attributes whose value changed, in the stock number format (`%.6g`, `.0` added to whole numbers: reproduces every
x / y / z / length of the stock lines), so an unchanged line writes back to the same bytes and an edited one differs
only where it was edited. `write()` returns both fragments: fragment 1 is rebuilt from the written fragment 0.

    python3 tools/aispline.py roundtrip <track.erp | line.aispline>...   fragment 0 and TSMD back to the same bytes
    python3 tools/aispline.py dump <track.erp | line.aispline>          gates, lap / pit split, lines, routes as JSON
    python3 tools/aispline.py extract <track.erp> <out prefix>          <prefix>.aispline + <prefix>.tsmd
"""
import json, os, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import vtf  # noqa: E402

WAYPOINTS = ('left_racing_limit', 'right_racing_limit', 'left_track_limit', 'right_track_limit', 'racing_line',
             'left_white_line', 'right_white_line', 'left_run_off', 'right_run_off')
LISTS = ('gates', 'links', 'corner_start_lines', 'corner_end_lines', 'brake_lines', 'retire_lines', 'routes')


def fmt(v):
    s = f'{float(v):.6g}'
    if not any(c in s for c in '.ein'):
        s += '.0'
    return s.encode()


def _set(node, key, value):
    """set a number attribute, keeping the stored text when the value is the same"""
    old = node.attr(key)
    if old is not None and float(old) == float(value):
        return False
    node.set_attr(key, fmt(value))
    return True


class Gate:
    def __init__(self, node):
        self.node = node
        self._pos = node.find(b'position')[0]
        self._nrm = node.find(b'normal')[0]
        wl = node.find(b'waypoints')
        self._wp = {w.attr(b'type').decode(): w for w in (wl[0].children if wl else []) if w.kind == 0}

    @property
    def id(self):
        return int(self.node.attr(b'id'))

    @property
    def name(self):
        return (self.node.attr(b'name') or b'').decode()

    @property
    def position(self):
        return tuple(float(self._pos.attr(c)) for c in (b'x', b'y', b'z'))

    @position.setter
    def position(self, xyz):
        for c, v in zip((b'x', b'y', b'z'), xyz):
            _set(self._pos, c, v)

    @property
    def normal(self):
        return tuple(float(self._nrm.attr(c)) for c in (b'x', b'y', b'z'))

    @normal.setter
    def normal(self, xyz):
        for c, v in zip((b'x', b'y', b'z'), xyz):
            _set(self._nrm, c, v)

    @property
    def waypoints(self):
        """{type: length in metres}"""
        return {t: float(w.attr(b'length')) for t, w in self._wp.items()}

    def set_waypoint(self, typ, length):
        if typ not in self._wp:
            raise KeyError(f'gate {self.id} has no {typ} waypoint')
        return _set(self._wp[typ], b'length', length)

    def point(self, typ):
        """world position of a waypoint: position + length x normal"""
        p, n, w = self.position, self.normal, self.waypoints[typ]
        return tuple(a + w * b for a, b in zip(p, n))


class AISpline:
    def __init__(self, frag0):
        self.root = vtf.parse(frag0)
        if self.root.name != b'track':
            raise ValueError(f'root element {self.root.name!r}, expected track')
        self.lists = {}
        for name in LISTS:
            found = self.root.find(name.encode())
            self.lists[name] = [c for c in found[0].children if c.kind == 0] if found else None
        self.gates = [Gate(g) for g in self.lists['gates'] or []]

    def items(self, name):
        """the elements of one list as dicts of str -> str"""
        return [{k.decode(): v.decode() for k, v in e.attrs} for e in self.lists[name] or []]

    def lines(self, name):
        """gate ids of brake_lines / corner_start_lines / corner_end_lines / retire_lines, in file order"""
        return [int(e['gate_id']) for e in self.items(name)]

    def route_gates(self, typ):
        """gates of the 'track' or 'pit' route in driving order, through the route's links"""
        links = {int(e['id']): e for e in self.items('links')}
        out = []
        for r in self.items('routes'):
            if r.get('type') != typ:
                continue
            a, b = int(r['from_link']), int(r['to_link'])
            gates = [int(links[a]['from_gate'])] if a in links else []
            gates += [int(links[i]['to_gate']) for i in range(a, b + 1) if i in links]
            for g in gates:
                if not out or out[-1] != g:
                    out.append(g)
        return out

    def write(self):
        """(fragment 0, fragment 1): the binary XML and its TSMD stats"""
        return vtf.write(self.root), vtf.tsmd(self.root)


def read_any(path):
    """(fragment 0, fragment 1 or None) of a .aispline file or of the AISplineData resource of a track ERP"""
    with open(path, 'rb') as f:
        head = f.read(5)
    if head == b'\x01BXML':
        with open(path, 'rb') as f:
            data = f.read()
        tsmd = os.path.splitext(path)[0] + '.tsmd'
        return data, (open(tsmd, 'rb').read() if os.path.exists(tsmd) else None)
    import track_check
    a = track_check.Archive(path)
    rs = a.of_type('AISplineData')
    if not rs:
        raise SystemExit(f'{path}: no AISplineData resource')
    fr = a.fragments(rs[0])
    return fr[0], (fr[1] if len(fr) > 1 else None)


def main():
    if len(sys.argv) < 3 or sys.argv[1] not in ('roundtrip', 'dump', 'extract'):
        sys.exit(__doc__)
    cmd = sys.argv[1]
    if cmd == 'roundtrip':
        bad = 0
        for p in sys.argv[2:]:
            f0, f1 = read_any(p)
            ai = AISpline(f0)
            w0, w1 = ai.write()
            ok0, ok1 = w0 == f0, f1 is None or w1 == f1
            bad += not (ok0 and ok1)
            print(f"{'OK  ' if ok0 and ok1 else 'FAIL'} {p}: {len(ai.gates)} gates, fragment 0 {'same' if ok0 else 'DIFFERS'}, "
                  f"TSMD {'none' if f1 is None else 'same' if ok1 else 'DIFFERS'}")
        sys.exit(1 if bad else 0)
    f0, _ = read_any(sys.argv[2])
    ai = AISpline(f0)
    if cmd == 'extract':
        w0, w1 = ai.write()
        open(sys.argv[3] + '.aispline', 'wb').write(w0)
        open(sys.argv[3] + '.tsmd', 'wb').write(w1)
        return
    lap, pit = ai.route_gates('track'), ai.route_gates('pit')
    print(json.dumps({
        'gates': len(ai.gates), 'lap_gates': len(lap), 'pit_gates': len(pit),
        'missing_waypoints': sum(len(WAYPOINTS) - len(g.waypoints) for g in ai.gates),
        'lines': {k: ai.lines(k) for k in ('brake_lines', 'corner_start_lines', 'corner_end_lines', 'retire_lines')},
        'routes': ai.items('routes'),
    }, indent=1))


if __name__ == '__main__':
    main()
