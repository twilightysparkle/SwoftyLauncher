<script>
const friendsOf = new Map();
</script>

<script setup>
import { computed, nextTick, onMounted, ref } from "vue";
import Faces from "../site/Faces.vue";
import { useLinks } from "../links";
import { Icon, dayFormat } from "./parts.js";
import { ROLE, sentence } from "./people.js";

const props = defineProps({
  addon: { type: Object, required: true },
  me: { type: Object, required: true },
  call: { type: Function, required: true },
  changed: { type: Function, required: true },
  left: { type: Function, required: true },
  lost: { type: Function, required: true },
});
const LOOKUP = "/v1/me/publisher-lookup";
const YOURSELF = "That's you. You're already a publisher of this addon.";
const NOBODY =
  "Nobody was found by that Discord username, Swofty handle or user id. They need to sign in once on the Publish page, then you can invite them.";
const { to } = useLinks();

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

const base = computed(() => `/v1/addons/${encodeURIComponent(props.addon.id)}/publishers`);
const closed = computed(() => {
  if (props.addon.unlisted_by === "swofty") return "Swofty unlisted this addon, so nobody can be invited to it.";
  if (data.value.publishers.length >= data.value.max) return `All ${data.value.max} places are taken.`;
  if (data.value.invites.length) return "Open invitations hold the remaining places. Take one back to invite someone else.";
  return "Nobody can be invited to this addon right now.";
});
const taken = computed(
  () => new Set([...(data.value?.publishers ?? []).map((p) => p.id), ...(data.value?.invites ?? []).map((i) => i.user.id)]),
);
const openFriends = computed(() => friends.value.filter((u) => !taken.value.has(u.id)));
const alone = computed(() => data.value?.publishers.length === 1);

const profile = (id) => `${to("/addons/")}?creator=${encodeURIComponent(id)}`;
const day = (iso) => {
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? iso : dayFormat.format(d);
};
const post = (body) => ({ method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });

async function load() {
  loadError.value = "";
  try {
    data.value = await props.call(base.value);
  } catch (e) {
    loadError.value = sentence(e);
    if (e.status === 403 || e.status === 404) {
      data.value = null;
      await props.lost(props.addon);
    }
    return;
  }
  await loadFriends();
}

async function loadFriends() {
  if (!data.value.can_invite) return;
  const mine = props.me.user.id;
  if (!friendsOf.has(mine)) friendsOf.set(mine, props.call(LOOKUP).then((out) => out.users ?? []));
  try {
    friends.value = await friendsOf.get(mine);
  } catch {
    friendsOf.delete(mine);
    friends.value = [];
  }
}

function isMe(text) {
  const own = [props.me.user.id, props.me.user.name, props.me.profile?.name, props.me.namespaces?.username];
  return own.some((name) => name?.toLowerCase() === text.replace(/^@/, "").toLowerCase());
}

