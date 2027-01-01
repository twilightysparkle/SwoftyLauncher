<script setup>
import { computed } from "vue";
import { usePublish } from "../composables/context.js";

const { acting, switchBlocked } = usePublish();
const { id, profiles, switching } = acting;
const held = computed(() => switching.value || switchBlocked.value);

async function change(event) {
  const select = event.target;
  if (held.value || !(await acting.switchTo(select.value))) select.value = id.value;
}
</script>

<template>
  <div v-if="profiles.length" class="dash-acting">
    <label class="dash-acting-pick">
      <span class="dash-side-label">Publishing as</span>
      <select class="pub-input" :value="id" :aria-disabled="held || undefined" @change="change">
        <option v-for="p in profiles" :key="p.id" :value="p.id">{{ p.name }}{{ p.kind === "group" ? "" : " (you)" }}</option>
      </select>
    </label>
    <a class="pub-text-btn" href="#new-publisher">Create a publisher</a>
  </div>
</template>
