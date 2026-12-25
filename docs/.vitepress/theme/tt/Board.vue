<script setup lang="ts">
import { computed, inject, ref, watch } from "vue";
import Icon from "../components/Icon.vue";
import UserAvatar from "../site/UserAvatar.vue";
import { me } from "../site/account";
import { read } from "../site/api";
import Filters from "./Filters.vue";
import Note from "./Note.vue";
import Outline from "./Outline.vue";
import Segments from "./Segments.vue";
import { PLACE, seasonName, seg, useLoad, withFilters, type Place } from "./state";
import { date, gap, lapTime, sectorTime, trackLabel } from "./format.js";

const PAGE = 25;
const place = inject<Place>(PLACE)!;
const { season, track } = place.query;
const wet = computed(() => place.query.weather === "wet");
const page = computed(() => Math.max(1, Number(place.query.page) || 1));
const deps = () => [wet.value, page.value, place.query.assists, place.query.device];
const state = useLoad(
  () => read(withFilters(`/v1/tt/boards/${season}/${seg(track)}`, place.query, { weather: wet.value ? "wet" : "dry", limit: PAGE, offset: (page.value - 1) * PAGE })),
  deps,
);
const rows = computed<any[]>(() => state.data?.rows ?? []);
const total = computed<number>(() => state.data?.total ?? 0);
const name = computed(() => trackLabel(track, state.data?.track_name));
const lead = computed(() => state.data?.record?.time_ms ?? rows.value[0]?.time_ms);
const best = computed(() => [0, 1, 2].map((i) => Math.min(...rows.value.map((r) => r.sectors_ms?.[i] ?? Infinity))));

const picked = ref<string[]>([]);
watch(() => [wet.value, place.query.assists, place.query.device], () => (picked.value = []));
function toggle(id: string) {
  picked.value = picked.value.includes(id) ? picked.value.filter((x) => x !== id) : [...picked.value, id].slice(-2);
}

const aids = (a: any) =>
  a?.any
    ? [
        a.abs && "ABS",
        a.traction_control && a.traction_control !== "off" && "TC",
        a.gearbox === "automatic" && "Auto gears",
        a.racing_line && a.racing_line !== "off" && "Line",
        a.braking_assist && "Braking",
      ]
        .filter(Boolean)
        .join(", ") || "Other"
    : "None";

function open(event: MouseEvent, id: string) {
  if (!(event.target as Element).closest("a, input, label")) place.visit({ lap: id });
}
</script>

<template>
  <nav class="tt-crumbs" aria-label="Breadcrumb">
    <a :href="place.link({})">Time Trial</a><Icon name="chevron" />
    <a :href="place.link({ season })">{{ seasonName(state.data?.name ?? "Season") }}</a><Icon name="chevron" /><span>{{ name }}</span>
  </nav>
  <header class="tt-hero tt-hero--track">
    <Outline :src="state.data?.layout" />
    <div>
      <h1 class="tt-title">{{ name }}</h1>
      <p v-if="state.data" class="tt-figures">
        <span><b>{{ total }}</b> drivers</span>
        <span v-if="state.data.record"><b>{{ lapTime(state.data.record.time_ms) }}</b> by <a :href="place.link({ driver: state.data.record.user.id })">{{ state.data.record.user.name }}</a></span>
      </p>
      <p v-if="state.data?.custom" class="tt-quiet">Custom track. <a :href="place.link({ track })">See it in every season</a></p>
      <p v-if="state.data?.reset" class="tt-quiet">Board reset {{ date(state.data.reset.at) }} for {{ state.data.reset.version }}</p>
    </div>
  </header>
  <Filters>
    <Segments label="Weather" show :options="[{ id: '', text: 'Dry' }, { id: 'wet', text: 'Wet' }]" :model-value="wet ? 'wet' : ''" @update:model-value="place.set({ weather: $event, page: null })" />
    <a v-if="picked.length === 2" class="sw-btn sw-btn--go tt-compare" :href="place.link({ lap: picked[0], vs: picked[1] })"><Icon name="swap" />Compare laps</a>
    <span v-else class="tt-quiet tt-compare">{{ picked.length ? "Tick one more lap to compare" : "Tick two laps to compare them" }}</span>
  </Filters>
  <Note :state="state" what="Board" />
  <Note v-if="state.data && !rows.length" title="No laps on this board yet" text="Set a lap in Time Trial with the launcher and it shows up here." />
  <div v-if="rows.length" class="tt-table" :class="{ 'is-stale': state.loading }">
    <table>
      <thead>
        <tr><th>#</th><th>Driver</th><th class="num">Time</th><th class="num">Gap</th><th v-for="i in 3" :key="i" class="num md">S{{ i }}</th><th class="lg">Car</th><th class="lg">Input</th><th class="lg">Assists</th><th class="md">Set</th><th><span class="tt-sr">Compare</span></th></tr>
      </thead>
      <tbody>
        <tr v-for="r in rows" :key="r.lap_id" :class="[`is-${r.rank}`, { 'is-me': r.user.id === me?.user.id, 'is-picked': picked.includes(r.lap_id) }]" @click="open($event, r.lap_id)">
          <td class="tt-rank">{{ r.rank }}</td>
          <td><a class="tt-driver" :href="place.link({ driver: r.user.id })"><UserAvatar :user="r.user" />{{ r.user.name }}</a></td>
          <td class="num"><a class="tt-time" :href="place.link({ lap: r.lap_id })">{{ lapTime(r.time_ms) }}</a></td>
          <td class="num tt-quiet">{{ gap(r.time_ms - lead) }}</td>
          <td v-for="i in 3" :key="i" class="num md" :class="{ 'tt-best': r.sectors_ms?.[i - 1] === best[i - 1] }">{{ sectorTime(r.sectors_ms?.[i - 1]) }}</td>
          <td class="lg tt-car">{{ (r.car_label ?? r.car?.team ?? "").replace(/_/g, " ") }}</td>
          <td class="lg tt-car">{{ r.input_device }}</td>
          <td class="lg tt-quiet">{{ aids(r.assists) }}</td>
          <td class="md tt-quiet">{{ date(r.set_at) }}</td>
          <td><label class="tt-tick"><input type="checkbox" :checked="picked.includes(r.lap_id)" :aria-label="`Compare ${r.user.name}'s lap`" @change="toggle(r.lap_id)" /></label></td>
        </tr>
      </tbody>
    </table>
  </div>
  <div v-if="total > PAGE" class="tt-pager">
    <button type="button" class="sw-btn" :disabled="page <= 1" @click="place.set({ page: page - 1 > 1 ? page - 1 : null })">Previous</button>
    <span>{{ (page - 1) * PAGE + 1 }} to {{ (page - 1) * PAGE + rows.length }} of {{ total }}</span>
    <button type="button" class="sw-btn" :disabled="page * PAGE >= total" @click="place.set({ page: page + 1 })">Next</button>
  </div>
</template>
