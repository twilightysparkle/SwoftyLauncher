<script setup lang="ts">
import { computed, inject } from "vue";
import Icon from "../components/Icon.vue";
import { read } from "../site/api";
import Note from "./Note.vue";
import Outline from "./Outline.vue";
import { PLACE, seasonName, seg, useLoad, type Place } from "./state";
import { lapTime, plural, trackLabel } from "./format.js";

const place = inject<Place>(PLACE)!;
const key = place.query.track;
const state = useLoad(() => read(`/v1/tt/tracks/${seg(key)}`), () => key);
const name = computed(() => trackLabel(key, state.data?.name));
const boards = computed<any[]>(() => [...(state.data?.boards ?? [])].sort((a, b) => b.laps - a.laps));
const layout = computed(() => {
  const b = boards.value.find((x) => x.weather !== "wet") ?? boards.value[0];
  return b ? `/v1/tt/boards/${b.content}/${seg(key)}/layout.svg?weather=${b.weather}` : null;
});
</script>

<template>
  <nav class="tt-crumbs" aria-label="Breadcrumb"><a :href="place.link({ view: 'tracks' })">Custom tracks</a><Icon name="chevron" /><span>{{ name }}</span></nav>
  <Note :state="state" what="Track" />
  <template v-if="state.data">
    <header class="tt-hero tt-hero--track">
      <Outline :src="layout" />
      <div>
        <h1 class="tt-title">{{ name }}</h1>
        <p class="tt-figures"><span><b>{{ new Set(boards.map((b) => b.content)).size }}</b> seasons</span><span><b>{{ boards.reduce((n, b) => n + b.laps, 0) }}</b> laps</span></p>
        <p v-if="state.data.addon" class="tt-quiet">From the addon {{ state.data.addon }}</p>
      </div>
    </header>
    <div class="tt-table">
      <table>
        <thead><tr><th>Season</th><th>Weather</th><th class="num">Record</th><th>Driver</th><th class="num md">Laps</th></tr></thead>
        <tbody>
          <tr v-for="b in boards" :key="b.content + b.weather" @click="place.visit({ season: b.content, track: key, weather: b.weather === 'wet' ? 'wet' : null })">
            <td><a :href="place.link({ season: b.content, track: key, weather: b.weather === 'wet' ? 'wet' : null })" @click.stop>{{ seasonName(b.name) }}</a></td>
            <td class="tt-quiet">{{ b.weather === "wet" ? "Wet" : "Dry" }}</td>
            <td class="num tt-time">{{ lapTime(b.best_ms) }}</td>
            <td>{{ b.best_user }}</td>
            <td class="num md tt-quiet">{{ plural(b.laps, "lap") }}</td>
          </tr>
        </tbody>
      </table>
    </div>
  </template>
</template>
