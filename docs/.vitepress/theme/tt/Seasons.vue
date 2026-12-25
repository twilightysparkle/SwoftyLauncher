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
import { lapTime } from "./format.js";

const place = inject<Place>(PLACE)!;
const search = ref("");
const shown = ref(40);
const tab = computed(() => (place.query.view === "tracks" ? "tracks" : "seasons"));
const sort = computed(() => place.query.sort ?? "popular");
const state = useLoad(() => read(withFilters("/v1/tt/overview", place.query)), () => [place.query.assists, place.query.device]);

const year = (s: any) => Number(/(19|20)\d\d/.exec(s.name)?.[0] ?? 0);
const has = (...text: string[]) => text.join(" ").toLowerCase().includes(search.value.trim().toLowerCase());

const seasons = computed(() =>
  (state.data?.seasons ?? [])
    .filter((s: any) => has(s.name, s.id))
    .sort((a: any, b: any) =>
      sort.value === "newest" ? year(b) - year(a) : sort.value === "tracks" ? b.counts.tracks - a.counts.tracks : b.counts.drivers - a.counts.drivers,
    ),
);

// The overview lists a custom track once per season. The page lists it once, from the season most people drove it in.
const tracks = computed(() => {
  const best = new Map<string, any>();
  for (const t of state.data?.custom?.tracks ?? []) {
    if (t.weather === "wet") continue;
    const seen = best.get(t.track);
    if (!seen || t.drivers > seen.drivers) best.set(t.track, t);
  }
  return [...best.values()].filter((t) => has(t.name, t.track)).sort((a, b) => b.drivers - a.drivers);
});
</script>

<template>
  <div class="tt-split">
    <section>
      <header class="tt-head">
        <h1 class="tt-title">Time Trial</h1>
        <label class="tt-search"><Icon name="search" /><input v-model="search" type="search" :placeholder="tab === 'tracks' ? 'Search custom tracks' : 'Search seasons'" aria-label="Search" /></label>
        <Segments
          v-if="tab === 'seasons'"
          label="Sort by"
          :options="[{ id: 'popular', text: 'Popular' }, { id: 'newest', text: 'Newest' }, { id: 'tracks', text: 'Most tracks' }]"
          :model-value="sort"
          @update:model-value="place.set({ sort: $event === 'popular' ? null : $event })"
        />
      </header>
      <nav class="tt-tabs" aria-label="Browse by">
        <a :href="place.link({ ...place.query, view: null })" :aria-current="tab === 'seasons' ? 'page' : undefined">Seasons</a>
        <a :href="place.link({ ...place.query, view: 'tracks' })" :aria-current="tab === 'tracks' ? 'page' : undefined">Custom tracks</a>
      </nav>
      <Filters />
      <Note :state="state" what="Boards" />

      <ul v-if="tab === 'seasons'" class="tt-seasons">
        <li v-for="s in seasons" :key="s.id">
          <a :href="place.link({ season: s.id, assists: place.query.assists, device: place.query.device })">
            <img :src="s.cover ?? withBase(F1_25)" alt="" width="64" height="64" loading="lazy" />
            <strong>{{ seasonName(s.name) }}</strong>
            <span class="tt-count"><b>{{ s.counts.tracks }}</b> tracks</span>
            <span class="tt-count"><b>{{ s.counts.drivers.toLocaleString("en-AU") }}</b> drivers</span>
            <span class="tt-faces"><UserAvatar v-for="t in s.top" :key="t.user.id" :user="t.user" :size="28" :title="t.user.name" /></span>
          </a>
        </li>
      </ul>

      <template v-else>
        <ul class="tt-tracks">
          <li v-for="t in tracks.slice(0, shown)" :key="t.track">
            <a :href="place.link({ track: t.track })">
              <Outline :src="t.layout" />
              <span class="tt-track-text"><strong>{{ t.name }}</strong><small>{{ t.drivers }} drivers</small></span>
              <span class="tt-record"><b>{{ lapTime(t.record.time_ms) }}</b><small>{{ t.record.user.name }}</small></span>
            </a>
          </li>
        </ul>
        <button v-if="tracks.length > shown" type="button" class="sw-btn tt-load" @click="shown += 40">Show more tracks</button>
      </template>

      <Note v-if="state.data && !(tab === 'seasons' ? seasons : tracks).length" title="Nothing matches" text="Try another name, or widen the filters." />
    </section>
    <Ranking title="Global ranking" />
  </div>
</template>
