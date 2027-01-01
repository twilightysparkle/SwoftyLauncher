import { computed, reactive, ref } from "vue";
import { addonGame, GAMES } from "../games.js";
import { VERSIONS_SHOWN } from "../parts.js";
import { statusOf } from "../format.js";

export const SORTS = {
  updated: (a, b) => (b.latest?.published_at ?? b.updated_at ?? "").localeCompare(a.latest?.published_at ?? a.updated_at ?? ""),
  recent: (a, b) => (b.downloads_30d ?? 0) - (a.downloads_30d ?? 0),
  downloads: (a, b) => (b.downloads ?? 0) - (a.downloads ?? 0),
  stars: (a, b) => (b.stars ?? 0) - (a.stars ?? 0),
  name: (a, b) => a.name.localeCompare(b.name),
};

export function useAddonBrowsing({ game, store, route }) {
  const query = ref("");
  const sort = ref("updated");
  const allVersions = reactive({});

  const listed = computed(() => {
    const q = query.value.trim().toLowerCase();
    const all = store.gameAddons.value;
    const list = q ? all.filter((a) => a.name.toLowerCase().includes(q) || a.id.toLowerCase().includes(q)) : [...all];
    return list.sort(SORTS[sort.value] ?? SORTS.updated);
  });

  const addon = computed(() =>
    route.view === "addon" ? (store.gameAddons.value.find((a) => a.id === route.id) ?? null) : null,
  );

  const elsewhere = computed(() =>
    Object.values(GAMES)
      .filter((g) => g.id !== game.value)
      .map((g) => ({ id: g.id, name: g.name, count: store.addons.value.filter((a) => addonGame(a) === g.id).length }))
      .filter((g) => g.count > 0),
  );

  function shownVersions(a) {
    if (allVersions[a.id] || a.versions.length <= VERSIONS_SHOWN) return a.versions;
    return a.versions.filter((v, i) => i < VERSIONS_SHOWN || statusOf(v) !== "approved");
  }

  const hiddenVersions = (a) => a.versions.length - shownVersions(a).length;

  return { query, sort, allVersions, listed, addon, elsewhere, shownVersions, hiddenVersions };
}
