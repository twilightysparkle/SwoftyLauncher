<script setup>
import { computed, onMounted } from "vue";
import InvitePeople from "./components/InvitePeople.vue";
import OpenInvites from "./components/OpenInvites.vue";
import PersonRow from "./components/PersonRow.vue";
import { usePeople } from "./composables/usePeople.js";
import { Icon } from "./parts.js";
import { date } from "./format.js";
import { ROLE } from "./people.js";

const props = defineProps({
  addon: { type: Object, required: true },
  me: { type: Object, required: true },
  call: { type: Function, required: true },
  changed: { type: Function, required: true },
  left: { type: Function, required: true },
  lost: { type: Function, required: true },
});

const base = () => `/v1/addons/${encodeURIComponent(props.addon.id)}/publishers`;
const people = usePeople({
  call: props.call,
  me: () => props.me,
  endpoints: {
    view: base,
    invites: () => `${base()}/invites`,
    invite: (id) => `${base()}/invites/${encodeURIComponent(id)}`,
    member: (id) => `${base()}/${encodeURIComponent(id)}`,
  },
  listed: (data) => data.publishers,
  yourself: "That's you. You're already a publisher of this addon.",
  nobody:
    "Nobody was found by that Discord username, Swofty handle or user id. They need to sign in once on the Publish page, then you can invite them.",
  onChanged: (view) => props.changed(props.addon, view),
  onLeft: () => props.left(props.addon),
  onGone: () => props.lost(props.addon),
});
const { data, loadError, refusal, done, busy, heading, problem, load, invite, removeMember, takeBack } = people;

const closed = computed(() => {
  if (props.addon.unlisted_by === "swofty") return "Swofty unlisted this addon, so nobody can be invited to it.";
  if (data.value.publishers.length >= data.value.max) return `All ${data.value.max} places are taken.`;
  if (data.value.invites.length) return "Open invitations hold the remaining places. Take one back to invite someone else.";
  return "Nobody can be invited to this addon right now.";
});
const alone = computed(() => data.value?.publishers.length === 1);

function remove(p) {
  if (
    !window.confirm(
      `Remove ${p.name} as a publisher of ${props.addon.name}? They lose all rights to it at once, and invitations they sent for it are taken back. Versions they published stay, with their name in the version history.`,
    )
  )
    return;
  removeMember(p.id, `Removed ${p.name}.`);
}

function leave() {
  if (
    !window.confirm(
      `Leave ${props.addon.name}? You lose all rights to it at once, invitations you sent for it are taken back, and someone has to invite you again. Versions you published stay, with your name in the version history.`,
    )
  )
    return;
  removeMember("me", `You left ${props.addon.name}.`);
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
        <PersonRow v-for="p in data.publishers" :key="p.id" :user="p">
          <span class="pub-person-note">
            <template v-if="p.kind === 'group'">Publisher account · </template><template v-if="p.original">Original publisher · </template><template v-if="p.id === me.user.id">You · </template>Publisher since {{ date(p.joined_at) }}
          </span>
          <template #action>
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
          </template>
        </PersonRow>
      </ul>
      <p v-if="alone && !data.can_leave && data.publishers[0].id === me.user.id" class="pub-hint">You're the only publisher, so you can't leave.</p>
      <p v-else-if="data.publishers.some((p) => p.original && !p.can_remove && p.id !== me.user.id)" class="pub-hint">
        The original publisher can't be removed. Only they can leave.
      </p>

      <OpenInvites :invites="data.invites" :me="me.user.id" :busy="busy" @take-back="takeBack" />
      <template v-if="data.can_invite && data.can_add?.length">
        <h3 class="pub-people-sub">Add your own</h3>
        <ul class="pub-people-list">
          <PersonRow v-for="u in data.can_add" :key="u.id" :user="u">
            <span class="pub-person-note">{{ u.kind === "group" ? "Publisher account" : "You" }}</span>
            <template #action>
              <button type="button" class="pub-btn pub-btn--small" :disabled="busy" :aria-label="`Add ${u.name}`" @click="invite(u)">Add</button>
            </template>
          </PersonRow>
        </ul>
      </template>
      <InvitePeople
        :people="people"
        title="Invite a co-publisher"
        :closed="data.can_invite ? '' : closed"
        label="Discord username, Swofty handle, user id or publisher name"
        :hint="`Type it exactly. They have to accept, and they need the ${ROLE} to do that. A publisher joins when one of its members accepts.`"
      />
    </template>
  </section>
</template>
