import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { defineLoader } from "vitepress";

// The home page's numbers and addon list come from the public launcher API when the site builds. The fallback is a
// snapshot for builds that can't reach it. A production build saves the icons it shows into the cache folder, and
// config.ts copies them next to the page, so visitors never load them from the API.

const API = "https://api.f1.swofty.net";
const iconFolder = fileURLToPath(new URL("../cache/home-icons", import.meta.url));

export interface HomeAddon {
  id: string;
  name: string;
  author: string;
  category: string;
  summary: string;
  version: string;
  downloads: number;
  stars: number;
  icon: string;
  people?: { id: string; name: string; avatar: string | null }[];
}

export interface HomeData {
  version: string;
  players: { online: number; day: number; week: number; month: number; quarter: number; trend: number[] };
  addons: {
    total: number;
    creators: number;
    downloads: number;
    stars: number;
    categories: { id: string; name: string; count: number }[];
    top: HomeAddon[];
    picks: Record<string, HomeAddon>;
  };
  timeTrial: { laps: number; boards: number };
}

declare const data: HomeData;
export { data };

const CATEGORY_NAMES: Record<string, string> = {
  seasons: "Seasons",
  tracks: "Tracks",
  cars: "Cars",
  career: "Career",
  ai: "AI",
  gameplay: "Gameplay",
  shaders: "Shaders",
  utility: "Utility",
  performance: "Performance",
  helmets: "Helmets",
};

const PICKS = [
  "swofty.f1-broadcast-overlay",
  "swofty.swofty-seasons-progressive",
  "swofty.career-editor",
  "swofty.swofty-seasons-2010",
  "kizi.ai-tweaks",
  "kizi.ai-driver-behaviour",
  "jonno.team-orders",
  "nick.terminal-damage-probe",
];

function pick(
  id: string,
  name: string,
  author: string,
  category: string,
  version: string,
  downloads: number,
  stars: number,
  summary: string,
): HomeAddon {
  return { id, name, author, category, version, downloads, stars, summary, icon: `${API}/v1/addons/${id}/icon` };
}

const FALLBACK_PICKS = [
  pick("swofty.f1-broadcast-overlay", "F1 Broadcast Overlay", "Swofty", "utility", "0.1.82", 58130, 190, "Broadcast graphics in place of the game's race HUD: timing tower, speed dial, track map, race control and the race cards."),
  pick("swofty.swofty-seasons-progressive", "Progressive Career", "Swofty", "career", "0.12.6", 113015, 308, "A career on the Swofty Seasons that starts in any season from 2008 to 2025, as a driver or in My Team."),
  pick("swofty.career-editor", "Career Mode Editor", "Swofty", "career", "0.4.16", 138603, 232, "Edit a running career from the launcher: cash, resource points, R&D, driver ratings, the calendar and the weather."),
  pick("swofty.swofty-seasons-2010", "SWOFTY 2010", "Swofty", "seasons", "1.0.23", 85058, 84, "Twelve teams and twenty-four drivers from 2010, with V8 cars, their own engine, gearbox, handling and engine sounds."),
  pick("kizi.ai-tweaks", "Contact Physics", "Kizi", "cars", "1.4.2", 162308, 288, "What happens to a car in contact: rigid body mass, inertia, bounce, friction and rubbing tyres."),
  pick("kizi.ai-driver-behaviour", "AI Driver Behaviour", "Kizi", "ai", "0.4.5", 77292, 180, "How AI drivers race and drive: racing intensity, a style per driver, how often they spin."),
  pick("jonno.team-orders", "Team Orders", "Jonno", "ai", "0.2.7", 68482, 225, "Give your AI teammate radio orders: box, stay out, let you through, hold, defend, push or save tyres."),
  pick("nick.terminal-damage-probe", "Terminal Damage", "nyannoying", "utility", "0.76.4", 74289, 164, "A broken car is no longer taken away: limp on, pull over or bring it in."),
];

const FALLBACK: HomeData = {
  version: "1.11.8",
  players: { online: 1152, day: 13317, week: 28541, month: 52413, quarter: 73967, trend: [] },
  addons: {
    total: 233,
    creators: 53,
    downloads: 4338263,
    stars: 13419,
    categories: [
      { id: "utility", name: "Utility", count: 51 },
      { id: "cars", name: "Cars", count: 50 },
      { id: "tracks", name: "Tracks", count: 35 },
      { id: "seasons", name: "Seasons", count: 22 },
      { id: "career", name: "Career", count: 21 },
      { id: "ai", name: "AI", count: 14 },
      { id: "gameplay", name: "Gameplay", count: 13 },
      { id: "shaders", name: "Shaders", count: 7 },
    ],
    top: FALLBACK_PICKS,
    picks: Object.fromEntries(FALLBACK_PICKS.map((a) => [a.id, a])),
  },
  timeTrial: { laps: 33726, boards: 1561 },
};

async function get<T>(path: string): Promise<T | null> {
  try {
    const res = await fetch(`${API}${path}`, { signal: AbortSignal.timeout(20_000) });
    return res.ok ? ((await res.json()) as T) : null;
  } catch {
    return null;
  }
}

type RawAddon = {
  id: string;
  name: string;
  author?: string;
  category?: string | null;
  summary?: string;
  unlisted?: boolean;
  downloads?: number;
  stars?: number;
  icon?: string;
  latest?: { version?: string };
  publisher?: { name?: string };
  publishers?: { id: string; name: string; avatar: string | null }[];
};

