const COLUMN_ALIASES = { x: "px", z: "pz", y: "py", spd: "speed", thr: "throttle", brk: "brake", str: "steer" };

function columnsOf(res) {
  const src = res?.columns ?? res?.samples ?? res?.data ?? res ?? {};
  const out = {};
  for (const [key, value] of Object.entries(src)) {
    if (Array.isArray(value) || ArrayBuffer.isView(value)) out[COLUMN_ALIASES[key] ?? key] = Array.from(value);
  }
  return out;
}

function unitOf(res, name) {
  const fields = res?.fields;
  if (Array.isArray(fields)) return fields.find((f) => f?.name === name)?.unit ?? null;
  return fields?.[name]?.unit ?? null;
}

function scale(values, factor) {
  return factor === 1 ? values : values.map((v) => v * factor);
}

function maxOf(values) {
  let m = 0;
  for (const v of values) if (Math.abs(v) > m) m = Math.abs(v);
  return m;
}

export function normalize(meta, res) {
  const c = columnsOf(res);
  const t = c.t ?? [];
  const n = t.length;
  const x = c.px ?? new Array(n).fill(0);
  const z = c.pz ?? new Array(n).fill(0);
  let dist = c.dist;
  if (!dist || dist.length !== n) {
    dist = new Array(n);
    let d = 0;
    for (let i = 0; i < n; i++) {
      if (i) d += Math.hypot(x[i] - x[i - 1], z[i] - z[i - 1]);
      dist[i] = d;
    }
  }
  let speed = c.speed;
  if (speed) {
    if (unitOf(res, "speed") === "m/s") speed = scale(speed, 3.6);
  } else if (c.vx && c.vz) {
    speed = c.vx.map((vx, i) => Math.hypot(vx, c.vz[i], c.vy?.[i] ?? 0) * 3.6);
  } else speed = new Array(n).fill(0);
  const pct = (v) => (v && maxOf(v) <= 1.5 ? scale(v, 100) : (v ?? new Array(n).fill(0)));
  const lapMeta = meta?.lap ?? meta ?? {};
  return {
    n,
    t,
    dist,
    x,
    z,
    speed,
    throttle: pct(c.throttle),
    brake: pct(c.brake),
    steer: c.steer ?? new Array(n).fill(0),
    gear: c.gear ?? new Array(n).fill(0),
    rpm: c.rpm ?? new Array(n).fill(0),
    duration: n ? t[n - 1] : 0,
    length: n ? dist[n - 1] : 0,
    timeMs: lapMeta.time_ms ?? (n ? t[n - 1] * 1000 : null),
    sectorsMs: lapMeta.sectors_ms ?? [],
  };
}

export function indexAt(xs, v) {
  let lo = 0;
  let hi = xs.length - 1;
  if (hi < 0 || v <= xs[0]) return 0;
  if (v >= xs[hi]) return hi;
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1;
    if (xs[mid] <= v) lo = mid;
    else hi = mid;
  }
  return lo;
}

export function lerpAt(xs, ys, v) {
  const n = xs.length;
  if (!n) return 0;
  const i = indexAt(xs, v);
  if (i >= n - 1) return ys[n - 1];
  const span = xs[i + 1] - xs[i];
  const f = span > 0 ? Math.min(1, Math.max(0, (v - xs[i]) / span)) : 0;
  return ys[i] + (ys[i + 1] - ys[i]) * f;
}

export function deltaSeries(a, b, points = 500) {
  const limit = Math.min(a.length, b.length);
  const xs = [];
  const ys = [];
  if (limit <= 0) return { xs, ys };
  for (let i = 0; i <= points; i++) {
    const d = (limit * i) / points;
    xs.push(d);
    ys.push(lerpAt(b.dist, b.t, d) - lerpAt(a.dist, a.t, d));
  }
  return { xs, ys };
}

export function sectorEdges(lap) {
  const edges = [];
  let acc = 0;
  const parts = lap.sectorsMs ?? [];
  for (let i = 0; i < parts.length - 1; i++) {
    acc += parts[i] / 1000;
    edges.push(acc);
  }
  return edges;
}

export function sectorOf(edges, t) {
  let s = 0;
  while (s < edges.length && t >= edges[s]) s++;
  return s;
}
