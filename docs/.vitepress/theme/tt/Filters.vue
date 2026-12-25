<script setup lang="ts">
import { inject } from "vue";
import Segments from "./Segments.vue";
import { PLACE, type Place } from "./state";

const place = inject<Place>(PLACE)!;
const assists = [
  { id: "", text: "Either" },
  { id: "none", text: "No assists" },
  { id: "any", text: "Assists" },
];
const devices = [
  { id: "", text: "All" },
  { id: "wheel", text: "Wheel" },
  { id: "controller", text: "Controller" },
  { id: "keyboard", text: "Keyboard" },
];
</script>

<template>
  <div class="tt-filters">
    <Segments label="Assists" show :options="assists" :model-value="place.query.assists ?? ''" @update:model-value="place.set({ assists: $event, page: null })" />
    <Segments label="Input" show :options="devices" :model-value="place.query.device ?? ''" @update:model-value="place.set({ device: $event, page: null })" />
    <slot />
  </div>
</template>
