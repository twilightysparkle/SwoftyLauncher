import { nextTick, ref } from "vue";
import { readRoute } from "./useHashRoute.js";

export function useLeftAddon({ route, me, store, totals, reloadMine, acting }) {
  const note = ref("");
  const addonsTitle = ref(null);

  async function drop(gone, said) {
    store.remove(gone.id);
    totals.load();
    const here = route.view === "addon" && route.id === gone.id;
    if (here || route.view === "addons") note.value = said;
    if (!here) return;
    window.location.hash = "addons";
    Object.assign(route, readRoute());
    await nextTick();
    addonsTitle.value?.focus();
  }

  const noLonger = (gone) =>
    `${acting.isGroup.value ? `${acting.name.value} is` : "You're"} no longer a publisher of ${gone.name}.`;

  async function lost(gone) {
    await reloadMine();
    if (me.value && !me.value.addons.includes(gone.id)) await drop(gone, noLonger(gone));
  }

  async function left(gone) {
    if (!acting.isGroup.value) {
      await drop(gone, `You left ${gone.name}.`);
      return false;
    }
    await lost(gone);
    return Boolean(me.value?.addons.includes(gone.id));
  }

  async function changed(addon, view) {
    if (acting.isGroup.value && !view.publishers.some((p) => p.id === acting.id.value)) await drop(addon, noLonger(addon));
    else await store.refresh(addon.id).catch(() => {});
  }

  function clear() {
    note.value = "";
  }

  return { note, addonsTitle, left, lost, changed, clear };
}
