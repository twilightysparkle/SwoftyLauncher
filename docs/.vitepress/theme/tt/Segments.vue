<script setup lang="ts">
defineProps<{ label: string; options: { id: string; text: string }[]; modelValue: string; show?: boolean }>();
defineEmits<{ "update:modelValue": [value: string] }>();
</script>

<template>
  <div class="tt-segments">
    <span v-if="show">{{ label }}</span>
    <div role="group" :aria-label="label">
      <button v-for="o in options" :key="o.id" type="button" :aria-pressed="o.id === modelValue" @click="$emit('update:modelValue', o.id)">{{ o.text }}</button>
    </div>
  </div>
</template>