async function act(run, said, focus, onRefusal = problem) {
  if (busy.value) return;
  const addon = props.addon;
  busy.value = true;
  refusal.value = "";
  done.value = "";
  try {
    const out = await run();
    if (out === null) {
      props.left(addon);
      return;
    }
    if (out) {
      data.value = out;
      done.value = said;
      props.changed(addon);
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

function send(user) {
  return props.call(`${base.value}/invites`, post({ to: user.id }));
}

function invite(user) {
  act(
    async () => {
      const out = await send(user);
      matches.value = [];
      query.value = "";
      return out;
    },
    `Invited ${user.name}. They have 14 days to accept.`,
    field,
    field,
  );
}

async function find() {
  const q = query.value.trim();
  if (!q || busy.value) return;
  matches.value = [];
  let found = null;
  let invited = "";
  await act(
    async () => {
      const all = (await props.call(`${LOOKUP}?q=${encodeURIComponent(q)}`)).users ?? [];
      const users = all.filter((u) => u.id !== props.me.user.id);
      if (!users.length) throw new Error(all.length || isMe(q) ? YOURSELF : NOBODY);
      if (users.length > 1) {
        found = users;
        return undefined;
      }
      invited = users[0].name;
      const out = await send(users[0]);
      query.value = "";
      return out;
    },
    "",
    field,
    field,
  );
  if (found) matches.value = found;
  else if (invited && !refusal.value) done.value = `Invited ${invited}. They have 14 days to accept.`;
}

function remove(p) {
  if (
    !window.confirm(
      `Remove ${p.name} as a publisher of ${props.addon.name}? They lose all rights to it at once, and invitations they sent for it are taken back. Versions they published stay, with their name in the version history.`,
    )
  )
    return;
  act(() => props.call(`${base.value}/${encodeURIComponent(p.id)}`, { method: "DELETE" }), `Removed ${p.name}.`, heading);
}

function leave() {
  if (
    !window.confirm(
      `Leave ${props.addon.name}? You lose all rights to it at once, invitations you sent for it are taken back, and someone has to invite you again. Versions you published stay, with your name in the version history.`,
    )
  )
    return;
  act(() => props.call(`${base.value}/me`, { method: "DELETE" }), `You left ${props.addon.name}.`, heading);
}

function takeBack(i) {
  act(
    () => props.call(`${base.value}/invites/${encodeURIComponent(i.id)}`, { method: "DELETE" }),
    `Took back the invitation to ${i.user.name}.`,
    heading,
  );
}

onMounted(load);
</script>

<template>
  <section class="pub-people" aria-labelledby="publishers-title">
    <p v-if="loadError && !data" class="pub-error" role="alert"><Icon name="alert" /><span>{{ loadError }}</span></p>
    <p v-else-if="!data" class="pub-quiet">Loading publishers...</p>
    <template v-if="data">
      <div class="pub-people-head">
        <h2 id="publishers-title" ref="heading" class="dash-card-title" tabindex="-1">Publishers</h2>
        <span class="pub-people-count">{{ data.publishers.length }} of {{ data.max }}</span>
      </div>
      <p class="pub-hint">
        Everyone here can publish versions, edit the addon, moderate its comments and invite or remove others. Downloads and
        stars count in full for each of them.
      </p>
      <p class="pub-people-done" role="status">{{ done }}</p>
      <p v-if="refusal" ref="problem" class="pub-error" role="alert" tabindex="-1"><Icon name="alert" /><span>{{ refusal }}</span></p>

      <ul class="pub-people-list">
        <li v-for="p in data.publishers" :key="p.id">
          <Faces :people="[p]" :size="40" />
          <span class="pub-person">
            <a :href="profile(p.id)">{{ p.name }}</a>
            <span class="pub-person-note">
              <template v-if="p.original">Original publisher · </template><template v-if="p.id === me.user.id">You · </template>Publisher since {{ day(p.joined_at) }}
            </span>
          </span>
          <button
            v-if="p.id === me.user.id && data.can_leave"
            type="button"
            class="pub-btn pub-btn--small"
            :disabled="busy"
            :aria-label="`Leave ${addon.name}`"
            @click="leave"
          >
            Leave
          </button>
          <button
            v-else-if="p.id !== me.user.id && p.can_remove"
            type="button"
            class="pub-btn pub-btn--small"
            :disabled="busy"
            :aria-label="`Remove ${p.name}`"
            @click="remove(p)"
          >
            Remove
          </button>
        </li>
      </ul>
      <p v-if="alone && !data.can_leave" class="pub-hint">You're the only publisher, so you can't leave.</p>
      <p v-else-if="data.publishers.some((p) => p.original && p.id !== me.user.id)" class="pub-hint">
        The original publisher can't be removed. Only they can leave.
      </p>

      <template v-if="data.invites.length">
        <h3 class="pub-people-sub">Open invitations</h3>
        <ul class="pub-people-list">
          <li v-for="i in data.invites" :key="i.id">
            <Faces :people="[i.user]" :size="40" />
            <span class="pub-person">
              <a :href="profile(i.user.id)">{{ i.user.name }}</a>
              <span class="pub-person-note">
                Invited by {{ i.by.id === me.user.id ? "you" : i.by.name }} · open until {{ day(i.expires_at) }}
              </span>
              <span v-if="!i.has_role" class="pub-person-warn">They need the {{ ROLE }} before they can accept.</span>
            </span>
            <button
              type="button"
              class="pub-btn pub-btn--small"
              :disabled="busy"
              :aria-label="`Take back the invitation to ${i.user.name}`"
              @click="takeBack(i)"
            >
              Take back
            </button>
          </li>
        </ul>
      </template>

      <h3 class="pub-people-sub">Invite a co-publisher</h3>
      <p v-if="!data.can_invite" class="pub-hint">{{ closed }}</p>
      <template v-else>
        <form class="pub-invite" @submit.prevent="find">
          <label class="pub-label" for="publisher-invite">Discord username, Swofty handle or user id</label>
          <p id="publisher-invite-hint" class="pub-hint">
            Type it exactly. They have to accept, and they need the {{ ROLE }} to do that.
          </p>
          <div class="pub-invite-row">
            <input
              id="publisher-invite"
              ref="field"
              v-model="query"
              class="pub-input"
              type="text"
              autocomplete="off"
              autocapitalize="off"
              spellcheck="false"
              aria-describedby="publisher-invite-hint"
              @input="refusal = ''"
            />
            <button type="submit" class="pub-btn pub-btn--primary" :disabled="busy || !query.trim()">Invite</button>
          </div>
        </form>
        <template v-if="matches.length">
          <p class="pub-hint" role="status">More than one account matches. Pick who to invite.</p>
          <ul class="pub-people-list">
            <li v-for="u in matches" :key="u.id">
              <Faces :people="[u]" :size="40" />
              <span class="pub-person"><a :href="profile(u.id)">{{ u.name }}</a><span class="pub-person-note">{{ u.handle ? "@" + u.handle : u.id }}</span></span>
              <button type="button" class="pub-btn pub-btn--small" :disabled="busy" :aria-label="`Invite ${u.name}`" @click="invite(u)">Invite</button>
            </li>
          </ul>
        </template>
        <template v-if="openFriends.length">
          <h3 class="pub-people-sub">Your friends</h3>
          <ul class="pub-people-list pub-people-friends">
            <li v-for="u in openFriends" :key="u.id">
              <Faces :people="[u]" :size="32" />
              <span class="pub-person"><a :href="profile(u.id)">{{ u.name }}</a><span v-if="u.handle" class="pub-person-note">@{{ u.handle }}</span></span>
              <button type="button" class="pub-btn pub-btn--small" :disabled="busy" :aria-label="`Invite ${u.name}`" @click="invite(u)">Invite</button>
            </li>
          </ul>
        </template>
      </template>
    </template>
  </section>
</template>
