<script setup lang="ts">
import { computed } from "vue";
import SiteFooter from "../site/SiteFooter.vue";
import SiteHeader from "../site/SiteHeader.vue";
import Waves from "../site/Waves.vue";
import { providePlace } from "../site/place";
import { useLinks } from "../links";
import Addon from "./Addon.vue";
import Browse from "./Browse.vue";
import Creator from "./Creator.vue";
import Creators from "./Creators.vue";
import { GAMES } from "./data";

const { place, query, ready } = providePlace("/addons/");
const { asset } = useLinks();
const game = computed(() => GAMES.find((g) => g.id === query.game)?.id ?? "f1_25");
const creators = computed(() => query.view === "creators");
const gameLink = (id: string) => place.link({ game: id === "f1_25" ? null : id, view: query.view });
</script>

<template>
  <div class="sw tt ab">
    <Waves />
    <SiteHeader />
    <main class="tt-main">
      <template v-if="ready">
        <Addon v-if="query.addon" :key="query.addon" />
        <Creator v-else-if="query.creator" :key="query.creator" />
        <template v-else>
          <header class="ab-head">
            <h1 class="tt-title">{{ creators ? "Creators" : "Addon Browser" }}</h1>
            <nav aria-label="View">
              <a :href="place.link({ game: query.game })" :aria-current="creators ? undefined : 'page'">Addons</a>
              <a :href="place.link({ game: query.game, view: 'creators' })" :aria-current="creators ? 'page' : undefined">Creators</a>
            </nav>
          </header>
          <nav class="tt-tabs ab-games" aria-label="Game">
            <a v-for="g in GAMES" :key="g.id" :href="gameLink(g.id)" :aria-current="g.id === game ? 'page' : undefined"><img :src="asset(g.art)" alt="" width="28" height="28" />{{ g.name }}</a>
          </nav>
          <Creators v-if="creators" :game="game" />
          <Browse v-else :key="game" :game="game" />
        </template>
      </template>
      <h1 v-else class="tt-title">Addon Browser</h1>
    </main>
    <SiteFooter />
  </div>
</template>
