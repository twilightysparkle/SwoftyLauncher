<script setup lang="ts">
import { computed } from "vue";
import SiteHeader from "../site/SiteHeader.vue";
import Waves from "../site/Waves.vue";
import SiteFooter from "../site/SiteFooter.vue";
import Seasons from "./Seasons.vue";
import Season from "./Season.vue";
import Board from "./Board.vue";
import Lap from "./Lap.vue";
import Driver from "./Driver.vue";
import Track from "./Track.vue";
import { providePlace } from "../site/place";

const { query, ready } = providePlace("/time-trial/");

const view = computed(() => {
  if (query.lap) return { is: Lap, key: "lap" };
  if (query.driver) return { is: Driver, key: `driver ${query.driver}` };
  if (query.season && query.track) return { is: Board, key: `board ${query.season} ${query.track}` };
  if (query.season) return { is: Season, key: `season ${query.season}` };
  if (query.track) return { is: Track, key: `track ${query.track}` };
  return { is: Seasons, key: "seasons" };
});
</script>

<template>
  <div class="sw tt">
    <Waves />
    <SiteHeader />
    <main class="tt-main">
      <component :is="view.is" v-if="ready" :key="view.key" />
      <h1 v-else class="tt-title">Time Trial</h1>
    </main>
    <SiteFooter />
  </div>
</template>
