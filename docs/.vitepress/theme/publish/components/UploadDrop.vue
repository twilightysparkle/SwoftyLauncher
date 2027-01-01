<script setup>
import { Icon } from "../parts.js";
import { size } from "../format.js";
import { usePublish } from "../composables/context.js";

const { game, upload } = usePublish();
const { gameInfo } = game;
const { input, file, phase, dragging, maxUpload, pick, dragOver, dragLeave, drop } = upload;
</script>

<template>
  <label
    v-if="phase === 'idle' || phase === 'checking'"
    class="pub-drop"
    :class="{ dragging, busy: phase === 'checking' }"
    @dragenter="dragOver"
    @dragover="dragOver"
    @dragleave="dragLeave"
    @drop="drop"
  >
    <input
      ref="input"
      class="pub-sr"
      type="file"
      accept=".zip,.swoftyaddon,application/zip"
      :disabled="phase === 'checking'"
      @change="pick"
    />
    <span class="pub-drop-icon"><Icon name="upload" /></span>
    <span v-if="phase === 'checking'" class="pub-drop-title">Reading {{ file?.name }}...</span>
    <template v-else>
      <span class="pub-drop-title">Drop your {{ gameInfo.name }} addon .zip here</span>
      <span class="pub-drop-sub">or <span class="pub-drop-link">choose a file</span> (up to {{ size(maxUpload) }})</span>
    </template>
  </label>
</template>
