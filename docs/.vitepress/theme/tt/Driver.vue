<script setup lang="ts">
import { computed, inject } from "vue";
import { withBase } from "vitepress";
import Icon from "../components/Icon.vue";
import UserAvatar from "../site/UserAvatar.vue";
import { me } from "../site/account";
import { read } from "../site/api";
import Filters from "./Filters.vue";
import Note from "./Note.vue";
import Outline from "./Outline.vue";
import { F1_25, PLACE, points, seasonName, seg, useLoad, withFilters, type Place } from "./state";
import { date, lapTime, trackLabel } from "./format.js";

const place = inject<Place>(PLACE)!;
const id = place.query.driver;
const mine = computed(() => me.value?.user.id === id);
const state = useLoad(() => read(withFilters(`/v1/tt/users/${seg(id)}`, place.query)), () => [place.query.assists, place.query.device]);
const who = computed(() => state.data?.user ?? (mine.value ? me.value!.user : null));
const none = computed(() => state.error?.status === 404 && mine.value);
const bests = computed<any[]>(() => [...(state.data?.bests ?? [])].sort((a, b) => a.rank - b.rank || b.of - a.of));
</script>

<template>
  <nav class="tt-crumbs" aria-label="Breadcrumb"><a :href="place.link({})">Time Trial</a><Icon name="chevron" /><span>{{ mine ? "My laps" : who?.name ?? "Driver" }}</span></nav>
  <header v-if="who" class="tt-hero">
    <UserAvatar :user="who" :size="104" />
    <div>
      <h1 class="tt-title">{{ who.name }}</h1>
      <p v-if="state.data?.global" class="tt-figures">
        <span><b>#{{ state.data.global.rank }}</b> in the world</span>
        <span><b>{{ points(state.data.global.score) }}</b> points</span>
        <span><b>{{ state.data.global.wins }}</b> wins</span>
        <span><b>{{ state.data.global.podiums }}</b> podiums</span>
        <span><b>{{ state.data.global.boards }}</b> boards</span>
      </p>
    </div>
  </header>
  <Note v-if="none" title="No laps yet" text="Sign in to the launcher with this account and set a lap in Time Trial. It shows up here." />
  <Note v-else :state="state" what="Driver" />
  <template v-if="state.data">
    <Filters />
    <section v-if="state.data.seasons?.length">
      <h2 class="tt-sub">Seasons</h2>
      <ul class="tt-seasons">
        <li v-for="s in state.data.seasons" :key="s.id">
          <a :href="place.link({ season: s.id })">
            <img :src="s.cover ?? withBase(F1_25)" alt="" width="64" height="64" loading="lazy" />
            <strong>{{ seasonName(s.name) }}</strong>
            <span class="tt-count"><b>#{{ s.rank }}</b> of {{ s.of }}</span>
            <span class="tt-count"><b>{{ points(s.score) }}</b> points</span>
          </a>
        </li>
      </ul>
    </section>
    <h2 class="tt-sub">Best laps</h2>
    <Note v-if="!bests.length" title="No laps yet" text="No lap matches these filters." />
    <div v-else class="tt-table">
      <table>
        <thead><tr><th>#</th><th>Track</th><th class="md">Season</th><th class="num">Time</th><th class="num md">Points</th><th class="md">Set</th></tr></thead>
        <tbody>
          <tr v-for="b in bests" :key="b.lap_id" :class="`is-${b.rank}`" @click="place.visit({ lap: b.lap_id })">
            <td class="tt-rank">{{ b.rank }}<small> / {{ b.of }}</small></td>
            <td><a class="tt-driver" :href="place.link({ season: b.content, track: b.track, weather: b.weather === 'wet' ? 'wet' : null })" @click.stop><Outline :src="b.layout" />{{ trackLabel(b.track, b.track_name) }}{{ b.weather === "wet" ? " (wet)" : "" }}</a></td>
            <td class="md tt-quiet">{{ seasonName(b.name) }}</td>
            <td class="num"><a class="tt-time" :href="place.link({ lap: b.lap_id })" @click.stop>{{ lapTime(b.time_ms) }}</a></td>
            <td class="num md tt-quiet">{{ points(b.points) }}</td>
            <td class="md tt-quiet">{{ date(b.set_at) }}</td>
          </tr>
        </tbody>
      </table>
    </div>
  </template>
</template>
