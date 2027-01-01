<script setup>
import { nextTick, onMounted, ref, watch } from "vue";
import InvitationRow from "./components/InvitationRow.vue";
import { useInvites } from "./composables/useInvites.js";
import { usePublish } from "./composables/context.js";
import { invitationSources } from "./invitationSources.js";
import { Icon } from "./parts.js";

const props = defineProps({ target: { type: Boolean, default: false } });

const { call, account, acting, reloadMine } = usePublish();
const { me } = account;
const { invites, loaded, busy, done, refusal, load, answer: send } = useInvites({
  call,
  sources: () => invitationSources(me.value),
});
const heading = ref(null);

async function show() {
  if (!props.target || !loaded.value) return;
  await nextTick();
  heading.value?.scrollIntoView({ block: "center" });
  heading.value?.focus({ preventScroll: true });
}

async function answer(invite, accept) {
  if (!(await send(invite, accept))) return;
  if (accept && done.value) await reloadMine();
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
      <template v-if="done && !done.accept">You declined the invitation to {{ done.invite.about }}.</template>
      <template v-else-if="done?.invite.group">
        You're now a member of {{ done.invite.group.name }}.
        <button v-if="me.publisher" type="button" class="pub-text-btn" @click="acting.switchTo(done.invite.group.id)">
          Switch to {{ done.invite.group.name }}
        </button>
      </template>
      <template v-else-if="done?.invite.to">
        {{ done.invite.to.name }} is now a publisher of {{ done.invite.addon.name }}.
        <button v-if="me.publisher" type="button" class="pub-text-btn" @click="acting.switchTo(done.invite.to.id)">
          Switch to {{ done.invite.to.name }}
        </button>
      </template>
      <template v-else-if="done">
        You're now a publisher of {{ done.invite.addon.name }}. <a :href="`#addon/${done.invite.addon.id}/publishers`">See its publishers</a>.
      </template>
    </p>
    <p v-if="refusal" class="pub-error" role="alert"><Icon name="alert" /><span>{{ refusal }}</span></p>
    <p v-if="!invites.length && !done" class="pub-hint">
      You have no open invitations. One may have run out or been taken back.
    </p>
    <ul v-if="invites.length" class="pub-people-list">
      <InvitationRow v-for="i in invites" :key="i.key" :invite="i" :busy="busy" @answer="answer(i, $event)" />
    </ul>
  </section>
</template>
