<script setup>
import { Icon, Markdown } from "../../parts.js";
import { MARKDOWN as markdown } from "../../games.js";
import { usePublish } from "../../composables/context.js";

defineProps({ addon: { type: Object, required: true } });

const { drafts, savedText, saving, savedNote, save } = usePublish().descriptions;
</script>

<template>
  <section class="pub-card">
    <div class="dash-card-head">
      <div>
        <h2 class="dash-card-title">Description</h2>
        <p class="dash-card-sub">
          <a :href="markdown">Markdown</a>, with tables and columns. Discover shows it on the addon's
          page; the preview shows it the way the launcher does.
        </p>
      </div>
    </div>
    <div class="pub-editor">
      <div class="pub-editor-pane">
        <label class="pub-pane-label" :for="'desc-' + addon.id">Write</label>
        <textarea
          :id="'desc-' + addon.id"
          v-model="drafts[addon.id]"
          class="pub-textarea"
          rows="18"
          placeholder="What the addon does, how to use it, what it needs."
          @input="savedNote[addon.id] = false"
        ></textarea>
      </div>
      <div class="pub-editor-pane">
        <span class="pub-pane-label">Preview</span>
        <Markdown :text="drafts[addon.id] ?? ''" empty="The description is empty." />
      </div>
    </div>
    <div class="pub-actions">
      <button
        type="button"
        class="pub-btn pub-btn--primary"
        :disabled="saving[addon.id] || drafts[addon.id] === savedText[addon.id]"
        @click="save(addon)"
      >
        {{ saving[addon.id] ? "Saving..." : "Save description" }}
      </button>
      <button
        v-if="drafts[addon.id] !== savedText[addon.id]"
        type="button"
        class="pub-btn"
        :disabled="saving[addon.id]"
        @click="drafts[addon.id] = savedText[addon.id]"
      >
        Discard changes
      </button>
      <span v-if="savedNote[addon.id] && drafts[addon.id] === savedText[addon.id]" class="pub-ok">
        <Icon name="check" />Saved
      </span>
    </div>
  </section>
</template>
