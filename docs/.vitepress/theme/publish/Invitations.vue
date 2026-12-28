<script setup>
import { nextTick, onMounted, ref, watch } from "vue";
import Faces from "../site/Faces.vue";
import { Icon, dayFormat } from "./parts.js";
import { gameName } from "./games.js";
import { ROLE, sentence } from "./people.js";

const props = defineProps({
  call: { type: Function, required: true },
  target: { type: Boolean, default: false },
  accepted: { type: Function, required: true },
});

const invites = ref([]);
const loaded = ref(false);
const busy = ref(false);
const done = ref(null);
const refusal = ref("");
const heading = ref(null);

const day = (iso) => {
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? iso : dayFormat.format(d);
};

async function load() {
  try {
    invites.value = (await props.call("/v1/me/publisher-invites")).invites ?? [];
  } catch (e) {
    if (e.status !== 404 && e.status !== 401) refusal.value = sentence(e);
  }
  loaded.value = true;
}

async function show() {
  if (!props.target || !loaded.value) return;
  await nextTick();
  heading.value?.scrollIntoView({ block: "center" });
  heading.value?.focus({ preventScroll: true });
}

async function answer(invite, accept) {
  if (busy.value) return;
  busy.value = true;
  refusal.value = "";
  done.value = null;
  try {
    await props.call(`/v1/publisher-invites/${encodeURIComponent(invite.id)}/${accept ? "accept" : "decline"}`, { method: "POST" });
    invites.value = invites.value.filter((i) => i.id !== invite.id);
    done.value = { accept, addon: invite.addon };
    if (accept) props.accepted(invite);
  } catch (e) {
    refusal.value = sentence(e);
    await load();
  } finally {
    busy.value = false;
  }
  await nextTick();
  heading.value?.focus();
}

watch(
  () => props.target,
  async (target) => {
    if (!target) return;
    done.value = null;
    refusal.value = "";
    await load();
    show();
  },
);
onMounted(async () => {
  await load();
  show();
});
</script>

<template>
  <section
    v-if="invites.length || done || refusal || (target && loaded)"
    id="invitations"
    class="pub-people pub-invitations"
    aria-labelledby="invitations-title"
  >
    <h2 id="invitations-title" ref="heading" class="dash-card-title" tabindex="-1">Invitations</h2>
    <p class="pub-people-done" role="status">
      <template v-if="done?.accept">
        You're now a publisher of {{ done.addon.name }}. <a :href="`#addon/${done.addon.id}/publishers`">See its publishers</a>.
      </template>
      <template v-else-if="done">You declined the invitation to {{ done.addon.name }}.</template>
    </p>
    <p v-if="refusal" class="pub-error" role="alert"><Icon name="alert" /><span>{{ refusal }}</span></p>
    <p v-if="!invites.length && !done" class="pub-hint">
      You have no open invitations. One may have run out or been taken back.
    </p>
    <ul v-if="invites.length" class="pub-people-list">
      <li v-for="i in invites" :key="i.id">
        <img v-if="i.addon.icon" class="pub-invite-icon" :src="i.addon.icon" alt="" width="48" height="48" />
        <span v-else class="pub-invite-icon pub-addon-icon--blank" aria-hidden="true"><Icon name="box" /></span>
        <span class="pub-person">
          <strong>{{ i.addon.name }}</strong>
          <span class="pub-person-by">
            <Faces :people="[i.by]" :size="20" />
            <span>{{ i.by.name }} invited you to publish it with them.</span>
          </span>
          <span class="pub-person-note">{{ gameName(i.addon.game) }} · open until {{ day(i.expires_at) }}</span>
          <span v-if="!i.can_accept" :id="`role-${i.id}`" class="pub-person-warn">Accepting needs the {{ ROLE }}.</span>
        </span>
        <span class="pub-invite-actions">
          <button
            type="button"
            class="pub-btn pub-btn--small pub-btn--primary"
            :disabled="busy || !i.can_accept"
            :aria-label="`Accept the invitation to ${i.addon.name}`"
            :aria-describedby="i.can_accept ? undefined : `role-${i.id}`"
            @click="answer(i, true)"
          >
            Accept
          </button>
          <button
            type="button"
            class="pub-btn pub-btn--small"
            :disabled="busy"
            :aria-label="`Decline the invitation to ${i.addon.name}`"
            @click="answer(i, false)"
          >
            Decline
          </button>
        </span>
      </li>
    </ul>
  </section>
</template>
