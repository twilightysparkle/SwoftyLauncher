<script setup>
import { computed } from "vue";
import Invitations from "../Invitations.vue";
import AddonIcon from "../components/AddonIcon.vue";
import ElsewhereGames from "../components/ElsewhereGames.vue";
import { Icon, Trend, plural } from "../parts.js";
import { addonHref, changelogLine, date, number, statusOf, waiting } from "../format.js";
import { SORTS } from "../composables/useAddonBrowsing.js";
import { usePublish } from "../composables/context.js";

const { route, game, account, card, store, browsing, attention: todo } = usePublish();
const { gameInfo } = game;
const { invitable } = account;
const { author } = card;
const { addons, gameAddons, loading: addonsLoading } = store;
const { elsewhere } = browsing;
const { attention } = todo;

const sums = computed(() => {
  const out = { downloads: 0, d30: 0, stars: 0, listed: 0, waiting: 0 };
  for (const a of gameAddons.value) {
    out.downloads += a.downloads ?? 0;
    out.d30 += a.downloads_30d ?? 0;
    out.stars += a.stars ?? 0;
    if (!a.unlisted) out.listed += 1;
    out.waiting += waiting(a);
  }
  return out;
});

const totalTrend = computed(() => {
  const byDay = new Map();
  for (const a of gameAddons.value) {
    (a.trend?.days ?? []).forEach((d, i) => byDay.set(d, (byDay.get(d) ?? 0) + (a.trend.downloads?.[i] ?? 0)));
  }
  const days = [...byDay.keys()].sort();
  return { days, downloads: days.map((d) => byDay.get(d)) };
});

const week = computed(() => {
  const v = totalTrend.value.downloads;
  const now = v.slice(-7).reduce((a, b) => a + b, 0);
  const before = v.slice(-14, -7).reduce((a, b) => a + b, 0);
  return { now, change: before > 0 ? Math.round(((now - before) / before) * 100) : null };
});

const topAddons = computed(() => [...gameAddons.value].sort(SORTS.recent).slice(0, 5));

function share(a) {
  const top = topAddons.value[0]?.downloads_30d ?? 0;
  return top > 0 ? Math.max(2, Math.round(((a.downloads_30d ?? 0) / top) * 100)) : 0;
}

const recentVersions = computed(() =>
  gameAddons.value
    .flatMap((a) => a.versions.map((version) => ({ addon: a, version })))
    .sort((x, y) => (y.version.published_at ?? "").localeCompare(x.version.published_at ?? ""))
    .slice(0, 6),
);
</script>

