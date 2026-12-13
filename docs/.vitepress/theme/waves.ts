export type Band = { color: string; at: number; amp: number; waves: number; phase: number };

export function wave(band: Band, width: number, height: number) {
  const steps = 24;
  const pts: [number, number][] = [];
  for (let i = 0; i <= steps; i++) {
    const t = i / steps;
    const y =
      band.at +
      band.amp * Math.sin(t * Math.PI * 2 * band.waves + band.phase) +
      band.amp * 0.45 * Math.sin(t * Math.PI * 2 * (band.waves * 1.7 + 0.35) + band.phase * 1.9);
    pts.push([width * t, y]);
  }
  const f = (n: number) => n.toFixed(1);
  let d = `M0,${f(pts[0][1])}`;
  for (let i = 0; i < pts.length - 1; i++) {
    const p0 = pts[Math.max(0, i - 1)];
    const p1 = pts[i];
    const p2 = pts[i + 1];
    const p3 = pts[Math.min(pts.length - 1, i + 2)];
    d += ` C${f(p1[0] + (p2[0] - p0[0]) / 6)},${f(p1[1] + (p2[1] - p0[1]) / 6)} ${f(p2[0] - (p3[0] - p1[0]) / 6)},${f(p2[1] - (p3[1] - p1[1]) / 6)} ${f(p2[0])},${f(p2[1])}`;
  }
  return `${d} L${width},${height} L0,${height} Z`;
}

export function paths(bands: Band[], width: number, height: number) {
  return bands.map((b) => ({ color: b.color, d: wave(b, width, height) }));
}

export const footBands: Band[] = [
  { color: "var(--lp-band-cream)", at: 40, amp: 22, waves: 0.9, phase: 2.6 },
  { color: "var(--lp-band-peach)", at: 175, amp: 24, waves: 1.2, phase: 0.9 },
  { color: "var(--lp-band-coral)", at: 300, amp: 22, waves: 1.0, phase: 4.4 },
  { color: "var(--lp-band-red)", at: 360, amp: 18, waves: 1.3, phase: 1.7 },
];
