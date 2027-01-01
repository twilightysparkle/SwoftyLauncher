<script setup>
import { computed, onMounted } from "vue";
import InvitePeople from "../components/InvitePeople.vue";
import OpenInvites from "../components/OpenInvites.vue";
import PersonRow from "../components/PersonRow.vue";
import { usePeople } from "../composables/usePeople.js";
import { usePublish } from "../composables/context.js";
import { Icon } from "../parts.js";
import { date } from "../format.js";
import { leaveQuestion } from "../people.js";

const { call, account, acting } = usePublish();
const { me } = account;
const group = acting.id.value;
const name = acting.name.value;
const base = `/v1/groups/${encodeURIComponent(group)}`;

const people = usePeople({
  call,
  me: () => me.value,
  endpoints: {
    view: () => base,
    invites: () => `${base}/invites`,
    invite: (id) => `${base}/invites/${encodeURIComponent(id)}`,
    member: (id) => `${base}/members/${encodeURIComponent(id)}`,
  },
  listed: (data) => data.members,
  offered: (u) => u.kind !== "group",
  yourself: "That's you. You're already a member.",
  nobody:
    "Nobody was found by that Discord username, Swofty handle or user id. They need to sign in once on the Publish page, then you can invite them.",
  onChanged: () => {},
  onLeft: () => acting.lost(`You left ${name}.`),
  onGone: () => acting.lost(`You're no longer a member of ${name}.`),
});
const { data, loadError, refusal, done, busy, heading, problem, load, removeMember, takeBack } = people;

const closed = computed(() => {
  if (data.value.members.length >= data.value.max) return `All ${data.value.max} places are taken.`;
  if (data.value.invites.length) return "Open invitations hold the remaining places. Take one back to invite someone else.";
  return "Nobody can be invited right now.";
});

function remove(p) {
  if (!window.confirm(`Remove ${p.name} from ${name}? They lose all rights to its addons at once. Versions they published stay.`))
    return;
  removeMember(p.id, `Removed ${p.name}.`);
}

function leave() {
  if (!window.confirm(leaveQuestion(name))) return;
  removeMember("me", `You left ${name}.`);
}

onMounted(load);
</script>

<template>
  <section class="pub-people" aria-labelledby="members-title">
    <p v-if="loadError && !data" class="pub-error" role="alert"><Icon name="alert" /><span>{{ loadError }}</span></p>
    <p v-else-if="!data" class="pub-quiet">Loading members...</p>
    <template v-if="data">
      <div class="pub-people-head">
        <h1 id="members-title" ref="heading" class="dash-title" tabindex="-1">Members</h1>
        <span class="pub-people-count">{{ data.members.length }} of {{ data.max }}</span>
      </div>
      <p class="pub-hint">
        Everyone here can publish and edit the addons of {{ name }} and invite others. Only the owner can remove members.
        Downloads and stars count for {{ name }}, not for its members.
      </p>
      <p class="pub-people-done" role="status">{{ done }}</p>
      <p v-if="refusal" ref="problem" class="pub-error" role="alert" tabindex="-1"><Icon name="alert" /><span>{{ refusal }}</span></p>

      <ul class="pub-people-list">
        <PersonRow v-for="p in data.members" :key="p.id" :user="p">
          <span class="pub-person-note">
            <template v-if="p.owner">Owner · </template><template v-if="p.id === me.user.id">You · </template>Member since {{ date(p.joined_at) }}
          </span>
          <template #action>
            <button
              v-if="p.id === me.user.id && data.can_leave"
              type="button"
              class="pub-btn pub-btn--small"
              :disabled="busy"
              :aria-label="`Leave ${name}`"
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

      <OpenInvites :invites="data.invites" :me="me.user.id" :busy="busy" @take-back="takeBack" />
      <InvitePeople :people="people" title="Invite a member" :closed="data.can_invite ? '' : closed" />
    </template>
  </section>
</template>
