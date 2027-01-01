import { computed, ref } from "vue";

const PARAM = "as";
const KEY = "swofty-publish-as";

function remembered() {
  const fromUrl = new URL(window.location.href).searchParams.get(PARAM);
  if (fromUrl) return fromUrl;
  try {
    return localStorage.getItem(KEY);
  } catch {
    return null;
  }
}

export function useActingProfile({ me, call, unsaved, reset, reload }) {
  const chosen = ref(remembered());
  const notice = ref("");
  const switching = ref(false);
  let ticket = 0;

  const person = computed(() => me.value?.user.id ?? "");
  const profile = computed(() => me.value?.acting ?? null);
  const id = computed(() => profile.value?.id ?? person.value);
  const isGroup = computed(() => profile.value?.kind === "group");
  const name = computed(() => profile.value?.name ?? me.value?.user.name ?? "");
  const profiles = computed(() => me.value?.profiles ?? []);

  function choose(next) {
    chosen.value = next && next !== person.value ? next : null;
    const url = new URL(window.location.href);
    if (chosen.value) url.searchParams.set(PARAM, chosen.value);
    else url.searchParams.delete(PARAM);
    history.replaceState(history.state, "", url);
    try {
      if (chosen.value) localStorage.setItem(KEY, chosen.value);
      else localStorage.removeItem(KEY);
    } catch {}
  }

  const naming = (base, who) => (who ? `${base}${base.includes("?") ? "&" : "?"}${PARAM}=${encodeURIComponent(who)}` : base);
  const path = (base) => naming(base, chosen.value);
  const publishPath = (base) => naming(base, profiles.value.length ? id.value : null);

  const abandon = () => ticket++;

  async function fetchMe() {
    const mine = ++ticket;
    let out;
    try {
      out = await call(path("/v1/me"));
    } catch (e) {
      if (mine !== ticket) return null;
      if (!chosen.value || e.body?.code !== "not_a_member") throw e;
      choose(null);
      notice.value = "You're not a member of that publisher any more. You're publishing as yourself.";
      out = await call("/v1/me");
    }
    if (mine !== ticket) return null;
    choose(out.acting?.kind === "group" ? out.acting.id : null);
    return out;
  }

  const mayLeave = () => !unsaved() || window.confirm("Switch publisher and lose your unsaved changes?");

  async function move(next, stay = false) {
    switching.value = true;
    choose(next);
    reset({ stay });
    try {
      await reload();
    } finally {
      switching.value = false;
    }
  }

  async function switchTo(next, { confirmed = false, stay = false } = {}) {
    if (next === id.value) return true;
    if (!confirmed && !mayLeave()) return false;
    notice.value = "";
    await move(next, stay);
    return true;
  }

  async function lost(said) {
    if (!chosen.value || switching.value) return;
    notice.value = said;
    await move(null);
  }

  function refused(requested) {
    if (requested.startsWith("/v1/me?") || requested === "/v1/me") return;
    lost("You're not a member of that publisher any more. You're publishing as yourself.");
  }

  function update(changes) {
    if (!profile.value) return;
    Object.assign(profile.value, changes);
    const listed = profiles.value.find((p) => p.id === profile.value.id);
    if (listed) Object.assign(listed, changes);
  }

  return {
    id, isGroup, name, profile, profiles, notice, switching,
    path, publishPath, fetchMe, abandon, mayLeave, switchTo, lost, refused, update,
  };
}
