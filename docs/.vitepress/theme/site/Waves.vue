<script setup lang="ts">
import { type Band, paths } from "../waves";

const bands: Band[] = [
  { color: "color-mix(in srgb, var(--lp-band-raspberry) 62%, var(--sw-bg))", at: 34, amp: 12, waves: 1.05, phase: 0.9 },
  { color: "color-mix(in srgb, var(--lp-band-red) 42%, var(--sw-bg))", at: 92, amp: 13, waves: 0.85, phase: 2.6 },
  { color: "var(--sw-bg)", at: 150, amp: 15, waves: 1.1, phase: 0.4 },
];
const shapes = paths(bands, 1440, 190);
</script>

<template>
  <svg class="sw-waves" viewBox="0 0 1440 190" preserveAspectRatio="none" aria-hidden="true">
    <rect width="1440" height="189" fill="color-mix(in srgb, var(--lp-band-wine) 85%, var(--sw-bg))" />
    <path v-for="p in shapes" :key="p.d" :d="p.d" :fill="p.color" />
  </svg>
</template>
