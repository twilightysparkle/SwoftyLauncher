import { ref } from "vue";
import { sentence } from "../people.js";

export function useInvites({ call, sources }) {
  const invites = ref([]);
  const loaded = ref(false);
  const busy = ref(false);
  const done = ref(null);
  const refusal = ref("");

  async function fetchFrom(source) {
    try {
      return ((await call(source.list)).invites ?? []).map(source.present);
    } catch (e) {
      if (e.status !== 404 && e.status !== 401) refusal.value = sentence(e);
      return invites.value.filter((i) => i.source === source.list);
    }
  }

  async function load() {
    invites.value = (await Promise.all(sources().map(fetchFrom))).flat();
    loaded.value = true;
  }

  async function answer(invite, accept) {
    if (busy.value) return false;
    busy.value = true;
    refusal.value = "";
    done.value = null;
    try {
      await call(`${invite.answers}/${encodeURIComponent(invite.id)}/${accept ? "accept" : "decline"}`, { method: "POST" });
      invites.value = invites.value.filter((i) => i.key !== invite.key);
      done.value = { accept, invite };
    } catch (e) {
      refusal.value = sentence(e);
      await load();
    } finally {
      busy.value = false;
    }
    return true;
  }

  return { invites, loaded, busy, done, refusal, load, answer };
}
