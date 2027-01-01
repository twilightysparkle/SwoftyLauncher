<script setup>
import { computed } from "vue";
import { Icon } from "../parts.js";
import { iconUrl } from "../format.js";

const props = defineProps({
  addon: { type: Object, default: null },
  kind: { type: String, required: true },
  size: { type: [Number, String], required: true },
  lazy: Boolean,
});
const url = computed(() => props.addon && iconUrl(props.addon));
</script>

<template>
  <img v-if="url" :class="kind" :src="url" alt="" :width="size" :height="size" :loading="lazy ? 'lazy' : undefined" />
  <span v-else :class="[kind, 'pub-addon-icon--blank']" aria-hidden="true"><Icon name="box" /></span>
</template>
