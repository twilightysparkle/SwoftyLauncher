import { computed, nextTick, ref } from "vue";
import { sentence } from "../people.js";
import { json } from "./registry.js";

const LOOKUP = "/v1/me/publisher-lookup";
const friendsOf = new Map();

export function usePeople({ call, me, endpoints, listed, offered = () => true, yourself, nobody, onChanged, onLeft, onGone }) {
  const data = ref(null);
  const loadError = ref("");
  const refusal = ref("");
  const done = ref("");
  const busy = ref(false);
  const query = ref("");
  const matches = ref([]);
  const friends = ref([]);
  const heading = ref(null);
  const problem = ref(null);
  const field = ref(null);

  const taken = computed(
    () => new Set([...(data.value ? listed(data.value) : []), ...(data.value?.invites ?? []).map((i) => i.user)].map((p) => p.id)),
  );
  const openFriends = computed(() => friends.value.filter((u) => !taken.value.has(u.id)));

  async function load() {
    loadError.value = "";
    try {
      data.value = await call(endpoints.view());
    } catch (e) {
      loadError.value = sentence(e);
      if (e.status === 403 || e.status === 404) {
        data.value = null;
        await onGone();
      }
      return;
    }
    await loadFriends();
  }

  async function loadFriends() {
    if (!data.value.can_invite) return;
    const mine = me().user.id;
    if (!friendsOf.has(mine)) friendsOf.set(mine, call(LOOKUP).then((out) => out.users ?? []));
    try {
      friends.value = (await friendsOf.get(mine)).filter(offered);
    } catch {
      friendsOf.delete(mine);
      friends.value = [];
    }
  }

  function isMe(text) {
    const { user, profiles, acting, profile, namespaces } = me();
    const asThemselves = acting?.kind === "group" ? [] : [profile?.name, namespaces?.username];
    const own = [user.id, user.name, profiles?.find((p) => p.id === user.id)?.name, ...asThemselves];
    return own.some((name) => name?.toLowerCase() === text.replace(/^@/, "").toLowerCase());
  }

  async function act(run, said, focus, onRefusal = problem) {
    if (busy.value) return;
    busy.value = true;
    refusal.value = "";
    done.value = "";
    try {
      const out = await run();
      if (out === null) {
        if (await onLeft()) {
          done.value = said;
          await load();
        }
        return;
      }
      if (out) {
        data.value = out;
        done.value = typeof said === "function" ? said(out) : said;
        onChanged(out);
        await loadFriends();
      }
    } catch (e) {
      refusal.value = sentence(e);
      await load();
    } finally {
      busy.value = false;
    }
    await nextTick();
    ((refusal.value ? onRefusal.value : focus?.value) ?? heading.value)?.focus();
  }

  const send = (user) => call(endpoints.invites(), json({ to: user.id }));

  const joined = (view, id) => Boolean(view && listed(view).some((p) => p.id === id));

  const invited = (user) => (out) => {
    if (joined(out, user.id)) return `Added ${user.name}.`;
    const who = user.kind === "group" ? "Any of its members has" : "They have";
    return `Invited ${user.name}. ${who} 14 days to accept.`;
  };

  function invite(user) {
    return act(
      async () => {
        const out = await send(user);
        matches.value = [];
        query.value = "";
        return out;
      },
      invited(user),
      field,
      field,
    );
  }

  async function find() {
    const q = query.value.trim();
    if (!q || busy.value) return;
    matches.value = [];
    let found = null;
    let only = null;
    await act(
      async () => {
        const all = ((await call(`${LOOKUP}?q=${encodeURIComponent(q)}`)).users ?? []).filter(offered);
        const here = joined(data.value, me().user.id);
        const users = all.filter((u) => !here || u.id !== me().user.id);
        if (!users.length) throw new Error(all.length || (here && isMe(q)) ? yourself : nobody);
        if (users.length > 1) {
          found = users;
          return undefined;
        }
        only = users[0];
        const out = await send(only);
        query.value = "";
        return out;
      },
      (out) => invited(only)(out),
      field,
      field,
    );
    if (found) matches.value = found;
  }

  const removeMember = (id, said) => act(() => call(endpoints.member(id), { method: "DELETE" }), said, heading);

  const takeBack = (i) =>
    act(() => call(endpoints.invite(i.id), { method: "DELETE" }), `Took back the invitation to ${i.user.name}.`, heading);

  return {
    data, loadError, refusal, done, busy, query, matches, openFriends, heading, problem, field,
    load, invite, find, removeMember, takeBack,
  };
}
