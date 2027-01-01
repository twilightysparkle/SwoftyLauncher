<script setup>
import AuthorPreview from "../components/AuthorPreview.vue";
import ProfileLinks from "../components/ProfileLinks.vue";
import PublisherPicture from "../components/PublisherPicture.vue";
import { BIO_MAX, Icon } from "../parts.js";
import { number } from "../format.js";
import { usePublish } from "../composables/context.js";

const { account, form, acting } = usePublish();
const { isGroup, name: actingName } = acting;
const { discordName, baseName } = account;
const {
  draft, saving, error, savedNote, element, dirty, bioLength, errors, discard, touch, fieldError, clearName, save,
} = form;
</script>

<template>
  <header class="dash-head">
    <div>
      <p class="dash-kicker">All games</p>
      <h1 class="dash-title">{{ isGroup ? "Publisher profile" : "Creator profile" }}</h1>
      <p v-if="isGroup" class="dash-lede">
        Players see it in Discover in the launcher: on the page of {{ actingName }}, and next to each of its addons.
      </p>
      <p v-else class="dash-lede">
        Players see it in Discover in the launcher: on your author page, and in the "More from" list on each of
        your addons.
      </p>
    </div>
  </header>

  <div class="dash-split dash-split--profile">
    <section ref="element" class="pub-card dash-profile-form" :aria-label="isGroup ? 'Edit the publisher profile' : 'Edit your creator profile'" @input="savedNote = false">
      <PublisherPicture v-if="isGroup" />

      <div class="pub-field-head">
        <label class="pub-label" for="profile-name">{{ isGroup ? "Name" : "Display name" }}</label>
        <button v-if="!isGroup && draft.name" type="button" class="pub-text-btn" @click="clearName">
          <Icon name="undo" /><span>Use my {{ baseName }}</span>
        </button>
      </div>
      <p v-if="isGroup" id="profile-name-hint" class="pub-hint">2 to 32 characters.</p>
      <p v-else id="profile-name-hint" class="pub-hint">
        2 to 32 characters. Leave it empty to use your {{ baseName }},
        <span class="pub-strong">{{ discordName }}</span>.
      </p>
      <input
        id="profile-name"
        v-model="draft.name"
        class="pub-input"
        :class="{ invalid: fieldError('name') }"
        type="text"
        autocomplete="nickname"
        spellcheck="false"
        :placeholder="isGroup ? actingName : discordName"
        :aria-invalid="fieldError('name') ? 'true' : undefined"
        :aria-describedby="fieldError('name') ? 'profile-name-hint profile-name-error' : 'profile-name-hint'"
        @blur="touch('name')"
      />
      <p v-if="fieldError('name')" id="profile-name-error" class="pub-field-error">
        <Icon name="alert" /><span>{{ fieldError("name") }}</span>
      </p>

      <label class="pub-label" for="profile-bio">Bio</label>
      <p id="profile-bio-hint" class="pub-hint">Plain text. Line breaks show the way you type them.</p>
      <textarea
        id="profile-bio"
        v-model="draft.bio"
        class="pub-textarea pub-textarea--plain"
        :class="{ invalid: errors.bio }"
        rows="5"
        placeholder="What you make, and what you're working on next."
        :aria-invalid="errors.bio ? 'true' : undefined"
        aria-describedby="profile-bio-hint profile-bio-count"
      ></textarea>
      <div class="pub-field-foot">
        <p v-if="errors.bio" class="pub-field-error">
          <Icon name="alert" /><span>{{ errors.bio }}</span>
        </p>
        <span
          id="profile-bio-count"
          class="pub-counter"
          :class="{ near: bioLength > BIO_MAX - 50, over: bioLength > BIO_MAX }"
        >
          {{ number(bioLength) }} / {{ BIO_MAX }}
        </span>
      </div>

      <ProfileLinks />

      <p v-if="error" class="pub-error" role="alert"><Icon name="alert" /><span>{{ error }}</span></p>

      <div class="pub-actions dash-form-actions">
        <button
          type="button"
          class="pub-btn pub-btn--primary"
          :disabled="saving || !dirty"
          @click="save"
        >
          {{ saving ? "Saving..." : "Save profile" }}
        </button>
        <button v-if="dirty" type="button" class="pub-btn" :disabled="saving" @click="discard">
          Discard changes
        </button>
        <span v-if="savedNote && !dirty" class="pub-ok" role="status">
          <Icon name="check" />Saved. Discover shows it the next time it refreshes.
        </span>
      </div>
    </section>

    <AuthorPreview />
  </div>
</template>
