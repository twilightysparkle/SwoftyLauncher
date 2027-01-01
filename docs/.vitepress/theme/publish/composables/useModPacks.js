import { computed, ref } from "vue";
import { PACK_GAME, loadModPacks } from "../modpacksApi.js";

export function useModPacks({ call, game, acting }) {
  const packs = ref(null);
  const has = computed(() => !acting.isGroup.value && game.value === PACK_GAME && Boolean(packs.value?.may || packs.value?.packs.length));

  async function reload() {
    if (acting.isGroup.value) return;
    const next = await loadModPacks(call);
    if (next.error && packs.value && !packs.value.error) return;
    packs.value = next;
  }

  function clear() {
    packs.value = null;
  }

  return { packs, has, reload, clear };
}
