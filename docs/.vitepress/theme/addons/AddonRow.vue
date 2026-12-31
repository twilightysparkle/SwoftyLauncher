<script setup lang="ts">
import Icon from "../components/Icon.vue";
import Byline from "../site/Byline.vue";
import { usePlace } from "../site/place";
import { CATEGORIES, categoryOf, short, tintOf } from "./data";
import { vHideBroken } from "./hideBroken.js";
import { shortSummary } from "./summary.js";

defineProps<{ addon: any }>();
const place = usePlace();
</script>

<template>
  <component :is="addon.publishers?.length > 1 ? 'div' : 'a'" class="ab-row" :href="addon.publishers?.length > 1 ? undefined : place.link({ addon: addon.id })">
    <img v-hide-broken :src="addon.icon" alt="" width="68" height="68" loading="lazy" />
    <span class="ab-row-text">
      <strong v-if="addon.publishers?.length > 1"><a class="ab-stretch" :href="place.link({ addon: addon.id })">{{ addon.name }}</a></strong>
      <strong v-else>{{ addon.name }}</strong>
      <small><span :style="{ color: tintOf(addon) }">{{ CATEGORIES.find((c) => c.id === categoryOf(addon))!.name }}</span> <Byline fit v-if="addon.publishers?.length > 1" :people="addon.publishers" :size="16" :href="(id) => place.link({ creator: id })" :more="place.link({ addon: addon.id })" /><template v-else>by {{ addon.publisher?.name ?? addon.author }}</template></small>
      <span>{{ shortSummary(addon.summary, addon.description) }}</span>
    </span>
    <span class="ab-row-stats">
      <span :title="`${addon.stars} stars`"><Icon name="star" />{{ short(addon.stars) }}</span>
      <span :title="`${addon.downloads} downloads`"><Icon name="download" />{{ short(addon.downloads) }}</span>
    </span>
  </component>
</template>
