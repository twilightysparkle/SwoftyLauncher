<script setup>
import PublishedNotice from "../components/PublishedNotice.vue";
import UploadDrop from "../components/UploadDrop.vue";
import UploadPreview from "../components/UploadPreview.vue";
import { computed } from "vue";
import { Icon, plural } from "../parts.js";
import { gameName } from "../games.js";
import { usePublish } from "../composables/context.js";

const { game: gameState, account, upload, acting } = usePublish();
const { isGroup, name: actingName } = acting;
const { game, gameInfo } = gameState;
const { me } = account;
const { file, phase, error, fileInfo, previewGame, wrongGame, reset, otherProfile, publishAsOther } = upload;

const namespaceList = computed(() => {
  const ns = me.value?.namespaces;
  if (!ns) return [];
  return ns.username && !ns.own.includes(ns.username) ? [...ns.own, ns.username] : ns.own;
});
</script>

<template>
  <header class="dash-head">
    <div>
      <p class="dash-kicker">{{ gameInfo.name }}</p>
      <h1 class="dash-title">Publish</h1>
      <p class="dash-lede">A new addon, or a new version of an existing one.</p>
      <p class="dash-lede">Publishing as <span class="pub-strong">{{ actingName }}</span>{{ isGroup ? "" : " (you)" }}.</p>
    </div>
  </header>

  <div class="dash-split">
    <div class="dash-split-main">
      <PublishedNotice />

      <UploadDrop />

      <p v-if="error" class="pub-error" role="alert">
        <Icon name="alert" />
        <span><template v-if="file">{{ file.name }}: </template>{{ error }}
          <button v-if="otherProfile" type="button" class="pub-text-btn" @click="publishAsOther">Switch to {{ otherProfile.name }}</button></span>
      </p>

      <div
        v-if="wrongGame && (phase === 'preview' || phase === 'idle')"
        class="custom-block warning pub-block pub-wrong-game"
        role="alert"
      >
        <p class="pub-line">
          <Icon name="alert" />
          <span>
            <strong>{{ fileInfo.name }} is an {{ gameName(previewGame) }} addon, and this is {{ gameInfo.name }}.</strong>
            <template v-if="previewGame === 'f1_25'">
              Its <code>swofty.json</code> doesn't set <code>compat.game</code> to <code>"{{ game }}"</code>, so the
              registry publishes it for F1 25.
            </template>
            <template v-else>
              Its <code>swofty.json</code> sets <code>compat.game</code> to <code>"{{ previewGame }}"</code>.
            </template>
            Publish it from {{ gameName(previewGame) }}.
          </span>
        </p>
        <div class="pub-actions">
          <button type="button" class="pub-btn pub-btn--primary" @click="game = previewGame">
            <span>Switch to {{ gameName(previewGame) }}</span>
          </button>
          <button type="button" class="pub-btn" @click="reset">Choose another file</button>
        </div>
      </div>

      <UploadPreview />
    </div>

    <aside class="dash-split-side">
      <section class="pub-card dash-mini">
        <h2 class="dash-card-title">How it works</h2>
        <ol class="dash-steps">
          <li>
            <span class="dash-step-n">1</span>
            <span>
              <strong>Zip your addon</strong> with <code>swofty.json</code> at its root. See
              <a :href="gameInfo.docs">{{ gameInfo.docsName }}</a>.
            </span>
          </li>
          <li>
            <span class="dash-step-n">2</span>
            <span><strong>Drop it here</strong> and check what the registry read: the id, version, what it needs and whether it runs code.</span>
          </li>
          <li>
            <span class="dash-step-n">3</span>
            <span><strong>Swofty reviews it.</strong> Once it's approved, it's in Discover and players who have it get the update offered.</span>
          </li>
        </ol>
      </section>
      <section v-if="me?.namespaces" class="pub-card dash-mini">
        <h2 class="dash-card-title">Namespaces</h2>
        <p class="dash-card-text">
          New addon ids are <code>namespace.name</code>.
          <template v-if="namespaceList.length">
            {{ isGroup ? "Its namespaces" : "Yours" }}: <template v-for="(n, i) in namespaceList" :key="n"><template v-if="i">, </template><code>{{ n }}</code></template>.
          </template>
          <template v-if="me.namespaces.claims_left">
            You can claim {{ plural(me.namespaces.claims_left, "more namespace", "more namespaces") }} for a team or
            brand name.
          </template>
        </p>
      </section>
    </aside>
  </div>
</template>
