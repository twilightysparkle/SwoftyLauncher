<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { PUBLIC_API } from "../site/api";

const props = defineProps<{ src?: string | null }>();
const root = ref<HTMLElement>();
const near = ref(false);
const mask = ref("");
let observer: IntersectionObserver | undefined;

// A season has 30 of these, so each one loads as it comes into view and keeps its place until then.
onMounted(() => {
  observer = new IntersectionObserver(
    ([entry]) => {
      if (!entry.isIntersecting) return;
      observer?.disconnect();
      near.value = true;
    },
    { rootMargin: "200px" },
  );
  observer.observe(root.value!);
});
onBeforeUnmount(() => observer?.disconnect());

watch([() => props.src, near], ([src, on]) => {
  if (!src || !on) return;
  const picture = new Image();
  picture.crossOrigin = "anonymous";
  picture.onload = () => (mask.value = `url("${picture.src}")`);
  picture.src = new URL(src, PUBLIC_API).href;
});
</script>

<template><span ref="root" class="tt-outline" :class="{ 'is-in': mask }" :style="mask ? { '--outline': mask } : undefined" aria-hidden="true" /></template>
