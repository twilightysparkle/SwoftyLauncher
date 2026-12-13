export function atLeast(n: number) {
  const step = n >= 100_000 ? 10_000 : n >= 10_000 ? 1_000 : n >= 1_000 ? 100 : 1;
  const floored = Math.floor(n / step) * step;
  return `${floored.toLocaleString("en-AU")}${floored < n ? "+" : ""}`;
}

export function short(n: number) {
  if (n >= 1_000_000) return `${(Math.floor(n / 100_000) / 10).toFixed(1)}M`;
  if (n >= 10_000) return `${Math.floor(n / 1_000)}k`;
  if (n >= 1_000) return `${(Math.floor(n / 100) / 10).toFixed(1)}k`;
  return `${n}`;
}

export function whole(n: number) {
  return n.toLocaleString("en-AU");
}
