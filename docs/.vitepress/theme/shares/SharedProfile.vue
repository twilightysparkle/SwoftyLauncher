<script setup lang="ts">
import { computed } from "vue";
import SiteFooter from "../site/SiteFooter.vue";
import SiteHeader from "../site/SiteHeader.vue";
import UserAvatar from "../site/UserAvatar.vue";
import Waves from "../site/Waves.vue";
import { read } from "../site/api";
import { providePlace, seg, useLoad } from "../site/place";
import { useLinks } from "../links";
import Note from "../tt/Note.vue";
import { date } from "../tt/format.js";
import { fileSize, GAMES, number } from "../addons/data";

// A shared profile's link is /p/?<code>, as the launcher copies it.
const ALPHABET = "23456789abcdefghjkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ";
const isCode = (s: string) => s.length === 8 && [...s].every((c) => ALPHABET.includes(c));

const { query, ready } = providePlace("/p/");
const { to } = useLinks();
const code = computed(() => [query.code ?? "", ...Object.keys(query)].find(isCode) ?? "");
const state = useLoad(() => (code.value ? read(`/v1/shares/${seg(code.value)}`) : Promise.resolve(null)), () => code.value);
const s = computed(() => state.data);
const game = computed(() => GAMES.find((g) => g.id === s.value?.game));
const addons = computed<any[]>(() => (s.value?.addons ?? []).filter((a: any) => !a.builtin));
const builtins = computed(() => (s.value?.addons ?? []).some((a: any) => a.builtin));
const total = computed(() => addons.value.reduce((n, a) => n + (a.listed ? a.size ?? 0 : 0), 0));
const open = computed(() => `swofty://profile/${code.value}`);
const addonLink = (a: any) => `${to("/addons/")}?${new URLSearchParams(s.value.game === "f1_25" ? { addon: a.id } : { game: s.value.game, addon: a.id })}`;
</script>

<template>
  <div class="sw tt ab">
    <Waves />
    <SiteHeader />
    <main class="tt-main">
      <template v-if="ready">
        <div v-if="!code" class="tt-note" role="alert">
          <strong>Shared profile not found</strong>
          <p>The link is missing its code. Copy the whole link again.</p>
        </div>
        <Note v-else :state="state" what="Shared profile" />
        <template v-if="s">
          <header class="tt-hero ab-hero">
            <div>
              <p class="tt-quiet">Shared profile for {{ game?.name ?? s.game }}</p>
              <h1 class="tt-title">{{ s.title }}</h1>
              <p v-if="s.owner?.name" class="ab-by"><span class="tt-driver"><UserAvatar :user="s.owner" :size="26" />{{ s.owner.name }}</span></p>
            </div>
          </header>
          <div class="ab-page">
            <div>
              <h2 class="tt-sub">Addons, in load order</h2>
              <ol class="sp-addons">
                <li v-for="a in addons" :key="a.id" :class="{ 'sp-gone': !a.listed }">
                  <img v-if="a.icon" :src="a.icon" alt="" width="40" height="40" loading="lazy" />
                  <span v-else class="sp-blank" />
                  <span class="sp-text">
                    <a v-if="a.listed" :href="addonLink(a)"><strong>{{ a.name ?? a.id }}</strong></a>
                    <strong v-else>{{ a.name ?? a.id }}</strong>
                    <small v-if="!a.listed">No longer on the Addon Browser, so it's left out</small>
                    <small v-else-if="a.author">{{ a.author }}</small>
                  </span>
                  <span v-if="a.listed && a.size" class="sp-size">{{ fileSize(a.size) }}</span>
                </li>
              </ol>
              <p class="tt-quiet sp-foot">
                Each addon installs at its latest version, with the settings it has in this profile<template v-if="builtins">, and the built-in addons come with their settings too</template>.
              </p>
            </div>
            <aside class="ab-side">
              <a class="sw-btn sw-btn--go sw-btn--wide" :href="open">Open in Swofty Launcher</a>
              <p class="tt-quiet">The launcher asks before it adds anything. The profile is added as a new one, and your other profiles don't change.</p>
              <p class="tt-quiet">No launcher yet? <a :href="to('/#download')">Download Swofty Launcher</a>, start it once, then open this page again. If nothing opens, update the launcher.</p>
              <dl>
                <div><dt>Game</dt><dd>{{ game?.name ?? s.game }}</dd></div>
                <div><dt>Addons</dt><dd>{{ number(addons.length) }}</dd></div>
                <div v-if="total"><dt>Download</dt><dd>{{ fileSize(total) }}</dd></div>
                <div><dt>Added by</dt><dd>{{ number(s.installs) }} {{ s.installs === 1 ? "player" : "players" }}</dd></div>
                <div><dt>Updated</dt><dd>{{ date(s.updated_at) }}</dd></div>
              </dl>
            </aside>
          </div>
        </template>
      </template>
      <h1 v-else class="tt-title">Shared profile</h1>
    </main>
    <SiteFooter />
  </div>
</template>
