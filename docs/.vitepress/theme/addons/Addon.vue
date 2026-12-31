<script setup lang="ts">
import { computed, ref } from "vue";
import Icon from "../components/Icon.vue";
import Byline from "../site/Byline.vue";
import UserAvatar from "../site/UserAvatar.vue";
import { me } from "../site/account";
import { read } from "../site/api";
import { seg, useLoad, usePlace } from "../site/place";
import { useLinks } from "../links";
import { Markdown, Trend } from "../publish/parts.js";
import Note from "../tt/Note.vue";
import { date } from "../tt/format.js";
import { CATEGORIES, categoryOf, fileSize, GAMES, number, subcategoriesOf, tintOf } from "./data";
import { vHideBroken } from "./hideBroken.js";
import { shortSummary } from "./summary.js";

const place = usePlace();
const { to } = useLinks();
const id = place.query.addon;
const state = useLoad(() => read(`/v1/addons/${seg(id)}`), () => id);
const a = computed(() => state.data);
const summary = computed(() => shortSummary(a.value?.summary, a.value?.description));
const game = computed(() => GAMES.find((g) => g.id === a.value?.game));
const category = computed(() => CATEGORIES.find((c) => c.id === categoryOf(a.value))!);
const mine = computed(() => a.value?.publishers?.some((p: any) => p.id === me.value?.user.id));
const versions = computed<any[]>(() => (a.value?.versions ?? []).filter((v: any) => !v.yanked));
const many = ref(false);
const at = ref(0);
const shot = computed(() => a.value?.media?.[at.value]);
</script>

<template>
  <nav class="tt-crumbs" aria-label="Breadcrumb">
    <a :href="place.link({})">Discover</a><Icon name="chevron" />
    <template v-if="a"><a :href="place.link({ game: a.game === 'f1_25' ? null : a.game })">{{ game?.name ?? a.game }}</a><Icon name="chevron" /></template>
    <span>{{ a?.name ?? "Addon" }}</span>
  </nav>
  <Note :state="state" what="Addon" />
  <template v-if="a">
    <header class="tt-hero ab-hero" :style="{ '--tint': tintOf(a) }">
      <img v-hide-broken :src="a.icon" alt="" width="132" height="132" />
      <div>
        <h1 class="tt-title">{{ a.name }}</h1>
        <p class="ab-by">
          <Byline v-if="a.publishers?.length > 1" :people="a.publishers" :size="26" :href="(pid) => place.link({ creator: pid })" />
          <template v-else><a v-for="p in a.publishers" :key="p.id" class="tt-driver" :href="place.link({ creator: p.id })"><UserAvatar :user="p" :size="26" />{{ p.name }}</a></template>
          <a class="ab-cat" :href="place.link({ game: a.game === 'f1_25' ? null : a.game, category: category.id })">{{ category.name }}</a>
          <template v-if="category.id === 'cars'">
            <a v-for="s in subcategoriesOf(a)" :key="s.id" class="ab-subcat" :href="place.link({ game: a.game === 'f1_25' ? null : a.game, category: 'cars', sub: s.id })">{{ s.name }}</a>
          </template>
        </p>
        <p v-if="summary" class="ab-summary">{{ summary }}</p>
      </div>
    </header>
    <div class="ab-page">
      <div>
        <figure v-if="shot" class="ab-media">
          <img v-if="shot.kind === 'image'" :src="shot.url" :alt="shot.caption || `Screenshot of ${a.name}`" />
          <video v-else-if="shot.mime?.startsWith('video/')" :key="shot.id" :src="shot.url" :poster="shot.thumb ?? undefined" controls preload="none" />
          <a v-else :href="shot.url" target="_blank" rel="noopener noreferrer"><img v-if="shot.thumb" :src="shot.thumb" alt="" /><span><Icon name="go" />Watch the video</span></a>
          <figcaption v-if="shot.caption">{{ shot.caption }}</figcaption>
        </figure>
        <div v-if="a.media.length > 1" class="ab-thumbs">
          <button v-for="(m, i) in a.media" :key="m.id" type="button" :aria-pressed="i === at" :aria-label="m.caption || `Picture ${i + 1}`" @click="at = i">
            <img v-if="m.thumb || m.kind === 'image'" :src="m.thumb ?? m.url" alt="" loading="lazy" /><Icon v-else name="go" />
          </button>
        </div>
        <Markdown class="ab-md" :text="a.description ?? ''" empty="No description yet." />
        <h2 class="tt-sub">Versions</h2>
        <ol class="ab-versions">
          <li v-for="v in many ? versions : versions.slice(0, 5)" :key="v.version">
            <p><strong>{{ v.version }}</strong><span class="tt-quiet">{{ date(v.published_at) }}</span></p>
            <Markdown class="ab-md" :text="v.changelog ?? ''" empty="No changelog." />
          </li>
        </ol>
        <button v-if="!many && versions.length > 5" type="button" class="sw-btn" @click="many = true">Show all {{ versions.length }} versions</button>
      </div>
      <aside class="ab-side">
        <a v-if="a.latest" class="sw-btn sw-btn--go sw-btn--wide" :href="`swofty://addon/${seg(a.id)}?game=${seg(a.game)}`">Open in Swofty Launcher</a>
        <p v-if="!a.latest" class="tt-quiet">The creator took every version down, so it can't be installed right now.</p>
        <template v-else>
          <p class="tt-quiet">Opens the addon in the launcher, where it installs in one click. If nothing opens, update the launcher, or search for "{{ a.name }}" in Discover.</p>
          <p class="tt-quiet">No launcher yet? <a :href="to('/#download')">Download Swofty Launcher</a>.</p>
        </template>
        <a v-if="mine" class="sw-btn sw-btn--wide" :href="`${to('/publish/')}?game=${a.game}#addon/${a.id}`">Edit addon</a>
        <dl>
          <div><dt>Downloads</dt><dd>{{ number(a.downloads) }}</dd></div>
          <div><dt>Last 30 days</dt><dd>{{ number(a.downloads_30d) }}</dd></div>
          <div><dt>Stars</dt><dd>{{ number(a.stars) }}</dd></div>
          <div v-if="a.latest"><dt>Version</dt><dd>{{ a.latest.version }}</dd></div>
          <div><dt>Updated</dt><dd>{{ date(a.updated_at) }}</dd></div>
          <div v-if="a.latest"><dt>Size</dt><dd>{{ fileSize(a.latest.size) }}</dd></div>
          <div v-if="a.latest?.launcher"><dt>Launcher</dt><dd>{{ a.latest.launcher }}</dd></div>
          <div v-if="a.latest?.coop"><dt>Co-op</dt><dd>Works in Co-op</dd></div>
        </dl>
        <Trend v-if="a.trend?.downloads?.some(Boolean)" class="ab-chart" :trend="a.trend" />
        <template v-if="a.latest?.requires?.length">
          <h3>Needs</h3>
          <p v-for="r in a.latest.requires" :key="r.id"><template v-if="r.id === 'swofty.core'">{{ r.id }}</template><a v-else :href="place.link({ addon: r.id })">{{ r.id }}</a> <span class="tt-quiet">{{ r.version }}</span></p>
        </template>
      </aside>
    </div>
  </template>
</template>
