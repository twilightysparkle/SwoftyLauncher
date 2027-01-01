<script setup>
import { Icon } from "../parts.js";
import { number } from "../format.js";
import { usePublish } from "../composables/context.js";

const { game, card, totals: profileTotals, acting } = usePublish();
const { isGroup } = acting;
const { gameInfo } = game;
const { author, avatarBroken } = card;
const { totals } = profileTotals;
</script>

<template>
  <aside class="dash-split-side">
    <p class="dash-side-label">What players see</p>
    <div class="pub-card pub-author-card">
      <div class="pub-author-top">
        <img v-if="author.avatar" class="pub-author-avatar" :src="author.avatar" alt="" width="72" height="72" @error="avatarBroken = true" />
        <span v-else class="pub-author-avatar" :style="author.tint" aria-hidden="true">{{ author.initial }}</span>
        <div>
          <p class="pub-author-name">{{ author.name }}</p>
          <p v-if="author.joined" class="pub-author-joined">Joined {{ author.joined }}</p>
        </div>
      </div>
      <p v-if="author.bio" class="pub-author-bio">{{ author.bio }}</p>
      <p v-else class="pub-author-bio pub-author-empty">No bio yet. Add a line or two so players know who makes these addons.</p>
      <ul v-if="author.links.length" class="pub-author-links">
        <li v-for="l in author.links" :key="l.key">
          <a v-if="l.url" class="pub-chip" :href="l.url" target="_blank" rel="noopener noreferrer">
            <Icon name="link" /><span>{{ l.label }}</span>
          </a>
          <span v-else class="pub-chip pub-chip--off" title="This link needs an https:// address">
            <Icon name="link" /><span>{{ l.label || "Untitled link" }}</span>
          </span>
        </li>
      </ul>
      <dl v-if="totals" class="pub-author-totals" :title="'Totals for ' + (isGroup ? 'its' : 'your') + ' listed ' + gameInfo.name + ' addons'">
        <div>
          <dt>Addons</dt>
          <dd>{{ number(totals.addons) }}</dd>
        </div>
        <div>
          <dt>Downloads</dt>
          <dd>{{ number(totals.downloads) }}</dd>
        </div>
        <div>
          <dt>Stars</dt>
          <dd>{{ number(totals.stars) }}</dd>
        </div>
      </dl>
    </div>
  </aside>
</template>