type RawStats = {
  online?: { total?: number };
  active?: { "24h"?: number; "7d"?: number };
  platforms?: { active?: Record<string, Record<string, number>> };
  series?: { versions?: string[] };
  daily?: { day: string; installs: number }[];
};

type RawBoard = { tracks: { laps: number }[] };

function sum(values?: Record<string, number>) {
  return Object.values(values ?? {}).reduce((a, b) => a + b, 0);
}

function shape(a: RawAddon): HomeAddon {
  const category = (a.category ?? "other").toLowerCase();
  return {
    id: a.id,
    name: a.name,
    author: a.author ?? a.publisher?.name ?? "",
    category: category === "liveries" ? "cars" : category,
    summary: a.summary ?? "",
    version: a.latest?.version ?? "",
    downloads: a.downloads ?? 0,
    stars: a.stars ?? 0,
    icon: a.icon ?? `${API}/v1/addons/${a.id}/icon`,
    ...((a.publishers?.length ?? 0) > 1 ? { people: a.publishers!.map((p) => ({ id: p.id, name: p.name, avatar: p.avatar })) } : {}),
  };
}

function popular(all: HomeAddon[], count: number) {
  const perCategory = new Map<string, number>();
  const out: HomeAddon[] = [];
  for (const a of [...all].sort((x, y) => y.downloads - x.downloads)) {
    const seen = perCategory.get(a.category) ?? 0;
    if (seen >= 3) continue;
    perCategory.set(a.category, seen + 1);
    out.push(a);
    if (out.length === count) break;
  }
  return out;
}

async function saveFace(person: NonNullable<HomeAddon["people"]>[number]) {
  if (!person.avatar) return;
  try {
    const res = await fetch(person.avatar, { signal: AbortSignal.timeout(20_000) });
    if (!res.ok) throw new Error(`${res.status}`);
    const file = `face-${person.id.replace(/[^a-z0-9_-]/gi, "")}.png`;
    writeFileSync(join(iconFolder, file), Buffer.from(await res.arrayBuffer()));
    person.avatar = `/home-icons/${file}`;
  } catch {
    person.avatar = null;
  }
}

async function saveIcons(addons: HomeAddon[]) {
  mkdirSync(iconFolder, { recursive: true });
  await Promise.all(addons.flatMap((a) => a.people ?? []).map(saveFace));
  await Promise.all(
    addons.map(async (a) => {
      try {
        const res = await fetch(a.icon, { signal: AbortSignal.timeout(20_000) });
        if (!res.ok) return;
        const file = `${a.id}.png`;
        writeFileSync(join(iconFolder, file), Buffer.from(await res.arrayBuffer()));
        a.icon = `/home-icons/${file}`;
      } catch {}
    }),
  );
}

export default defineLoader({
  async load(): Promise<HomeData> {
    const [stats, registry, boards] = await Promise.all([
      get<RawStats>("/v1/stats?range=24h"),
      get<{ addons: RawAddon[] }>("/v1/addons"),
      get<RawBoard[]>("/v1/tt/boards"),
    ]);

    const out: HomeData = structuredClone(FALLBACK);

    if (stats?.active?.["24h"]) {
      const active = stats.platforms?.active ?? {};
      out.players = {
        online: stats.online?.total ?? out.players.online,
        day: stats.active["24h"],
        week: stats.active["7d"] ?? out.players.week,
        month: sum(active["30d"]) || out.players.month,
        quarter: sum(active["90d"]) || out.players.quarter,
        trend: (stats.daily ?? []).slice(0, -1).map((d) => d.installs),
      };
    }
    if (stats?.series?.versions?.[0]) out.version = stats.series.versions[0];

    if (registry?.addons?.length) {
      const listed = registry.addons.filter((a) => !a.unlisted).map(shape);
      const counts = new Map<string, number>();
      for (const a of listed) counts.set(a.category, (counts.get(a.category) ?? 0) + 1);
      out.addons = {
        total: listed.length,
        creators: new Set(
          registry.addons
            .filter((a) => !a.unlisted)
            .flatMap((a) => (a.publishers?.length ? a.publishers.map((p) => p.id) : [shape(a).author.toLowerCase()])),
        ).size,
        downloads: listed.reduce((n, a) => n + a.downloads, 0),
        stars: listed.reduce((n, a) => n + a.stars, 0),
        categories: [...counts]
          .filter(([id]) => CATEGORY_NAMES[id])
          .map(([id, count]) => ({ id, name: CATEGORY_NAMES[id], count }))
          .sort((a, b) => b.count - a.count),
        top: popular(listed, 18),
        picks: {
          ...out.addons.picks,
          ...Object.fromEntries(listed.filter((a) => PICKS.includes(a.id)).map((a) => [a.id, a])),
        },
      };
      if (process.env.NODE_ENV === "production") {
        const shown = new Map<string, HomeAddon>();
        for (const a of [...out.addons.top, ...Object.values(out.addons.picks)]) shown.set(a.id, a);
        await saveIcons([...shown.values()]);
      }
    }

    if (boards?.length) {
      out.timeTrial = {
        laps: boards.reduce((n, c) => n + c.tracks.reduce((m, t) => m + t.laps, 0), 0),
        boards: boards.reduce((n, c) => n + c.tracks.length, 0),
      };
    }

    return out;
  },
});
