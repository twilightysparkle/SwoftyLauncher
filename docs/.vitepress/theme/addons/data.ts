import { read } from "../site/api";

export const GAMES = [
  { id: "f1_25", name: "F1 25", art: "/games/f1-25.png" },
  { id: "f1_manager_24", name: "F1 Manager 2024", art: "/games/f1-manager-2024.png" },
  { id: "overcooked_2", name: "Overcooked 2", art: "/games/overcooked-2.png" },
];

export const CATEGORIES = [
  { id: "seasons", name: "Seasons", icon: "calendar", tint: "#f4b942" },
  { id: "tracks", name: "Tracks", icon: "map", tint: "#5fd38a" },
  { id: "cars", name: "Cars", icon: "flag", tint: "#f07b72" },
  { id: "career", name: "Career", icon: "trophy", tint: "#a98be0" },
  { id: "ai", name: "AI", icon: "chip", tint: "#4fd1b0" },
  { id: "gameplay", name: "Gameplay", icon: "pad", tint: "#ff8f5f" },
  { id: "shaders", name: "Shaders", icon: "sparkle", tint: "#ff5fa2" },
  { id: "performance", name: "Performance", icon: "timer", tint: "#a3d177" },
  { id: "helmets", name: "Helmets", icon: "users", tint: "#63aef5" },
  { id: "utility", name: "Utility", icon: "gear", tint: "#8b7fd6" },
  { id: "other", name: "Other", icon: "box", tint: "#8c93a5" },
];

export const SUBCATEGORIES = [
  { id: "liveries", name: "Liveries", what: "Brings paint for a car, also as part of a bigger pack" },
  { id: "team-packs", name: "Team packs", what: "A livery plus more: suits, helmets, teamwear, garage, logos, team name" },
  { id: "driver-packs", name: "Driver packs", what: "Suits, gloves, helmets for drivers" },
  { id: "my-team", name: "My Team", what: "Made for My Team: liveries, packs, parts, sponsors" },
  { id: "handling-sounds", name: "Handling, physics and sounds", what: "How a car drives, breaks or sounds" },
  { id: "models-parts", name: "Car models and parts", what: "3D models, safety cars, wings, halos, steering wheels" },
  { id: "misc", name: "Misc", what: "Fits nowhere else. Never together with another one" },
];

export const subcategoriesOf = (addon: any) => SUBCATEGORIES.filter((s) => addon.subcategories?.includes(s.id));

export const SORTS = [
  { id: "stars", text: "Stars" },
  { id: "downloads", text: "Downloads" },
  { id: "updated", text: "Updated" },
  { id: "new", text: "New" },
  { id: "name", text: "Name" },
];

const known = new Set(CATEGORIES.map((c) => c.id));

export function categoryOf(addon: any) {
  const named = (addon.category ?? "other").toLowerCase();
  const id = named === "liveries" ? "cars" : named;
  return known.has(id) ? id : "other";
}

export const tintOf = (addon: any) => CATEGORIES.find((c) => c.id === categoryOf(addon))!.tint;

export const listAddons = (game: string): Promise<any[]> =>
  read(`/v1/addons?game=${game}`).then((d) => d.addons.filter((a: any) => !a.unlisted && a.latest));

const by: Record<string, (a: any, b: any) => number> = {
  stars: (a, b) => b.stars - a.stars || b.downloads - a.downloads,
  downloads: (a, b) => b.downloads - a.downloads,
  updated: (a, b) => b.updated_at.localeCompare(a.updated_at),
  new: (a, b) => b.created_at.localeCompare(a.created_at),
  name: (a, b) => a.name.localeCompare(b.name),
};

export const sorted = (addons: any[], sort: string) => [...addons].sort(by[sort] ?? by.stars);

export const number = (n: number) => (n ?? 0).toLocaleString("en-AU");

export function short(n: number) {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  return n >= 1_000 ? `${(n / 1_000).toFixed(n >= 10_000 ? 0 : 1)}k` : `${n ?? 0}`;
}

export const fileSize = (n: number) => (n >= 1 << 30 ? `${(n / 2 ** 30).toFixed(1)} GB` : n >= 1 << 20 ? `${(n / 2 ** 20).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1024))} KB`);
