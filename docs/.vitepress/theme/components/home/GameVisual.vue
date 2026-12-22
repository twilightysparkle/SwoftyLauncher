<script setup lang="ts">
import { ref } from "vue";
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
</template>
