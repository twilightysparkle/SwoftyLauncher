<script setup lang="ts">
defineProps<{ state?: { loading: boolean; error: any; data: any }; what?: string; title?: string; text?: string }>();
</script>

<template>
  <div v-if="state?.error" class="tt-note" role="alert">
    <strong>{{ state.error.status === 404 ? `${what} not found` : `Couldn't load ${what?.toLowerCase()}` }}</strong>
    <p>{{ state.error.status === 404 ? "It may have been removed, or the link is wrong." : state.error.message }}</p>
  </div>
  <p v-else-if="state?.loading && !state.data" class="tt-note tt-note--load" role="status">Loading</p>
  <div v-else-if="title" class="tt-note"><strong>{{ title }}</strong><p>{{ text }}</p></div>
</template>
