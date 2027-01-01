<script setup>
import { computed } from "vue";
import { Icon } from "../parts.js";
import { usePublish } from "../composables/context.js";

const { game, route, store, attention, modPacks, form, card, acting } = usePublish();
const { isGroup } = acting;
const { gameInfo } = game;
const { gameAddons } = store;
const { author, avatarBroken } = card;
const hasModPacks = modPacks.has;
const profileDirty = form.dirty;

const nav = computed(() => [
  { id: "overview", label: "Overview", icon: "grid", on: route.view === "overview", count: attention.attention.value.length || null, tone: "warn" },
  { id: "addons", label: "Addons", icon: "box", on: route.view === "addons" || route.view === "addon", count: gameAddons.value.length || null },
  ...(hasModPacks.value ? [{ id: "modpacks", label: "Mod packs", icon: "layers", on: route.view === "modpacks" }] : []),
  { id: "publish", label: "Publish", icon: "upload", on: route.view === "publish" },
  ...(isGroup.value ? [{ id: "members", label: "Members", icon: "users", on: route.view === "members" }] : []),
  { id: "profile", label: isGroup.value ? "Publisher profile" : "Creator profile", icon: "user", on: route.view === "profile", dot: profileDirty.value },
]);
</script>

<template>
  <aside class="dash-side">
    <slot />
    <nav class="dash-nav" aria-label="Publishing">
      <a
        v-for="n in nav"
        :key="n.id"
        class="dash-link"
        :class="{ on: n.on }"
        :href="'#' + n.id"
        :aria-current="n.on ? 'page' : undefined"
      >
        <Icon :name="n.icon" />
        <span class="dash-link-text">{{ n.label }}</span>
        <span v-if="n.count" class="dash-link-count" :class="n.tone && 'dash-link-count--' + n.tone">{{ n.count }}</span>
        <span v-if="n.dot" class="dash-link-dot" title="Unsaved changes"></span>
      </a>
    </nav>
    <div class="dash-side-card">
      <img v-if="author.avatar" class="pub-avatar" :src="author.avatar" alt="" width="40" height="40" @error="avatarBroken = true" />
      <span v-else class="pub-avatar" :style="author.tint" aria-hidden="true">{{ author.initial }}</span>
      <span class="dash-side-who">
        <span class="dash-side-name">{{ author.name }}</span>
        <span class="dash-side-role"><Icon name="check" />{{ isGroup ? "Publisher account" : "Addon Creator" }}</span>
      </span>
    </div>
    <a class="dash-side-doc" :href="gameInfo.docs">
      <Icon name="book" /><span>{{ gameInfo.docsName }}</span><Icon name="external" />
    </a>
  </aside>
</template>
