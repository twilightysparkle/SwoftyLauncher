<script setup>
import { Icon } from "../parts.js";
import { usePublish } from "../composables/context.js";

const { form, acting } = usePublish();
const { saving, save } = form;
const { isGroup } = acting;
</script>

<template>
  <div class="pub-unsaved" role="status">
    <Icon name="alert" />
    <span>{{ isGroup ? "The publisher profile" : "Your creator profile" }} has unsaved changes.</span>
    <span class="pub-unsaved-actions">
      <a class="pub-btn pub-btn--small" href="#profile">Back to profile</a>
      <button
        type="button"
        class="pub-btn pub-btn--small pub-btn--primary"
        :disabled="saving"
        @click="save"
      >
        {{ saving ? "Saving..." : "Save" }}
      </button>
    </span>
  </div>
</template>
