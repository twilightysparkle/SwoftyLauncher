<script setup lang="ts">
import { computed } from "vue";
import Icon from "../components/Icon.vue";
import UserAvatar from "../site/UserAvatar.vue";
import { me } from "../site/account";
import { read } from "../site/api";
import { seg, useLoad, usePlace } from "../site/place";
import { useLinks } from "../links";
import Note from "../tt/Note.vue";
import AddonRow from "./AddonRow.vue";
import { GAMES, short, sorted } from "./data";

const place = usePlace();
const { to } = useLinks();
const id = place.query.creator;

// The registry answers per game; the page shows a creator's whole catalogue.
const state = useLoad(async () => {
  const pages = await Promise.all(GAMES.map((g) => read(`/v1/publishers/${seg(id)}?game=${g.id}`).catch((e) => e)));
  const found = pages.map((p, i) => ({ ...GAMES[i], page: p })).filter((g) => g.page?.id);
  if (!found.length) throw pages[0];
  const with_addons = found.filter((g) => g.page.addons.length);
  return { who: found[0].page, games: with_addons };
}, () => id);

const sum = (key: string) => state.data.games.reduce((n: number, g: any) => n + (g.page.totals?.[key] ?? 0), 0);
const joined = computed(() =>
  state.data.who.joined ? new Date(state.data.who.joined).toLocaleDateString("en-AU", { month: "long", year: "numeric" }) : "",
);
const group = computed(() => state.data.who.kind === "group");
const people = computed(() => (group.value ? state.data.who.members : state.data.who.groups) ?? []);
const own = computed(() => me.value && (me.value.user.id === id || (group.value && people.value.some((p: any) => p.id === me.value!.user.id))));
const editHref = computed(() => `${to("/publish/")}?as=${seg(id)}#profile`);
const safe = (url: string) => /^https?:\/\//i.test(url);
</script>

<template>
  <nav class="tt-crumbs" aria-label="Breadcrumb"><a :href="place.link({ view: 'creators', game: place.query.game })">Creators</a><Icon name="chevron" /><span>{{ state.data?.who.name ?? "Creator" }}</span></nav>
  <Note :state="state" what="Creator" />
  <template v-if="state.data">
    <header class="tt-hero ab-creator">
      <UserAvatar :user="state.data.who" :size="132" />
      <div>
        <h1 class="tt-title">{{ state.data.who.name }}</h1>
        <p class="tt-figures">
          <span><b>{{ sum("addons") }}</b> addons</span>
          <span><b>{{ short(sum("downloads")) }}</b> downloads</span>
          <span><b>{{ short(sum("downloads_30d")) }}</b> in 30 days</span>
          <span><b>{{ short(sum("stars")) }}</b> stars</span>
        </p>
        <p v-if="state.data.who.bio" class="ab-bio">{{ state.data.who.bio }}</p>
        <p class="ab-links">
          <template v-for="l in state.data.who.links" :key="l.url"><a v-if="safe(l.url)" :href="l.url" target="_blank" rel="noopener noreferrer nofollow">{{ l.label }}</a></template>
          <span v-if="joined" class="tt-quiet">Publishing since {{ joined }}</span>
        </p>
      </div>
      <a v-if="own" class="sw-btn" :href="editHref">Edit profile</a>
    </header>
    <section v-if="people.length">
      <h2 class="tt-sub">{{ group ? "Members" : "Publishers" }}</h2>
      <ul class="ab-members">
        <li v-for="p in people" :key="p.id">
          <a :href="place.link({ creator: p.id, game: place.query.game })"><UserAvatar :user="p" :size="40" /><span>{{ p.name }}</span></a>
        </li>
      </ul>
    </section>
    <p v-if="!state.data.games.length" class="tt-quiet">No addons yet.</p>
    <section v-for="g in state.data.games" :key="g.id">
      <h2 class="tt-sub">{{ g.name }}</h2>
      <ul class="ab-list"><li v-for="a in sorted(g.page.addons, 'downloads')" :key="a.id"><AddonRow :addon="a" /></li></ul>
    </section>
  </template>
</template>
