<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";

// Holds a full-screen stage still while the page scrolls past it, and turns that scroll into steps.
const props = defineProps<{ items: { id: string; title?: string; name?: string }[]; label: string; anchor?: string }>();

const root = ref<HTMLElement>();
const active = ref(0);
const progress = ref(0);
let frame = 0;

function measure() {
  frame = 0;
  const el = root.value;
  if (!el) return;
  const room = el.offsetHeight - window.innerHeight;
  const at = Math.min(0.9999, Math.max(0, -el.getBoundingClientRect().top / room)) * props.items.length;
  active.value = Math.floor(at);
  progress.value = at - active.value;
}

function onScroll() {
  if (!frame) frame = requestAnimationFrame(measure);
}

function go(i: number) {
  const el = root.value!;
  const room = el.offsetHeight - window.innerHeight;
  const top = el.getBoundingClientRect().top + window.scrollY + (room * (i + 0.12)) / props.items.length;
  window.scrollTo({ top, behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
}

onMounted(() => {
  measure();
  window.addEventListener("scroll", onScroll, { passive: true });
  window.addEventListener("resize", onScroll);
});
onBeforeUnmount(() => {
  cancelAnimationFrame(frame);
  window.removeEventListener("scroll", onScroll);
  window.removeEventListener("resize", onScroll);
});
</script>

<template>
  <div ref="root" class="pin" :style="{ '--n': props.items.length }">
    <template v-if="props.anchor">
      <span v-for="(s, i) in props.items" :id="`${props.anchor}${s.id}`" :key="s.id" class="pin-anchor" :style="{ '--i': i }" />
    </template>
    <div class="pin-stage">
      <slot :active="active" />
      <nav class="pin-tabs" :aria-label="props.label">
        <button v-for="(s, i) in props.items" :key="s.id" type="button" :class="{ 'is-on': i === active }" :aria-current="i === active ? 'step' : undefined" @click="go(i)">
          {{ s.title ?? s.name }}
          <i :style="{ transform: `scaleX(${i < active ? 1 : i === active ? progress : 0})` }" />
        </button>
      </nav>
    </div>
  </div>
</template>
