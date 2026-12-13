<script setup lang="ts">
import { reactive, ref } from "vue";
import Icon from "../Icon.vue";
import { useLinks } from "../../links";

defineProps<{ kind: string }>();

const { asset } = useLinks();

const levels = [
  { id: "sky-galley", name: "Sky Galley", text: "An airship galley above the clouds", chefs: "1-4 chefs" },
  { id: "molten-forge", name: "Molten Forge", text: "Cook beside a flowing volcano", chefs: "1-4 chefs" },
  { id: "clockwork-bakery", name: "Clockwork Bakery", text: "A bakery inside a clock tower", chefs: "2-4 chefs" },
  { id: "haunted-larder", name: "Haunted Larder", text: "A dungeon with a thieving rat", chefs: "1-4 chefs" },
];
const level = ref(0);

const sections = ["Drivers", "Teams", "Car", "Facilities", "Staff", "Regulations", "Calendar", "News desk", "History"];
const drivers = [
  { name: "Ari Lindqvist", team: "Northline", color: "#3b82f6", age: 24, ovr: 88, pace: 91, contract: "2027" },
  { name: "Mateo Ruiz", team: "Northline", color: "#3b82f6", age: 31, ovr: 85, pace: 86, contract: "2026" },
  { name: "Kenji Mori", team: "Apex GP", color: "#ef4444", age: 22, ovr: 81, pace: 84, contract: "2028" },
  { name: "Sam Okafor", team: "Apex GP", color: "#ef4444", age: 27, ovr: 83, pace: 82, contract: "2026" },
  { name: "Elena Brandt", team: "Vantage", color: "#22c55e", age: 25, ovr: 79, pace: 80, contract: "2027" },
  { name: "Noah Cartier", team: "Halcyon", color: "#f59e0b", age: 29, ovr: 77, pace: 78, contract: "2025" },
];
const driver = ref(2);
const boost = reactive<Record<number, number>>({});
</script>

<template>
  <figure v-if="kind === 'f1-menu'" class="gv-shot">
    <img
      :src="asset('/home/f1-25-menu-1280.webp')"
      :srcset="`${asset('/home/f1-25-menu-1280.webp')} 1280w, ${asset('/home/f1-25-menu.webp')} 1920w`"
      sizes="(min-width: 1060px) 992px, 92vw"
      alt="F1 25's main menu started from the launcher, with ADDON SETTINGS in the menu, the Launched with Swofty Launcher panel and the latest video"
      width="1920"
      height="1080"
      loading="lazy"
      decoding="async"
    />
  </figure>

  <div v-else-if="kind === 'oc2-levels'" class="gv gv-oc" role="img" aria-label="The launcher's Overcooked 2 Levels tab with four custom kitchens and Play in game">
    <div class="gv-oc-head">
      <span class="gv-oc-title"><b>Levels</b><small>Custom kitchens from the community</small></span>
      <span class="gv-oc-upload"><Icon name="upload" />Upload a level</span>
    </div>
    <div class="gv-oc-grid">
      <button
        v-for="(l, i) in levels"
        :key="l.id"
        type="button"
        class="gv-oc-card"
        :class="{ 'is-on': level === i }"
        tabindex="-1"
        @click="level = i"
      >
        <img :src="asset(`/home/oc2-${l.id}.webp`)" alt="" width="560" height="315" loading="lazy" />
        <span class="gv-oc-meta"><b>{{ l.name }}</b><small>{{ l.text }} · {{ l.chefs }}</small></span>
      </button>
    </div>
    <div class="gv-oc-foot">
      <span class="gv-oc-lobby">
        <span class="app-avatar" style="--c: #59b8d0">P</span>
        <span class="app-avatar" style="--c: #e07b6a">J</span>
        <span class="app-avatar" style="--c: #8b7cf6">Y</span>
        <span><b>Lobby · 3 chefs</b><small><Icon name="check" />Everyone has {{ levels[level].name }}</small></span>
      </span>
      <span class="gv-oc-play"><Icon name="go" />Play in game</span>
    </div>
  </div>

  <div v-else-if="kind === 'f1m-editor'" class="gv gv-db" role="img" aria-label="The DB Editor for F1 Manager 2024: a career save's drivers in a table, with one driver open for editing">
    <aside class="gv-db-side">
      <p class="gv-db-save"><Icon name="data" /><span><b>Career save 2</b><small>2026 season · Round 7</small></span></p>
      <ul>
        <li v-for="s in sections" :key="s" :class="{ 'is-on': s === 'Drivers' }">{{ s }}</li>
      </ul>
    </aside>
    <div class="gv-db-main">
      <div class="gv-db-bar">
        <b>Drivers</b>
        <span class="gv-db-search"><Icon name="search" />Search drivers</span>
        <span class="gv-db-pill"><Icon name="undo" />Undo</span>
        <span class="gv-db-pill gv-db-pill--save"><Icon name="check" />Save</span>
      </div>
      <div class="gv-db-table">
        <div class="gv-db-row gv-db-row--head"><span>Driver</span><span>Team</span><span>Age</span><span>OVR</span><span>Contract</span></div>
        <button
          v-for="(d, i) in drivers"
          :key="d.name"
          type="button"
          class="gv-db-row"
          :class="{ 'is-on': driver === i }"
          tabindex="-1"
          @click="driver = i"
        >
          <span>{{ d.name }}</span>
          <span class="gv-db-team"><i :style="{ background: d.color }" />{{ d.team }}</span>
          <span>{{ d.age }}</span>
          <span class="gv-db-ovr">{{ d.ovr + (boost[i] ?? 0) }}</span>
          <span>{{ d.contract }}</span>
        </button>
      </div>
      <div class="gv-db-edit">
        <span><b>{{ drivers[driver].name }}</b><small>{{ drivers[driver].team }} · overall {{ drivers[driver].ovr + (boost[driver] ?? 0) }}</small></span>
        <label class="gv-db-slider">
          <small>Pace</small>
          <input
            type="range"
            min="60"
            max="99"
            :value="drivers[driver].pace + (boost[driver] ?? 0)"
            tabindex="-1"
            aria-label="Pace"
            @input="boost[driver] = Number(($event.target as HTMLInputElement).value) - drivers[driver].pace"
          />
          <b>{{ drivers[driver].pace + (boost[driver] ?? 0) }}</b>
        </label>
      </div>
    </div>
  </div>
</template>
