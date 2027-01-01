<script setup>
import ModPacks from "../ModPacks.vue";
import { Icon } from "../parts.js";
import { PACK_GAME } from "../modpacksApi.js";
import { usePublish } from "../composables/context.js";

const { call, game: gameState, account, modPacks, acting } = usePublish();
const { isGroup } = acting;
const { game } = gameState;
const { me } = account;
const { packs, has, reload } = modPacks;
</script>

<template>
  <p v-if="isGroup" class="pub-quiet">Mod packs belong to you, not to a publisher. Switch to yourself to see them.</p>
  <ModPacks v-else-if="has" :mine="packs" :me="me" :call="call" :reload="reload" />
  <p v-else-if="game === PACK_GAME && packs?.error" class="pub-field-error" role="alert">
    <Icon name="alert" /><span>{{ packs.error }}</span>
    <button type="button" class="pub-text-btn" @click="reload">Try again</button>
  </p>
  <p v-else-if="packs" class="pub-quiet">Mod packs are made by Headline Creators, for F1 25.</p>
</template>
