<script setup lang="ts">
import Icon from "../components/Icon.vue";
import { usePlace } from "../site/place";
import { CATEGORIES, categoryOf, short, tintOf } from "./data";

defineProps<{ addon: any }>();
const place = usePlace();
</script>

<template>
  <a class="ab-row" :href="place.link({ addon: addon.id })">
    <img :src="addon.icon" alt="" width="68" height="68" loading="lazy" />
    <span class="ab-row-text">
      <strong>{{ addon.name }}</strong>
      <small><span :style="{ color: tintOf(addon) }">{{ CATEGORIES.find((c) => c.id === categoryOf(addon))!.name }}</span> by {{ addon.publisher?.name ?? addon.author }}</small>
      <span>{{ addon.summary }}</span>
    </span>
    <span class="ab-row-stats">
      <span :title="`${addon.stars} stars`"><Icon name="star" />{{ short(addon.stars) }}</span>
      <span :title="`${addon.downloads} downloads`"><Icon name="download" />{{ short(addon.downloads) }}</span>
    </span>
  </a>
</template>
