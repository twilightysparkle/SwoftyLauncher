<script setup>
import { computed, nextTick, ref } from "vue";
import PersonRow from "./PersonRow.vue";
import { usePublish } from "../composables/context.js";
import { leaveQuestion, sentence } from "../people.js";
import { Icon } from "../parts.js";

const { call, acting, reloadMine } = usePublish();
const groups = computed(() => acting.profiles.value.filter((p) => p.kind === "group"));
const busy = ref(false);
const done = ref("");
const refusal = ref("");
const heading = ref(null);

async function leave(group) {
  if (busy.value || !window.confirm(leaveQuestion(group.name))) return;
  busy.value = true;
  done.value = refusal.value = "";
  try {
    await call(`/v1/groups/${encodeURIComponent(group.id)}/members/me`, { method: "DELETE" });
    done.value = `You left ${group.name}.`;
    if (acting.id.value === group.id) await acting.lost("");
    else await reloadMine();
  } catch (e) {
    refusal.value = sentence(e);
  } finally {
    busy.value = false;
  }
  await nextTick();
  heading.value?.focus();
}
</script>

<template>
  <section v-if="groups.length || done || refusal" class="pub-people pub-block" aria-labelledby="your-publishers-title">
    <h2 id="your-publishers-title" ref="heading" class="dash-card-title" tabindex="-1">Your publishers</h2>
    <p class="pub-people-done" role="status">{{ done }}</p>
    <p v-if="refusal" class="pub-error" role="alert"><Icon name="alert" /><span>{{ refusal }}</span></p>
    <ul class="pub-people-list">
      <PersonRow v-for="g in groups" :key="g.id" :user="g">
        <span class="pub-person-note">Publisher account</span>
        <template #action>
          <button type="button" class="pub-btn pub-btn--small" :disabled="busy" :aria-label="`Leave ${g.name}`" @click="leave(g)">
            Leave
          </button>
        </template>
      </PersonRow>
    </ul>
  </section>
</template>
