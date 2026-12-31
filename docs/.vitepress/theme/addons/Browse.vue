<script setup lang="ts">
import { computed, ref, watch } from "vue";
import Icon from "../components/Icon.vue";
import Note from "../tt/Note.vue";
import Segments from "../tt/Segments.vue";
import { useLoad, usePlace } from "../site/place";
import Byline from "../site/Byline.vue";
import AddonRow from "./AddonRow.vue";
import { CATEGORIES, categoryOf, listAddons, short, SORTS, sorted, SUBCATEGORIES, subcategoriesOf } from "./data";
import { vHideBroken } from "./hideBroken.js";

const props = defineProps<{ game: string }>();
const place = usePlace();
const state = useLoad(() => listAddons(props.game), () => props.game);
const search = ref(place.query.q ?? "");
const shown = ref(40);
const sort = computed(() => place.query.sort ?? "stars");
const category = computed(() => {
  const id = place.query.category === "liveries" ? "cars" : place.query.category;
  return CATEGORIES.find((c) => c.id === id);
});
const all = computed<any[]>(() => state.data ?? []);
const cars = computed(() => (category.value?.id === "cars" ? all.value.filter((a) => categoryOf(a) === "cars") : []));
const subs = computed(() =>
  SUBCATEGORIES.map((s) => ({ ...s, count: cars.value.filter((a) => subcategoriesOf(a).some((x) => x.id === s.id)).length })).filter((s) => s.count),
);
const sub = computed(() => subs.value.find((s) => s.id === place.query.sub));

watch(search, (q) => place.set({ q: q.trim() || null }));
watch(() => [props.game, sort.value, category.value, sub.value?.id, search.value], () => (shown.value = 40));

const words = computed(() => search.value.trim().toLowerCase().split(/\s+/).filter(Boolean));
const found = computed(() =>
  sorted(
    all.value.filter((a) => {
      if (category.value && categoryOf(a) !== category.value.id) return false;
      if (sub.value && !subcategoriesOf(a).some((x) => x.id === sub.value!.id)) return false;
      const by = a.publishers?.length ? a.publishers.map((p: any) => p.name).join(" ") : (a.publisher?.name ?? a.author);
      const text = `${a.name} ${a.id} ${by} ${a.summary}`.toLowerCase();
      return words.value.every((w) => text.includes(w));
    }),
    sort.value,
  ),
);

const groups = computed(() =>
  CATEGORIES.map((c) => {
    const list = all.value.filter((a) => categoryOf(a) === c.id);
    return { ...c, count: list.length, top: sorted(list, "stars").slice(0, 3) };
  }).filter((c) => c.count),
);
const trending = computed(() => [...all.value].sort((a, b) => b.downloads_30d - a.downloads_30d).slice(0, 4));
const cover = (a: any) => {
  const picture = a.media?.find((m: any) => m.kind === "image");
  return picture?.thumb ?? picture?.url ?? a.icon;
};
const front = computed(() => !words.value.length && !category.value);
</script>

<template>
  <div class="ab-tools">
    <label class="tt-search ab-search"><Icon name="search" /><input v-model="search" type="search" placeholder="Search addons and creators" aria-label="Search addons and creators" /></label>
    <Segments label="Sort by" show :options="SORTS" :model-value="sort" @update:model-value="place.set({ sort: $event === 'stars' ? null : $event })" />
  </div>
  <Note :state="state" what="Addons" />

  <template v-if="front && all.length">
    <h2 class="tt-sub">Browse by category</h2>
    <ul class="ab-cats">
      <li v-for="c in groups" :key="c.id">
        <a :href="place.link({ game: place.query.game, category: c.id })" :style="{ '--tint': c.tint }">
          <strong>{{ c.name }}</strong><span>{{ c.count }} {{ c.count === 1 ? "addon" : "addons" }}</span>
          <span class="ab-cat-icons"><img v-for="a in c.top" :key="a.id" v-hide-broken :src="a.icon" alt="" width="36" height="36" loading="lazy" /></span>
          <Icon :name="c.icon" />
        </a>
      </li>
    </ul>
    <h2 class="tt-sub">Trending this month</h2>
    <ol class="ab-trend">
      <li v-for="(a, i) in trending" :key="a.id">
        <div v-if="a.publishers?.length > 1" class="ab-tile">
          <img v-hide-broken :src="cover(a)" alt="" loading="lazy" />
          <b>{{ i + 1 }}</b>
          <span><strong><a class="ab-stretch" :href="place.link({ addon: a.id })">{{ a.name }}</a></strong><small>{{ short(a.downloads_30d) }} downloads <Byline fit :people="a.publishers" :size="16" :href="(id) => place.link({ creator: id })" :more="place.link({ addon: a.id })" /></small></span>
        </div>
        <a v-else class="ab-tile" :href="place.link({ addon: a.id })">
          <img v-hide-broken :src="cover(a)" alt="" loading="lazy" />
          <b>{{ i + 1 }}</b>
          <span><strong>{{ a.name }}</strong><small>{{ short(a.downloads_30d) }} downloads by {{ a.publisher?.name ?? a.author }}</small></span>
        </a>
      </li>
    </ol>
  </template>

  <template v-if="state.data">
    <header class="ab-list-head">
      <h2 class="tt-sub">{{ category ? category.name : front ? "All addons" : "Results" }}</h2>
      <span class="tt-quiet">{{ found.length }}</span>
      <a v-if="category" class="tt-quiet" :href="place.link({ game: place.query.game })">Show all categories</a>
    </header>
    <nav v-if="subs.length" class="ab-subs" aria-label="Subcategory">
      <a :href="place.link({ ...place.query, sub: null })" :aria-current="sub ? undefined : 'true'">All <span>{{ cars.length }}</span></a>
      <a v-for="s in subs" :key="s.id" :href="place.link({ ...place.query, sub: s.id })" :aria-current="sub?.id === s.id ? 'true' : undefined">{{ s.name }} <span>{{ s.count }}</span></a>
    </nav>
    <ul class="ab-list"><li v-for="a in found.slice(0, shown)" :key="a.id"><AddonRow :addon="a" /></li></ul>
    <button v-if="found.length > shown" type="button" class="sw-btn tt-load" @click="shown += 40">Show more addons</button>
    <Note v-if="!found.length" title="Nothing matches" text="Try another word, or another game." />
  </template>
</template>
