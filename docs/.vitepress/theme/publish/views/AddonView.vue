<script setup>
import { computed } from "vue";
import Byline from "../../site/Byline.vue";
import Publishers from "../Publishers.vue";
import AddonIcon from "../components/AddonIcon.vue";
import OverviewTab from "./addon/OverviewTab.vue";
import VersionsTab from "./addon/VersionsTab.vue";
import DescriptionTab from "./addon/DescriptionTab.vue";
import GalleryTab from "./addon/GalleryTab.vue";
import { Icon } from "../parts.js";
import { addonHref, date, waiting } from "../format.js";
import { liveMedia } from "../composables/useGallery.js";
import { usePublish } from "../composables/context.js";

const { call, route, game, account, store, browsing, leftAddon, creatorHref, addonProfile } = usePublish();
const { finding } = addonProfile;
const { gameInfo } = game;
const { me, copublish } = account;
const { errors, loading: addonsLoading } = store;
const { addon } = browsing;

const addonTabs = computed(() =>
  addon.value
    ? [
        { id: "overview", label: "Overview", icon: "grid" },
        { id: "versions", label: "Versions", icon: "layers", count: addon.value.versions.length },
        { id: "description", label: "Description", icon: "pencil" },
        { id: "gallery", label: "Gallery", icon: "image", count: liveMedia(addon.value).length || null },
        ...(copublish.value
          ? [{ id: "publishers", label: "Publishers", icon: "user", count: addon.value.publishers?.length || null }]
          : []),
      ]
    : [],
);
</script>

<template>
  <nav class="dash-crumbs" aria-label="Breadcrumb">
    <a href="#addons">Addons</a>
    <Icon name="chevron" />
    <span aria-current="page">{{ addon?.name ?? route.id }}</span>
  </nav>

  <p v-if="!addon && (addonsLoading || finding)" class="pub-card pub-quiet">Loading {{ route.id }}...</p>
  <p v-else-if="!addon" class="pub-empty">
    <Icon name="box" />
    <span>None of your {{ gameInfo.name }} addons is <code>{{ route.id }}</code>. <a href="#addons">See your addons</a>.</span>
  </p>

  <template v-else>
    <header class="pub-card dash-addon-head">
      <AddonIcon :addon="addon" kind="dash-addon-icon" :size="80" />
      <div class="dash-addon-title">
        <h1 class="dash-title">{{ addon.name }}</h1>
        <p class="dash-addon-meta">
          <code>{{ addon.id }}</code>
          <span>{{ addon.latest ? "v" + addon.latest.version : "No live version" }}</span>
          <span v-if="addon.latest">Updated {{ date(addon.latest.published_at) }}</span>
          <span v-if="addon.unlisted" class="pub-status pub-status--muted">{{ addon.unlisted_by === "swofty" ? "Unlisted by Swofty" : "Unlisted" }}</span>
          <span v-else class="pub-status pub-status--good">Listed</span>
          <span v-if="waiting(addon)" class="pub-tag pub-tag--warn">{{ waiting(addon) }} waiting for review</span>
          <span v-if="addon.level_content" class="pub-tag pub-tag--level">Level content</span>
          <span v-if="addon.latest?.native" class="pub-tag pub-tag--native">{{ gameInfo.codeTag }}</span>
        </p>
        <p v-if="addon.publishers?.length > 1" class="dash-addon-summary">
          <Byline :people="addon.publishers" :size="24" :href="creatorHref" :more="addonHref(addon, 'publishers')" />
        </p>
        <p v-if="addon.summary" class="dash-addon-summary">{{ addon.summary }}</p>
      </div>
      <div class="dash-addon-actions">
        <a class="pub-btn pub-btn--primary" href="#publish"><Icon name="upload" /><span>Publish a version</span></a>
      </div>
    </header>

    <nav class="dash-tabs" aria-label="Addon">
      <a
        v-for="t in addonTabs"
        :key="t.id"
        class="dash-tab"
        :class="{ on: route.tab === t.id }"
        :href="addonHref(addon, t.id)"
        :aria-current="route.tab === t.id ? 'page' : undefined"
      >
        <Icon :name="t.icon" /><span>{{ t.label }}</span><span v-if="t.count" class="dash-tab-count">{{ t.count }}</span>
      </a>
    </nav>

    <p v-if="errors[addon.id]" class="pub-error" role="alert">
      <Icon name="alert" /><span>{{ errors[addon.id] }}</span>
    </p>

      <OverviewTab v-if="route.tab === 'overview'" :addon="addon" />

      <Publishers
        v-else-if="route.tab === 'publishers'"
        :key="addon.id"
        :addon="addon"
        :me="me"
        :call="call"
        :changed="leftAddon.changed"
        :left="leftAddon.left"
        :lost="leftAddon.lost"
      />

      <VersionsTab v-else-if="route.tab === 'versions'" :addon="addon" />

      <DescriptionTab v-else-if="route.tab === 'description'" :addon="addon" />

      <GalleryTab v-else-if="route.tab === 'gallery'" :addon="addon" />
    </template>
</template>
