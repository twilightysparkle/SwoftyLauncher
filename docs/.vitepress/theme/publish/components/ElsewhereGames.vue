<script setup>
import { plural } from "../parts.js";
import { usePublish } from "../composables/context.js";

defineProps({ lead: { type: String, required: true } });

const { game: gameState, browsing } = usePublish();
const { game } = gameState;
const { elsewhere } = browsing;
</script>

<template>
  <p class="pub-hint dash-elsewhere">
    {{ lead }}
    <template v-for="(g, i) in elsewhere" :key="g.id"
      ><template v-if="i">{{ i === elsewhere.length - 1 ? " and " : ", " }}</template
      ><button type="button" class="pub-text-btn" @click="game = g.id">{{ plural(g.count, g.name + " addon") }}</button></template
    >.
  </p>
</template>
