<script setup lang="ts">
import { computed, inject, ref } from "vue";
import { withBase } from "vitepress";
import Icon from "../components/Icon.vue";
import UserAvatar from "../site/UserAvatar.vue";
import { read } from "../site/api";
import Filters from "./Filters.vue";
import Note from "./Note.vue";
import Outline from "./Outline.vue";
import Ranking from "./Ranking.vue";
import Segments from "./Segments.vue";
import { F1_25, PLACE, seasonName, useLoad, withFilters, type Place } from "./state";
import { date, gap, lapTime, trackLabel } from "./format.js";

const place = inject<Place>(PLACE)!;
const id = place.query.season;
const search = ref("");
const wet = computed(() => place.query.weather === "wet");
const state = useLoad(() => read(withFilters(`/v1/tt/seasons/${id}`, place.query)), () => [place.query.assists, place.query.device]);
const tracks = computed(() =>
  (state.data?.tracks ?? [])
    .filter((t: any) => (t.weather === "wet") === wet.value && `${t.name} ${t.track}`.toLowerCase().includes(search.value.trim().toLowerCase()))
    .sort((a: any, b: any) => a.name.localeCompare(b.name)),
);
const title = computed(() => seasonName(state.data?.name ?? ""));
</script>

<template>
  <nav class="tt-crumbs" aria-label="Breadcrumb"><a :href="place.link({})">Time Trial</a><Icon name="chevron" /><span>{{ title || "Season" }}</span></nav>
  <div class="tt-split">
    <section>
      <header v-if="state.data" class="tt-hero">
        <img :src="state.data.cover ?? withBase(F1_25)" alt="" width="104" height="104" />
        <div>
          <h1 class="tt-title">{{ title }}</h1>
          <p class="tt-figures">
            <span><b>{{ state.data.counts.tracks }}</b> tracks</span>
            <span><b>{{ state.data.counts.drivers.toLocaleString("en-AU") }}</b> drivers</span>
            <span><b>{{ state.data.counts.laps.toLocaleString("en-AU") }}</b> laps</span>
          </p>
          <p v-if="state.data.reset" class="tt-quiet">Boards reset {{ date(state.data.reset.at) }} for {{ state.data.reset.version }}</p>
        </div>
      </header>
      <Filters>
        <Segments label="Weather" show :options="[{ id: '', text: 'Dry' }, { id: 'wet', text: 'Wet' }]" :model-value="wet ? 'wet' : ''" @update:model-value="place.set({ weather: $event })" />
        <label class="tt-search"><Icon name="search" /><input v-model="search" type="search" placeholder="Search tracks" aria-label="Search tracks" /></label>
      </Filters>
      <Note :state="state" what="Season" />
      <ul class="tt-tracks">
        <li v-for="t in tracks" :key="t.key">
          <a :href="place.link({ season: id, track: t.track, weather: wet ? 'wet' : null, assists: place.query.assists, device: place.query.device })">
            <Outline :src="t.layout" />
            <span class="tt-track-text"><strong>{{ trackLabel(t.track, t.name) }}</strong><small>{{ t.drivers }} drivers</small></span>
            <span class="tt-record">
              <b>{{ lapTime(t.record.time_ms) }}</b>
              <small><UserAvatar :user="t.record.user" :size="16" />{{ t.record.user.name }}<i v-if="t.podium[1]">{{ gap(t.podium[1].time_ms - t.record.time_ms) }} to P2</i></small>
            </span>
          </a>
        </li>
      </ul>
      <Note v-if="state.data && !tracks.length" title="No laps here yet" :text="wet ? 'Nobody has set a wet lap in this season with these filters.' : 'Try another name, or widen the filters.'" />
    </section>
    <Ranking title="Season ranking" :season="id" />
  </div>
</template>
