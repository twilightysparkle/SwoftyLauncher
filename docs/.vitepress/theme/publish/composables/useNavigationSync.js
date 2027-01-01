import { watch } from "vue";
import { addonGame } from "../games.js";
import { readRoute } from "./useHashRoute.js";

const VIEW_TITLES = { overview: "Overview", addons: "Addons", publish: "Publish", profile: "Creator profile", modpacks: "Mod packs", members: "Members", "new-publisher": "Create a publisher" };

export function useNavigationSync({ route, game, store, browsing, session, leftAddon, acting }) {
  const showGameOf = (id) => {
    const found = store.addons.value.find((a) => a.id === id);
    if (found) game.value = addonGame(found);
  };

  function followHash() {
    const next = readRoute();
    const moved = next.view !== route.view || next.id !== route.id;
    Object.assign(route, next);
    if (moved && next.view !== "addons") leftAddon.note.value = "";
    if (next.view === "addon") showGameOf(next.id);
    if (moved) window.scrollTo({ top: 0 });
  }

  watch(
    () => [route.view, browsing.addon.value?.name, session.state.value, acting.isGroup.value],
    () => {
      const titles = acting.isGroup.value ? { ...VIEW_TITLES, profile: "Publisher profile" } : VIEW_TITLES;
      const name = route.view === "addon" ? (browsing.addon.value?.name ?? route.id) : titles[route.view];
      document.title =
        session.state.value === "ready" && session.me.value?.publisher
          ? `${name} · Publishing · Swofty Launcher`
          : "Publishing · Swofty Launcher";
    },
    { immediate: true },
  );

  watch(store.loading, (busy, was) => {
    if (!was || busy || route.view !== "addon" || browsing.addon.value) return;
    showGameOf(route.id);
  });

  watch(game, (g) => {
    if (route.view === "addon") {
      const found = store.addons.value.find((a) => a.id === route.id);
      if (found && addonGame(found) !== g) window.location.hash = "addons";
    }
  });

  watch(
    () => [session.state.value, session.copublish.value, route.tab],
    () => {
      if (session.state.value === "ready" && !session.copublish.value && route.tab === "publishers") route.tab = "overview";
    },
  );

  return { followHash };
}
