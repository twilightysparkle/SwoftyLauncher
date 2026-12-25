<script setup lang="ts">
import { computed } from "vue";
import { useData } from "vitepress";
import Icon from "../Icon.vue";
import { useLinks } from "../../links";
import { data } from "../../home.data";
import { short, whole } from "./format";

const { frontmatter: fm } = useData();
const { to, asset, rel } = useLinks();

const copy = computed(() => fm.value.addons ?? {});

function fill(s = "") {
  return s
    .replaceAll("{addons}", whole(data.addons.total))
    .replaceAll("{creators}", whole(data.addons.creators))
    .replaceAll("{downloads}", short(data.addons.downloads))
    .replaceAll("{stars}", whole(data.addons.stars));
}

const rows = computed(() => {
  const top = data.addons.top;
  const half = Math.ceil(top.length / 2);
  return [top.slice(0, half), top.slice(half)].filter((r) => r.length);
});

const categoryName = (id: string) => data.addons.categories.find((c) => c.id === id)?.name ?? "Other";
</script>

<template>
  <section id="addons" data-section="addons" class="hp-section hp-addons" aria-labelledby="hp-addons-title">
    <div class="hp-addons-head">
      <p class="hp-eyebrow hp-eyebrow--center"><Icon name="puzzle" />{{ copy.eyebrow }}</p>
      <h2 id="hp-addons-title" class="hp-heading hp-heading--center" v-html="fill(copy.title)" />
      <p class="hp-text hp-text--center" v-html="fill(copy.text)" />
      <ul class="hp-cats">
        <li v-for="c in data.addons.categories" :key="c.id"><a :href="`${to('/addons/')}?category=${c.id}`">{{ c.name }}<b>{{ c.count }}</b></a></li>
      </ul>
    </div>

    <div class="hp-marquee" aria-label="Popular addons">
      <div v-for="(row, ri) in rows" :key="ri" class="hp-marquee-row" :class="{ 'hp-marquee-row--back': ri % 2 === 1 }">
        <ul class="hp-marquee-track">
          <li v-for="(a, i) in [...row, ...row]" :key="`${a.id}-${i}`" :aria-hidden="i >= row.length"><a class="hp-addon" :href="`${to('/addons/')}?addon=${encodeURIComponent(a.id)}`" :tabindex="i >= row.length ? -1 : undefined">
            <img :src="asset(a.icon)" alt="" width="56" height="56" loading="lazy" />
            <span class="hp-addon-text">
              <b>{{ a.name }}</b>
              <small>by {{ a.author }} · {{ categoryName(a.category) }}</small>
            </span>
            <span class="hp-addon-stats">
              <span><Icon name="download" />{{ short(a.downloads) }}</span>
              <span><Icon name="star" />{{ whole(a.stars) }}</span>
            </span>
          </a></li>
        </ul>
      </div>
    </div>

    <div class="hp-row hp-row--center">
      <a class="lp-btn lp-btn--coral" :href="to('/addons/')"><Icon name="puzzle" /><span>Browse addons</span></a>
      <a v-for="a in copy.actions" :key="a.text" class="lp-btn lp-btn--rose-line" :href="to(a.link)" :rel="rel(a.link)">
        <Icon :name="a.icon" /><span>{{ a.text }}</span>
      </a>
    </div>
  </section>
</template>
