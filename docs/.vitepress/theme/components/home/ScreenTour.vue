<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import Icon from "../Icon.vue";
import { useLinks } from "../../links";

type Scene = { id: string; title: string; text: string; alt: string };
const props = defineProps<{ scenes: Scene[]; label?: string; tabs?: string; lazy?: boolean }>();

const { asset } = useLinks();

const active = ref(0);
const picked = ref(false);
const paused = ref(false);
const visible = ref(false);
const still = ref(false);
const root = ref<HTMLElement>();
const zoom = ref<HTMLDialogElement>();
let observer: IntersectionObserver | null = null;

const running = computed(() => !picked.value && !still.value);
const current = computed(() => props.scenes[active.value]);

const small = (id: string) => asset(`/home/shots/${id}-1280.webp`);
const large = (id: string) => asset(`/home/shots/${id}.webp`);

function show(i: number) {
  active.value = i;
  picked.value = true;
}

function next() {
  if (!running.value) return;
  active.value = (active.value + 1) % props.scenes.length;
}

function open() {
  picked.value = true;
  zoom.value?.showModal();
}

function close() {
  zoom.value?.close();
}

onMounted(() => {
  still.value = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const asked = props.scenes.findIndex((s) => s.id === new URLSearchParams(location.search).get("tour"));
  if (asked >= 0) show(asked);
  observer = new IntersectionObserver(([e]) => (visible.value = e.isIntersecting), { threshold: 0.35 });
  if (root.value) observer.observe(root.value);
});

onBeforeUnmount(() => observer?.disconnect());
</script>

<template>
  <section
    ref="root"
    class="hp-showcase"
    :aria-label="props.label ?? 'Screenshots of the launcher'"
    @mouseenter="paused = true"
    @mouseleave="paused = false"
    @focusin="paused = true"
    @focusout="paused = false"
  >
    <button type="button" class="hp-shot" :aria-label="`Enlarge: ${current?.alt}`" @click="open">
      <img
        v-for="(s, i) in props.scenes"
        :key="s.id"
        :src="small(s.id)"
        :srcset="`${small(s.id)} 1280w, ${large(s.id)} 2560w`"
        sizes="(min-width: 1360px) 1280px, 94vw"
        :alt="s.alt"
        :class="{ 'is-on': i === active }"
        :aria-hidden="i !== active"
        width="1280"
        height="800"
        :fetchpriority="i === 0 && !props.lazy ? 'high' : 'low'"
        :loading="props.lazy ? 'lazy' : undefined"
        decoding="async"
      />
      <span class="hp-shot-zoom" aria-hidden="true"><Icon name="expand" />Enlarge</span>
    </button>

    <div
      class="hp-tour"
      :class="{ 'is-paused': paused || !visible, 'is-static': !running }"
      :style="{ '--n': props.scenes.length }"
      role="tablist"
      :aria-label="props.tabs ?? 'Launcher pages'"
    >
      <button
        v-for="(s, i) in props.scenes"
        :key="s.id"
        type="button"
        role="tab"
        class="hp-tour-step"
        :class="{ 'is-on': i === active }"
        :aria-selected="i === active"
        @click="show(i)"
      >
        <span class="hp-tour-bar"><i v-if="i === active" :key="`${active}-${picked}`" @animationend="next" /></span>
        <b>{{ s.title }}</b>
        <span>{{ s.text }}</span>
      </button>
    </div>

    <dialog ref="zoom" class="hp-zoom" :aria-label="current?.alt" @click="close">
      <img v-if="current" :src="large(current.id)" :alt="current.alt" width="2560" height="1600" />
      <button type="button" class="hp-zoom-close" aria-label="Close" @click.stop="close"><Icon name="x" /></button>
    </dialog>
  </section>
</template>
