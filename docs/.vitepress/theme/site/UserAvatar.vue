<script setup lang="ts">
import { computed, ref, watch } from "vue";

const props = withDefaults(defineProps<{ user?: { name?: string; avatar?: string | null } | null; size?: number }>(), { size: 28 });

const COLORS = ["#d9b47c", "#db8580", "#7fd18a", "#a3d177", "#7cc8d6", "#d1cf76", "#7f9fdb", "#b58ad8", "#d87fa4", "#6fcfae"];
const broken = ref(false);
watch(() => props.user?.avatar, () => (broken.value = false));
const name = computed(() => props.user?.name || "?");
const color = computed(() => COLORS[[...name.value].reduce((n, c) => (n * 31 + c.codePointAt(0)!) >>> 0, 7) % COLORS.length]);
</script>

<template>
  <img
    v-if="props.user?.avatar && !broken"
    class="sw-avatar"
    :src="props.user.avatar"
    alt=""
    :width="size"
    :height="size"
    loading="lazy"
    referrerpolicy="no-referrer"
    @error="broken = true"
  />
  <span v-else class="sw-avatar sw-avatar--letter" :style="{ width: `${size}px`, height: `${size}px`, fontSize: `${size * 0.45}px`, background: color }" aria-hidden="true">{{ [...name][0].toUpperCase() }}</span>
</template>
