import { reactive } from "vue";
import { json, message } from "./registry.js";
import { any, forget } from "./state.js";

export function useAvailability({ call, store }) {
  const yanking = reactive({});
  const listing = reactive({});

  async function setYanked(addon, v, yanked) {
    const key = `${addon.id}@${v.version}`;
    yanking[key] = true;
    store.errors[addon.id] = "";
    try {
      await call(
        `/v1/addons/${encodeURIComponent(addon.id)}/versions/${encodeURIComponent(v.version)}/yank`,
        json({ yanked }),
      );
      await store.refresh(addon.id);
    } catch (e) {
      store.errors[addon.id] = message(e);
    } finally {
      yanking[key] = false;
    }
  }

  async function setUnlisted(addon, unlisted) {
    listing[addon.id] = true;
    store.errors[addon.id] = "";
    try {
      store.upsert(await call(`/v1/addons/${encodeURIComponent(addon.id)}`, json({ unlisted }, "PATCH")));
    } catch (e) {
      store.errors[addon.id] = message(e);
    } finally {
      listing[addon.id] = false;
    }
  }

  const busy = () => any(yanking) || any(listing);
  const clear = () => forget(yanking, listing);

  return { yanking, listing, setYanked, setUnlisted, busy, clear };
}
