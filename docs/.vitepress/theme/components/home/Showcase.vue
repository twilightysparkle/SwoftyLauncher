<script setup lang="ts">
import { useLinks } from "../../links";
import Pinned from "./Pinned.vue";

defineProps<{ scenes: { id: string; title: string; text: string; alt: string }[] }>();
const { asset } = useLinks();
const small = (id: string) => asset(`/home/shots/${id}-1280.webp`);
const large = (id: string) => asset(`/home/shots/${id}.webp`);
</script>

<template>
  <section class="show" aria-label="The launcher, page by page">
    <Pinned v-slot="{ active }" :items="scenes" label="Launcher pages">
      <div class="show-screen">
        <img
          v-for="(s, i) in scenes"
          :key="s.id"
          :src="small(s.id)"
          :srcset="`${small(s.id)} 1280w, ${large(s.id)} 2560w`"
          sizes="(min-width: 1000px) 88vw, 96vw"
          :alt="s.alt"
          :class="{ 'is-on': i === active, 'is-past': i < active }"
          :aria-hidden="i !== active"
          width="2560"
          height="1600"
          :fetchpriority="i === 0 ? 'high' : 'low'"
          decoding="async"
        />
      </div>
      <div class="show-text">
        <p v-for="(s, i) in scenes" :key="s.id" :class="{ 'is-on': i === active }" :aria-hidden="i !== active"><b>{{ s.title }}</b>{{ s.text }}</p>
      </div>
    </Pinned>
  </section>
</template>
