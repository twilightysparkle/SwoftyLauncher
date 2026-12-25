export function lapTime(ms) {
  if (ms == null || !Number.isFinite(ms)) return "-";
  const total = Math.round(ms);
  const m = Math.floor(total / 60000);
  const s = Math.floor((total % 60000) / 1000);
  const f = total % 1000;
  return `${m}:${String(s).padStart(2, "0")}.${String(f).padStart(3, "0")}`;
}

export function sectorTime(ms) {
  if (ms == null || !Number.isFinite(ms)) return "-";
  return ms >= 60000 ? lapTime(ms) : (ms / 1000).toFixed(3);
}

export function gap(ms) {
  if (ms == null || !Number.isFinite(ms)) return "";
  if (ms === 0) return "";
  const sign = ms < 0 ? "-" : "+";
  const abs = Math.abs(ms);
  return abs >= 60000 ? `${sign}${lapTime(abs)}` : `${sign}${(abs / 1000).toFixed(3)}`;
}

export function date(value) {
  if (!value) return "";
  const d = typeof value === "number" ? new Date(value * (value < 1e12 ? 1000 : 1)) : new Date(value);
  if (Number.isNaN(d.getTime())) return "";
  return d.toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
}

export function dateTime(value) {
  if (!value) return "";
  const d = typeof value === "number" ? new Date(value * (value < 1e12 ? 1000 : 1)) : new Date(value);
  if (Number.isNaN(d.getTime())) return "";
  return d.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

export function clock(seconds) {
  const s = Math.max(0, seconds);
  const m = Math.floor(s / 60);
  return `${m}:${(s - m * 60).toFixed(1).padStart(4, "0")}`;
}

export function trackName(code) {
  return String(code ?? "")
    .replace(/[_-]+/g, " ")
    .replace(/\b\w/g, (c) => c.toUpperCase());
}


export function trackLabel(track, name) {
  if (name && !/^[a-z0-9_]+$/.test(name)) return name;
  const code = String(track ?? "");
  const plain = code.includes(":") ? code.slice(code.indexOf(":") + 1) : code;
  return plain.endsWith("_reverse") ? `${trackName(plain.slice(0, -8))} (reverse)` : trackName(plain);
}

export function plural(n, one, many) {
  return `${n} ${n === 1 ? one : many ?? one + "s"}`;
}
