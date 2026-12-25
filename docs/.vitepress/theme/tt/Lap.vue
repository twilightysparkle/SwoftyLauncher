<script setup lang="ts">
import { computed, inject, onBeforeUnmount, onMounted, ref, watch } from "vue";
import Icon from "../components/Icon.vue";
import UserAvatar from "../site/UserAvatar.vue";
import { PUBLIC_API, read } from "../site/api";
import Note from "./Note.vue";
import Segments from "./Segments.vue";
import { PLACE, seasonName, seg, useLoad, type Place } from "./state";
import { clock, dateTime, gap, lapTime, sectorTime, trackLabel } from "./format.js";
import { deltaSeries, indexAt, lerpAt, normalize } from "./telemetry.js";
import { Chart } from "./charts.js";
import { TrackMap } from "./trackmap.js";

const place = inject<Place>(PLACE)!;
const STATUS: Record<string, string> = { pending: "Pending review", rejected: "Rejected", archived: "Archived, the board was reset" };
const ids = computed(() => [place.query.lap, place.query.vs].filter(Boolean));

async function load(id: string) {
  const [meta, samples] = await Promise.all([read(`/v1/tt/laps/${seg(id)}`), read(`/v1/tt/laps/${seg(id)}/samples`)]);
  const lap = meta.lap ?? {};
  return {
    id,
    meta,
    user: meta.user ?? {},
    board: meta.board ?? {},
    timeMs: lap.time_ms ?? meta.time_ms,
    sectors: (lap.sectors_ms ?? meta.sectors_ms ?? []) as number[],
    setAt: meta.set_at ?? meta.created ?? lap.started_utc,
    data: normalize(meta, samples),
  };
}

const state = useLoad(() => Promise.all(ids.value.map(load)), () => ids.value.join());
const laps = computed<any[]>(() => state.data ?? []);
const first = computed(() => laps.value[0]);

const time = ref(0);
const playing = ref(false);
const rate = ref("1");
const duration = computed(() => Math.max(0, ...laps.value.map((l) => l.data.duration)));
let last = 0;
let raf = 0;

function tick(now: number) {
  if (!playing.value) return;
  time.value = Math.min(duration.value, time.value + Math.min(0.1, (now - last) / 1000) * Number(rate.value));
  last = now;
  if (time.value >= duration.value) playing.value = false;
  else raf = requestAnimationFrame(tick);
}

watch(playing, (on) => {
  cancelAnimationFrame(raf);
  if (!on) return;
  if (time.value >= duration.value) time.value = 0;
  last = performance.now();
  raf = requestAnimationFrame(tick);
});
watch(laps, () => {
  time.value = 0;
  playing.value = false;
});

const seek = (t: number) => (time.value = Math.min(duration.value, Math.max(0, t)));

function onKey(event: KeyboardEvent) {
  if (event.ctrlKey || event.metaKey || event.altKey || (event.target as Element).closest?.("textarea, select, input:not([type=range]), a, button, dialog")) return;
  if (event.code === "Space") playing.value = !playing.value;
  else if (event.key === "ArrowLeft" || event.key === "ArrowRight") seek(time.value + (event.key === "ArrowLeft" ? -1 : 1) * (event.shiftKey ? 5 : 0.5));
  else return;
  event.preventDefault();
}
onMounted(() => window.addEventListener("keydown", onKey));
onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKey);
  cancelAnimationFrame(raf);
});

const color = (i: number) => (i ? "b" : "a");
const cursors = computed(() => laps.value.map((l, i) => ({ x: lerpAt(l.data.t, l.data.dist, Math.min(time.value, l.data.duration)), color: color(i) })));
const xMax = computed(() => Math.max(1, ...laps.value.map((l) => l.data.length)));
const delta = computed(() => (laps.value.length === 2 ? deltaSeries(laps.value[0].data, laps.value[1].data) : null));
const scrub = (x: number) => first.value && seek(lerpAt(first.value.data.dist, first.value.data.t, x));

const whole = (v: number) => String(Math.round(v));
const charts = computed(() => {
  const all = laps.value;
  if (!all.length) return [];
  const line = (key: string, extra = {}) => all.map((l, i) => ({ xs: l.data.dist, ys: l.data[key], color: color(i), label: all.length > 1 ? l.user.name : " ", cursor: i, ...extra }));
  const list: any[] = [{ title: "Speed", unit: "km/h", format: whole, series: line("speed"), height: 170 }];
  if (delta.value)
    list.unshift({
      title: `Gap, ${all[1].user.name} to ${all[0].user.name}`,
      unit: "s",
      format: (v: number) => (v > 0 ? "+" : "") + v.toFixed(2),
      zero: true,
      series: [{ xs: delta.value.xs, ys: delta.value.ys, color: "b", label: " ", cursor: 0, width: 2 }],
    });
  if (all.length === 1) {
    const d = all[0].data;
    list.push({ title: "Pedals", unit: "%", format: whole, yMin: 0, yMax: 100, series: [{ xs: d.dist, ys: d.throttle, color: "green", label: "Throttle", cursor: 0 }, { xs: d.dist, ys: d.brake, color: "red", label: "Brake", cursor: 0 }] });
  } else {
    list.push({ title: "Throttle", unit: "%", format: whole, yMin: 0, yMax: 100, series: line("throttle") });
    list.push({ title: "Brake", unit: "%", format: whole, yMin: 0, yMax: 100, series: line("brake") });
  }
  list.push({ title: "Steering", format: (v: number) => v.toFixed(2), zero: true, series: line("steer") });
  list.push({ title: "Gear", format: whole, series: line("gear", { step: true }) });
  list.push({ title: "Engine", unit: "rpm", format: whole, series: line("rpm") });
  return list;
});

