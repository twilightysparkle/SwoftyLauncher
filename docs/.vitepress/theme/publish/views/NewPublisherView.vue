<script setup>
import { computed, ref } from "vue";
import { usePublish } from "../composables/context.js";
import { json } from "../composables/registry.js";
import { sentence } from "../people.js";
import { Icon, NAME_MAX, NAME_MIN, chars } from "../parts.js";

const { call, acting } = usePublish();
const name = ref("");
const busy = ref(false);
const error = ref("");

const fits = computed(() => {
  const length = chars(name.value.trim());
  return length >= NAME_MIN && length <= NAME_MAX;
});

async function create() {
  if (busy.value || !fits.value || !acting.mayLeave()) return;
  busy.value = true;
  error.value = "";
  try {
    const { group } = await call("/v1/groups", json({ name: name.value.trim() }));
    window.location.hash = "profile";
    await acting.switchTo(group.id, { confirmed: true });
  } catch (e) {
    error.value = sentence(e);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <header class="dash-head">
    <div>
      <p class="dash-kicker">All games</p>
      <h1 class="dash-title">Create a publisher</h1>
      <p class="dash-lede">
        A publisher has its own name, picture and addons, like a studio or a team. You can invite other creators to it.
      </p>
    </div>
  </header>

  <form class="pub-card dash-profile-form" @submit.prevent="create">
    <label class="pub-label" for="publisher-name">Name</label>
    <p id="publisher-name-hint" class="pub-hint">{{ NAME_MIN }} to {{ NAME_MAX }} characters. You can change it later.</p>
    <input
      id="publisher-name"
      v-model="name"
      class="pub-input"
      type="text"
      autocomplete="off"
      spellcheck="false"
      aria-describedby="publisher-name-hint"
      @input="error = ''"
    />
    <p v-if="error" class="pub-error" role="alert"><Icon name="alert" /><span>{{ error }}</span></p>
    <div class="pub-actions dash-form-actions">
      <button type="submit" class="pub-btn pub-btn--primary" :disabled="busy || !fits">
        {{ busy ? "Creating..." : "Create publisher" }}
      </button>
    </div>
  </form>
</template>
