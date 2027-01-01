<script setup>
import Byline from "../../site/Byline.vue";
import AddonIcon from "../components/AddonIcon.vue";
import ElsewhereGames from "../components/ElsewhereGames.vue";
import { Icon, Spark } from "../parts.js";
import { addonHref, date, number, rejectedCount, waiting } from "../format.js";
import { usePublish } from "../composables/context.js";

const { game, store, browsing, leftAddon, creatorHref } = usePublish();
const { gameInfo } = game;
const { addons, gameAddons, loading: addonsLoading } = store;
const { query, sort, listed, elsewhere } = browsing;
const { note, addonsTitle } = leftAddon;

function openRow(a, event) {
  if (event.target.closest("a, button, input")) return;
  window.location.hash = addonHref(a);
}
</script>

<template>
  <header class="dash-head">
    <div>
      <p class="dash-kicker">{{ gameInfo.name }}</p>
      <h1 ref="addonsTitle" class="dash-title" tabindex="-1">
        Addons<span v-if="gameAddons.length" class="pub-heading-count">{{ number(gameAddons.length) }}</span>
      </h1>
    </div>
    <a class="pub-btn pub-btn--primary" href="#publish"><Icon name="plus" /><span>New addon or version</span></a>
  </header>

  <p v-if="note" class="pub-ok" role="status"><Icon name="check" />{{ note }}</p>
  <p v-if="addonsLoading && !addons.length" class="pub-card pub-quiet">Loading your addons...</p>
  <p v-else-if="!gameAddons.length" class="pub-empty">
    <Icon name="box" /><span>{{ gameInfo.name }} addons you publish show up here.</span>
  </p>
  <template v-else>
    <div class="dash-toolbar">
      <label class="pub-search">
        <Icon name="search" />
        <span class="pub-sr">Find one of your addons</span>
        <input v-model="query" class="pub-input" type="search" spellcheck="false" placeholder="Find an addon by name or id" />
      </label>
      <label class="dash-sort">
        <span>Sort by</span>
        <select v-model="sort" class="pub-input">
          <option value="updated">Recently updated</option>
          <option value="recent">Last 30 days</option>
          <option value="downloads">Downloads</option>
          <option value="stars">Stars</option>
          <option value="name">Name</option>
        </select>
      </label>
    </div>
    <p v-if="!listed.length" class="pub-quiet">No addon of yours matches "{{ query.trim() }}".</p>
    <div v-else class="pub-card dash-table-card">
      <table class="dash-table">
        <thead>
          <tr>
            <th>Addon</th>
            <th class="dash-col-status">Status</th>
            <th class="dash-col-version">Version</th>
            <th class="num">Last 30 days</th>
            <th class="num dash-col-total">Downloads</th>
            <th class="num dash-col-stars">Stars</th>
            <th class="dash-col-updated">Updated</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="a in listed" :key="a.id" @click="openRow(a, $event)">
            <td>
              <a class="dash-addon" :href="addonHref(a)">
                <AddonIcon :addon="a" kind="dash-row-icon" :size="40" lazy />
                <span class="dash-addon-text">
                  <span class="dash-row-name">{{ a.name }}</span>
                  <code>{{ a.id }}</code>
                </span>
              </a>
              <Byline v-if="a.publishers?.length > 1" class="dash-byline" :people="a.publishers" :href="creatorHref" :more="addonHref(a, 'publishers')" />
            </td>
            <td class="dash-col-status">
              <span class="dash-tags">
                <span v-if="a.unlisted" class="pub-status pub-status--muted">{{ a.unlisted_by === "swofty" ? "Unlisted by Swofty" : "Unlisted" }}</span>
                <span v-else class="pub-status pub-status--good">Listed</span>
                <span v-if="waiting(a)" class="pub-tag pub-tag--warn">{{ waiting(a) }} in review</span>
                <span v-if="rejectedCount(a)" class="pub-tag pub-tag--bad">{{ rejectedCount(a) }} rejected</span>
              </span>
            </td>
            <td class="dash-col-version"><code>{{ a.latest ? a.latest.version : "None" }}</code></td>
            <td class="num">
              <span class="dash-num-spark">
                <Spark :values="a.trend?.downloads ?? []" />
                <span>{{ number(a.downloads_30d ?? 0) }}</span>
              </span>
            </td>
            <td class="num dash-col-total">{{ number(a.downloads) }}</td>
            <td class="num dash-col-stars">{{ number(a.stars) }}</td>
            <td class="dash-col-updated">{{ a.latest ? date(a.latest.published_at) : "Never" }}</td>
          </tr>
        </tbody>
      </table>
    </div>
  </template>
  <ElsewhereGames v-if="!addonsLoading && elsewhere.length" lead="You also have" />
</template>
