import type { Query } from "../site/place";

export { PLACE, seg, useLoad, type Place } from "../site/place";

export function filters(query: Query) {
  const q = new URLSearchParams();
  if (query.assists) q.set("assists", query.assists);
  if (query.device) q.set("device", query.device);
  return q;
}

export const withFilters = (path: string, query: Query, more: Record<string, string | number> = {}) => {
  const q = filters(query);
  for (const [k, v] of Object.entries(more)) q.set(k, String(v));
  const s = q.toString();
  return path + (s ? `?${s}` : "");
};

export const F1_25 = "/games/f1-25.png";
export const points = (n?: number | null) => (n == null ? "" : Math.round(n).toLocaleString("en-AU"));
export const seasonName = (name: string) => name.replace(/^game\/f1_(\d{4})$/, "F1 25 ($1 cars)").replace("(stock, ", "(");