const live = computed(() =>
  laps.value.map((l) => {
    const t = Math.min(time.value, l.data.duration);
    const at = (key: string) => (l.data.n ? lerpAt(l.data.t, l.data[key], t) : 0);
    return { id: l.id, user: l.user, speed: Math.round(at("speed")), gear: l.data.gear[indexAt(l.data.t, t)] ?? 0, rpm: Math.round(at("rpm")), throttle: at("throttle"), brake: at("brake") };
  }),
);
const gapNow = computed(() => (delta.value && cursors.value[0] ? gap(Math.round(lerpAt(delta.value.xs, delta.value.ys, cursors.value[0].x) * 1000)) || "0.000" : ""));
</script>

<template>
  <Note :state="state" what="Lap" />
  <template v-if="first">
    <nav class="tt-crumbs" aria-label="Breadcrumb">
      <a :href="place.link({})">Time Trial</a><Icon name="chevron" />
      <template v-if="first.board.content">
        <a :href="place.link({ season: first.board.content })">{{ seasonName(first.board.name ?? first.board.content) }}</a><Icon name="chevron" />
        <a :href="place.link({ season: first.board.content, track: first.board.track, weather: first.board.weather === 'wet' ? 'wet' : null })">{{ trackLabel(first.board.track, first.board.track_name) }}</a><Icon name="chevron" />
      </template>
      <span>{{ laps.length > 1 ? "Compare" : "Lap" }}</span>
    </nav>

    <header class="tt-laps">
      <div v-for="(l, i) in laps" :key="l.id" :class="color(i)">
        <h1 class="tt-title">{{ lapTime(l.timeMs) }}</h1>
        <p><a class="tt-driver" :href="place.link({ driver: l.user.id })"><UserAvatar :user="l.user" />{{ l.user.name }}</a><span class="tt-quiet">{{ dateTime(l.setAt) }}</span></p>
        <p class="tt-figures"><span v-for="(s, j) in l.sectors" :key="j">S{{ Number(j) + 1 }} <b :class="{ 'tt-best': laps.length > 1 && s === Math.min(...laps.map((x) => x.sectors[j] ?? Infinity)) }">{{ sectorTime(s) }}</b></span></p>
        <p v-if="STATUS[l.meta.status]" class="tt-warn">{{ STATUS[l.meta.status] }}</p>
      </div>
      <a v-if="laps.length === 1" class="sw-btn" :href="`${PUBLIC_API}/v1/tt/laps/${seg(first.id)}/file`" download><Icon name="download" />Download lap</a>
    </header>

    <Note v-if="!first.data.n" title="No telemetry" text="This lap has no samples to replay." />
    <div v-else class="tt-replay">
      <div class="tt-stage">
        <TrackMap :laps="laps.map((l) => l.data)" :time="time" />
        <div class="tt-live">
          <div v-for="(l, i) in live" :key="l.id" :class="color(i)">
            <span v-if="live.length > 1" class="tt-live-name">{{ l.user.name }}</span>
            <p><b>{{ l.speed }}</b> km/h</p>
            <p><b>{{ l.gear < 0 ? "R" : l.gear || "N" }}</b> gear</p>
            <span class="tt-pedal"><i :style="{ transform: `scaleX(${l.throttle / 100})` }" /></span>
            <span class="tt-pedal tt-pedal--brake"><i :style="{ transform: `scaleX(${l.brake / 100})` }" /></span>
          </div>
          <p v-if="gapNow" class="tt-live-gap">Gap <b>{{ gapNow }}</b></p>
        </div>
        <div class="tt-transport">
          <button type="button" class="sw-btn sw-btn--go" @click="playing = !playing"><Icon :name="playing ? 'pause' : 'go'" />{{ playing ? "Pause" : "Play" }}</button>
          <span class="tt-clock">{{ clock(time) }}</span>
          <input type="range" min="0" :max="duration" step="0.01" :value="time" aria-label="Position in the lap" :style="{ '--at': `${(time / (duration || 1)) * 100}%` }" @input="seek(Number(($event.target as HTMLInputElement).value))" />
          <Segments v-model="rate" label="Playback speed" :options="['0.25', '0.5', '1', '2', '4'].map((r) => ({ id: r, text: `${r}x` }))" />
        </div>
      </div>
      <div class="tt-charts">
        <Chart v-for="c in charts" :key="c.title" v-bind="c" :height="c.height ?? 110" :x-max="xMax" :cursors="cursors" @scrub="scrub" />
      </div>
    </div>
  </template>
</template>
