<script setup>
import Subcategories from "../Subcategories.vue";
import AddonIcon from "./AddonIcon.vue";
import { Icon } from "../parts.js";
import { MARKDOWN as markdown } from "../games.js";
import { launcher, size } from "../format.js";
import { usePublish } from "../composables/context.js";

const { game: gameState, account, upload, acting } = usePublish();
const { isGroup, name: actingName } = acting;
const { game, gameInfo } = gameState;
const { me } = account;
const {
  file, preview, phase, changelog, rights, picked, subError, uploaded, subAsk, manifest, rightsText, wrongGame, existing,
  reset, pickSubcategories, publish,
} = upload;
</script>

<template>
  <div
    v-if="manifest && preview && (phase === 'publishing' || (phase === 'preview' && !wrongGame))"
    class="pub-card pub-preview"
  >
    <header class="pub-preview-head">
      <AddonIcon :addon="existing" kind="pub-addon-icon" :size="56" />
      <div class="pub-addon-title">
        <h2 class="pub-addon-name-text">{{ manifest.name }}</h2>
        <p class="pub-addon-meta"><code>{{ manifest.id }}</code></p>
      </div>
      <span v-if="manifest.level_content" class="pub-tag pub-tag--level">Level content</span>
      <span v-if="preview.new_addon" class="pub-tag pub-tag--good">New addon</span>
      <span v-else class="pub-tag">Update from {{ preview.latest }}</span>
    </header>

    <p v-if="manifest.description" class="pub-addon-summary">{{ manifest.description }}</p>

    <dl class="pub-facts">
      <div>
        <dt>Version</dt>
        <dd>
          <code>{{ manifest.version }}</code>
          <span v-if="!preview.new_addon && preview.latest" class="pub-quiet"> (was {{ preview.latest }})</span>
        </dd>
      </div>
      <div>
        <dt>Author</dt>
        <dd>{{ manifest.author }}</dd>
      </div>
      <div>
        <dt>{{ gameInfo.needsName }}</dt>
        <dd>{{ launcher(manifest.compat?.[gameInfo.needs]) }}</dd>
      </div>
      <div v-if="gameInfo.kinds && manifest.kind?.length">
        <dt>Kind</dt>
        <dd>{{ manifest.kind.join(", ") }}</dd>
      </div>
      <div v-if="manifest.category">
        <dt>Category</dt>
        <dd>{{ manifest.category }}</dd>
      </div>
      <div v-if="preview.namespace" class="pub-facts-wide">
        <dt>Namespace</dt>
        <dd>
          <code>{{ preview.namespace.name }}</code>
          <span v-if="preview.namespace.claim && isGroup" class="pub-quiet">
            (publishing claims it for {{ actingName }}; only its members can publish new ids in it)</span
          >
          <span v-else-if="preview.namespace.claim" class="pub-quiet">
            (publishing claims it for your account; only you can publish new ids in it)</span
          >
        </dd>
      </div>
      <div class="pub-facts-wide">
        <dt>File</dt>
        <dd>{{ file?.name }}, {{ size(preview.size) }}</dd>
      </div>
    </dl>

    <p v-if="manifest.level_content" class="pub-hint pub-level-note">
      Map makers can use its content in custom levels, and a level that does lists this addon and version. See
      <a :href="gameInfo.content">Level content</a>.
    </p>

    <div v-if="preview.native" class="custom-block danger pub-block pub-native">
      <p class="pub-line">
        <Icon name="alert" />
        <span v-if="game === 'overcooked_2'">
          <strong>This addon runs code inside players' games.</strong> Its <code>.dll</code> is a .NET assembly
          that Swofty Core loads into Overcooked 2 on every PC that installs it, with the same access as the game.
          Only publish code you built and trust.
        </span>
        <span v-else>
          <strong>This addon runs code inside players' games.</strong> The zip has native code (a
          <code>.dll</code> or <code>.so</code>) that loads into {{ gameInfo.name }} on every PC that installs it,
          with the same access as the game. Only publish code you built and trust.
        </span>
      </p>
    </div>

    <Subcategories v-if="subAsk" titled :model-value="picked" :disabled="phase === 'publishing'" @update:model-value="pickSubcategories">
      <p class="pub-hint">Where players find it under Cars. Pick one to three. Misc goes on its own.</p>
      <p v-if="subError" class="pub-error" role="alert"><Icon name="alert" /><span>{{ subError }}</span></p>
    </Subcategories>

    <label class="pub-label" for="pub-changelog">Changelog</label>
    <p class="pub-hint">
      <a :href="markdown">Markdown</a>. Players see it when the launcher offers them this version.
    </p>
    <textarea
      id="pub-changelog"
      v-model="changelog"
      class="pub-textarea"
      rows="5"
      :placeholder="preview.new_addon ? 'First release.' : 'What changed since ' + preview.latest + '.'"
      :disabled="phase === 'publishing'"
    ></textarea>

    <label v-if="me?.rights" class="pub-rights">
      <input v-model="rights" type="checkbox" :disabled="phase === 'publishing'" />
      <span>{{ rightsText }}</span>
    </label>

    <p class="pub-hint">Publishing as <span class="pub-strong">{{ actingName }}</span>{{ isGroup ? "" : " (you)" }}.</p>

    <div class="pub-actions">
      <button
        type="button"
        class="pub-btn pub-btn--primary"
        :disabled="phase === 'publishing' || !rights || (subAsk && !picked.length)"
        @click="publish"
      >
        <Icon name="upload" />
        <span>{{ phase === "publishing" ? (uploaded < 1 ? "Uploading " + Math.floor(uploaded * 100) + "%..." : "Publishing...") : "Publish " + manifest.version }}</span>
      </button>
      <button type="button" class="pub-btn" :disabled="phase === 'publishing'" @click="reset">
        Choose another file
      </button>
    </div>
  </div>
</template>