<template>
  <Invitations v-if="invitable" :target="route.tab === 'invitations'" />

  <header class="dash-head">
    <div>
      <p class="dash-kicker">{{ gameInfo.name }} · Overview</p>
      <h1 class="dash-title">Welcome back, {{ author.name }}</h1>
    </div>
    <a class="pub-btn pub-btn--primary" href="#publish"><Icon name="upload" /><span>Publish</span></a>
  </header>

  <p v-if="addonsLoading && !addons.length" class="pub-card pub-quiet">Loading your addons...</p>

  <section v-else-if="!gameAddons.length" class="pub-card dash-start">
    <span class="dash-start-icon"><Icon name="box" /></span>
    <h2 class="dash-card-title">Publish your first {{ gameInfo.name }} addon</h2>
    <p class="dash-card-text">
      Zip your addon folder with <code>swofty.json</code> at its root and drop it on the Publish page. Swofty
      reviews it, then it's in Discover. See <a :href="gameInfo.docs">{{ gameInfo.docsName }}</a>.
    </p>
    <div class="pub-actions">
      <a class="pub-btn pub-btn--primary" href="#publish"><Icon name="upload" /><span>Publish an addon</span></a>
    </div>
    <ElsewhereGames v-if="elsewhere.length" lead="You have" />
  </section>

  <template v-else>
    <div class="dash-kpis">
      <div class="dash-kpi">
        <span class="dash-kpi-label"><Icon name="download" />Downloads</span>
        <span class="dash-kpi-value">{{ number(sums.downloads) }}</span>
        <span class="dash-kpi-sub">{{ number(sums.d30) }} in the last 30 days</span>
      </div>
      <div class="dash-kpi">
        <span class="dash-kpi-label"><Icon name="trend" />Last 7 days</span>
        <span class="dash-kpi-value">{{ number(week.now) }}</span>
        <span v-if="week.change !== null" class="dash-kpi-sub" :class="week.change >= 0 ? 'dash-up' : 'dash-down'">
          {{ week.change >= 0 ? "Up" : "Down" }} {{ Math.abs(week.change) }}% on the week before
        </span>
        <span v-else class="dash-kpi-sub">No downloads the week before</span>
      </div>
      <div class="dash-kpi">
        <span class="dash-kpi-label"><Icon name="star" />Stars</span>
        <span class="dash-kpi-value">{{ number(sums.stars) }}</span>
        <span class="dash-kpi-sub">across {{ plural(gameAddons.length, "addon") }}</span>
      </div>
      <div class="dash-kpi">
        <span class="dash-kpi-label"><Icon name="box" />Addons</span>
        <span class="dash-kpi-value">{{ number(gameAddons.length) }}</span>
        <span class="dash-kpi-sub">
          {{ sums.listed }} listed<template v-if="sums.waiting"> · {{ sums.waiting }} waiting for review</template>
        </span>
      </div>
    </div>

    <div class="dash-grid">
      <section class="pub-card dash-chart">
        <div class="dash-card-head">
          <div>
            <h2 class="dash-card-title">Downloads by day</h2>
            <p class="dash-card-sub">All your {{ gameInfo.name }} addons, last {{ totalTrend.days.length }} days</p>
          </div>
          <span class="dash-card-num">{{ number(sums.d30) }}</span>
        </div>
        <Trend v-if="totalTrend.days.length" :trend="totalTrend" :width="640" :height="150" />
        <p v-else class="pub-quiet">No downloads yet.</p>
      </section>

      <section class="pub-card dash-attention">
        <div class="dash-card-head">
          <h2 class="dash-card-title">Needs your attention</h2>
          <span v-if="attention.length" class="dash-link-count dash-link-count--warn">{{ attention.length }}</span>
        </div>
        <ul v-if="attention.length" class="dash-list">
          <li v-for="t in attention" :key="t.key">
            <a class="dash-todo" :class="'dash-todo--' + t.tone" :href="t.href">
              <span class="dash-todo-icon"><Icon :name="t.icon" /></span>
              <span class="dash-todo-body">
                <span class="dash-todo-title">{{ t.title }}</span>
                <span class="dash-todo-text">{{ t.text }}</span>
              </span>
              <Icon name="chevron" class="dash-todo-go" />
            </a>
          </li>
        </ul>
        <p v-else class="dash-clear"><Icon name="check" /><span>Nothing needs you right now.</span></p>
      </section>
    </div>

    <div class="dash-grid dash-grid--even">
      <section class="pub-card">
        <div class="dash-card-head">
          <div>
            <h2 class="dash-card-title">Top addons</h2>
            <p class="dash-card-sub">Downloads in the last 30 days</p>
          </div>
          <a class="pub-text-btn" href="#addons"><span>All addons</span><Icon name="arrow" /></a>
        </div>
        <ol class="dash-list dash-top">
          <li v-for="(a, i) in topAddons" :key="a.id">
            <a class="dash-row" :href="addonHref(a)">
              <span class="dash-rank">{{ i + 1 }}</span>
              <AddonIcon :addon="a" kind="dash-row-icon" :size="36" lazy />
              <span class="dash-row-main">
                <span class="dash-row-name">{{ a.name }}</span>
                <span class="dash-bar"><i :style="{ width: share(a) + '%' }"></i></span>
              </span>
              <span class="dash-row-num">{{ number(a.downloads_30d ?? 0) }}</span>
            </a>
          </li>
        </ol>
      </section>

      <section class="pub-card">
        <div class="dash-card-head">
          <div>
            <h2 class="dash-card-title">Recent versions</h2>
            <p class="dash-card-sub">The latest on your addons</p>
          </div>
        </div>
        <ol class="dash-list">
          <li v-for="r in recentVersions" :key="r.addon.id + '@' + r.version.version">
            <a class="dash-row" :href="addonHref(r.addon, 'versions')">
              <AddonIcon :addon="r.addon" kind="dash-row-icon" :size="36" lazy />
              <span class="dash-row-main">
                <span class="dash-row-name">{{ r.addon.name }} <code>{{ r.version.version }}</code></span>
                <span class="dash-row-sub">{{ changelogLine(r.version) || "No changelog" }}</span>
              </span>
              <span class="dash-row-side">
                <span v-if="statusOf(r.version) === 'pending'" class="pub-status pub-status--warn">Pending</span>
                <span v-else-if="statusOf(r.version) === 'rejected'" class="pub-status pub-status--bad">Rejected</span>
                <span v-else-if="r.version.yanked" class="pub-status pub-status--warn">Yanked</span>
                <span v-else class="pub-status pub-status--good">Approved</span>
                <span class="dash-row-date">{{ date(r.version.published_at) }}</span>
              </span>
            </a>
          </li>
        </ol>
      </section>
    </div>
  </template>
</template>
