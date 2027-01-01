import { count, dayFormat } from "./parts.js";

export const number = (n) => count.format(n ?? 0);

export function size(bytes) {
  const short = (n) => n.toFixed(1).replace(/\.0$/, "");
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${short(bytes / 1024)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${short(bytes / 1024 / 1024)} MB`;
  return `${short(bytes / 1024 / 1024 / 1024)} GB`;
}

export function date(iso) {
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? iso : dayFormat.format(d);
}

export function iconUrl(addon) {
  if (!addon.icon) return null;
  const v = addon.latest?.version ?? addon.updated_at;
  return `${addon.icon}${addon.icon.includes("?") ? "&" : "?"}v=${encodeURIComponent(v)}`;
}

export const launcher = (req) => (req ? req : "Any version");

export function addonHref(a, tab = "overview") {
  return `#addon/${a.id}${tab === "overview" ? "" : `/${tab}`}`;
}

export const statusOf = (v) => (v?.status === "pending" || v?.status === "rejected" ? v.status : "approved");

export const waiting = (a) => a.versions.filter((v) => statusOf(v) === "pending").length;

export const rejectedCount = (a) => a.versions.filter((v) => statusOf(v) === "rejected").length;

export function reviewNotes(a) {
  return a.versions.filter(
    (v) =>
      statusOf(v) === "pending" ||
      (statusOf(v) === "rejected" && (!a.latest || (v.published_at ?? "") > (a.latest.published_at ?? ""))),
  );
}

export function reviewedLine(v) {
  const by = typeof v.reviewed_by === "object" ? v.reviewed_by?.name : v.reviewed_by;
  const who = by ? `by ${by}` : "";
  const when = v.reviewed_at ? date(v.reviewed_at) : "";
  return ["Reviewed", who, when && `on ${when}`].filter(Boolean).join(" ");
}

export function reviewTitle(v) {
  if (statusOf(v) === "pending") return "Swofty reviews each version before players get it";
  return v.reviewed_by || v.reviewed_at ? reviewedLine(v) : undefined;
}

export function changelogLine(v) {
  const lines = (v.changelog ?? "").split("\n").map((l) => l.trim());
  const line = lines.find((l) => l && !/^#+\s/.test(l) && !/^[A-Za-z ]+:$/.test(l)) ?? "";
  return line.replace(/^[-*>\s]+/, "").replace(/\*\*|__|`/g, "").slice(0, 160);
}
