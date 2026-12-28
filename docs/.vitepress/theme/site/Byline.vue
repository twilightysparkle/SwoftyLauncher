<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import Faces from "./Faces.vue";

const props = withDefaults(defineProps<{ people: any[]; size?: number; href: (id: string) => string; more?: string; fit?: boolean; inactive?: boolean }>(), { size: 18, more: undefined, fit: false, inactive: false });
const tab = computed(() => (props.inactive ? -1 : undefined));

const open = ref(false);
const short = ref(false);
const lead = ref<HTMLElement>();
const names = ref<HTMLElement>();
const named = computed(() => {
  if (short.value) return props.people.slice(0, 1);
  return props.people.length > 3 && !open.value ? props.people.slice(0, 2) : props.people;
});
const rest = computed(() => props.people.length - named.value.length);
const last = computed(() => (!rest.value && named.value.length > 1 ? named.value[named.value.length - 1] : null));
const leading = computed(() => (last.value ? named.value.slice(0, -1) : named.value));
const others = computed(() => `${rest.value} ${rest.value === 1 ? "other" : "others"}`);

// A one-line byline never cuts the count: names give way to "and N others", then the first name is shortened.
async function measure() {
  if (!props.fit) return;
  short.value = false;
  await nextTick();
  const el = lead.value;
  if (el && (el.scrollWidth > el.clientWidth || el.parentElement!.scrollWidth > el.parentElement!.clientWidth)) short.value = true;
}

async function showAll() {
  const first = named.value.length;
  open.value = true;
  await nextTick();
  names.value?.querySelectorAll("a")[first]?.focus();
}

onMounted(() => {
  if (!props.fit) return;
  measure();
  document.fonts?.ready.then(measure);
  window.addEventListener("resize", measure);
});
onBeforeUnmount(() => window.removeEventListener("resize", measure));
watch(() => props.people.map((p) => p.name).join(), measure);
</script>

<template>
  <span class="sw-byline" :class="{ 'sw-byline--fit': fit }">
    <Faces :people="people" :size="size" :href="href" />
    <span ref="names" class="sw-byline-names"><span ref="lead" class="sw-byline-lead">by <template v-for="(p, i) in leading" :key="p.id">{{ i ? ", " : "" }}<a :href="href(p.id)" :tabindex="tab">{{ p.name }}</a></template></span><span v-if="last || rest" class="sw-byline-tail"> and <a v-if="last" :href="href(last.id)" :tabindex="tab">{{ last.name }}</a><a v-else-if="more" :href="more" :tabindex="tab">{{ others }}</a><button v-else type="button" :aria-label="`${others}, show all publishers`" @click="showAll">{{ others }}</button></span></span>
  </span>
</template>
