<script setup>
import { Icon, LINKS_MAX } from "../parts.js";
import { usePublish } from "../composables/context.js";

const { draft, touch, linkError, fixUrl, addLink, removeLink } = usePublish().form;
</script>

<template>
  <div class="pub-field-head">
    <span id="profile-links" class="pub-label">Links</span>
    <span class="pub-quiet pub-field-count">{{ draft.links.length }} of {{ LINKS_MAX }}</span>
  </div>
  <p class="pub-hint">
    Your YouTube channel, Discord server, Patreon and so on. Each needs a short label and an https:// address.
  </p>
  <ul v-if="draft.links.length" class="pub-link-rows" aria-labelledby="profile-links">
    <li v-for="(l, i) in draft.links" :key="l.key" class="pub-link-row">
      <div class="pub-link-label">
        <label class="pub-sr" :for="'link-label-' + l.key">Link {{ i + 1 }} label</label>
        <input
          :id="'link-label-' + l.key"
          v-model="l.label"
          class="pub-input"
          :class="{ invalid: linkError(l, 'label') }"
          type="text"
          placeholder="Label, like YouTube"
          :aria-invalid="linkError(l, 'label') ? 'true' : undefined"
          @blur="touch('label-' + l.key)"
        />
      </div>
      <div class="pub-link-url">
        <label class="pub-sr" :for="'link-url-' + l.key">Link {{ i + 1 }} address</label>
        <input
          :id="'link-url-' + l.key"
          v-model="l.url"
          class="pub-input"
          :class="{ invalid: linkError(l, 'url') }"
          type="url"
          inputmode="url"
          autocomplete="url"
          spellcheck="false"
          placeholder="https://youtube.com/@you"
          :aria-invalid="linkError(l, 'url') ? 'true' : undefined"
          @blur="fixUrl(l)"
        />
      </div>
      <button
        :id="'link-remove-' + l.key"
        type="button"
        class="pub-btn pub-btn--icon"
        :aria-label="'Remove link ' + (i + 1) + (l.label.trim() ? ', ' + l.label.trim() : '')"
        title="Remove this link"
        @click="removeLink(i)"
      >
        <Icon name="x" />
      </button>
      <p v-if="linkError(l, 'label') || linkError(l, 'url')" class="pub-field-error pub-link-error">
        <Icon name="alert" />
        <span>{{ [linkError(l, "label"), linkError(l, "url")].filter(Boolean).join(" ") }}</span>
      </p>
    </li>
  </ul>
  <button
    id="link-add"
    type="button"
    class="pub-btn pub-btn--small pub-link-add"
    :disabled="draft.links.length >= LINKS_MAX"
    @click="addLink"
  >
    <Icon name="plus" />
    <span>{{ draft.links.length >= LINKS_MAX ? LINKS_MAX + " links is the most" : "Add link" }}</span>
  </button>
</template>
