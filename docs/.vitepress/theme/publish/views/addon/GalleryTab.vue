<script setup>
import { Icon } from "../../parts.js";
import { size } from "../../format.js";
import { liveMedia, mediaKind, mediaPicture } from "../../composables/useGallery.js";
import { usePublish } from "../../composables/context.js";

defineProps({ addon: { type: Object, required: true } });

const { captions, busy, status, errors, links, dragging, limits, pick, dragOver, dragLeave, drop, addLink, saveCaption, move, remove } =
  usePublish().gallery;
</script>

<template>
  <section class="pub-card">
    <div class="dash-card-head">
      <div>
        <h2 class="dash-card-title">Gallery</h2>
        <p class="dash-card-sub">
          Pictures, videos and video links on the addon's page in Discover, in this order. PNG, JPEG or
          WebP pictures up to {{ size(limits.image_max) }}, MP4 or WebM videos up to {{ size(limits.video_max) }},
          and YouTube, Vimeo or Streamable links.
        </p>
      </div>
      <span class="dash-card-num dash-card-num--small">{{ liveMedia(addon).length }} / {{ limits.items_max }}</span>
    </div>
    <ul v-if="(addon.media ?? []).length" class="pub-media-list">
      <li v-for="(m, i) in addon.media" :key="m.id" class="pub-media" :class="{ removed: m.status === 'removed' }">
        <a class="pub-media-thumb" :href="m.status === 'removed' ? null : m.url" target="_blank" rel="noopener noreferrer" :title="m.status === 'removed' ? null : 'Open ' + m.url">
          <img v-if="mediaPicture(m)" :src="mediaPicture(m)" alt="" loading="lazy" />
          <span v-else class="pub-media-blank"><Icon :name="m.kind === 'image' ? 'image' : 'play'" /></span>
          <span class="pub-media-kind"><Icon v-if="m.kind !== 'image'" name="play" />{{ mediaKind(m) }}</span>
        </a>
        <p v-if="m.status === 'removed'" class="pub-review-note">
          <Icon name="alert" />
          <span><span class="pub-review-head">Removed by {{ m.removed_by || "a reviewer" }}:</span> {{ m.removed_note }}</span>
        </p>
        <template v-else>
          <label class="pub-sr" :for="'caption-' + m.id">Caption of item {{ i + 1 }}</label>
          <input
            :id="'caption-' + m.id"
            v-model="captions[m.id]"
            class="pub-input pub-media-caption"
            type="text"
            :maxlength="limits.caption_max"
            placeholder="Caption"
            :disabled="busy[addon.id]"
            @keydown.enter.prevent="$event.target.blur()"
            @blur="saveCaption(addon, m)"
          />
          <div class="pub-media-actions">
            <button type="button" class="pub-btn pub-btn--icon" :disabled="i === 0 || busy[addon.id]" :aria-label="'Move item ' + (i + 1) + ' earlier'" title="Move earlier" @click="move(addon, m, -1)">
              <Icon name="left" />
            </button>
            <button type="button" class="pub-btn pub-btn--icon" :disabled="i >= liveMedia(addon).length - 1 || busy[addon.id]" :aria-label="'Move item ' + (i + 1) + ' later'" title="Move later" @click="move(addon, m, 1)">
              <Icon name="chevron" />
            </button>
            <button type="button" class="pub-btn pub-btn--icon" :disabled="busy[addon.id]" :aria-label="'Delete item ' + (i + 1)" title="Delete" @click="remove(addon, m)">
              <Icon name="trash" />
            </button>
          </div>
        </template>
      </li>
    </ul>
    <div v-if="liveMedia(addon).length < limits.items_max" class="dash-gallery-add">
      <label
        class="pub-drop pub-drop--small"
        :class="{ dragging: dragging === addon.id, busy: busy[addon.id] }"
        @dragenter="dragOver(addon, $event)"
        @dragover="dragOver(addon, $event)"
        @dragleave="dragLeave"
        @drop="drop(addon, $event)"
      >
        <input
          class="pub-sr"
          type="file"
          multiple
          accept=".png,.jpg,.jpeg,.webp,.mp4,.webm,image/png,image/jpeg,image/webp,video/mp4,video/webm"
          :disabled="busy[addon.id]"
          @change="pick(addon, $event)"
        />
        <span class="pub-drop-icon"><Icon name="image" /></span>
        <span class="pub-drop-title">{{ busy[addon.id] ? status[addon.id] : "Drop pictures or videos here" }}</span>
        <span v-if="!busy[addon.id]" class="pub-drop-sub">or <span class="pub-drop-link">choose files</span></span>
      </label>
      <form class="pub-media-link" @submit.prevent="addLink(addon)">
        <label class="pub-sr" :for="'media-link-' + addon.id">Video link</label>
        <input
          :id="'media-link-' + addon.id"
          v-model="links[addon.id]"
          class="pub-input"
          type="url"
          inputmode="url"
          spellcheck="false"
          placeholder="A YouTube, Vimeo or Streamable link"
          :disabled="busy[addon.id]"
        />
        <button type="submit" class="pub-btn" :disabled="!(links[addon.id] ?? '').trim() || busy[addon.id]">
          <Icon name="plus" /><span>Add link</span>
        </button>
      </form>
    </div>
    <p v-else class="pub-quiet">The gallery is full. Delete an item to add another.</p>
    <p v-if="errors[addon.id]" class="pub-error" role="alert">
      <Icon name="alert" /><span>{{ errors[addon.id] }}</span>
    </p>
  </section>
</template>
