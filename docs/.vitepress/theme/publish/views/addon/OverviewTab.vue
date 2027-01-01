<script setup>
import Subcategories from "../../Subcategories.vue";
import { Icon, Trend } from "../../parts.js";
import { addonHref, changelogLine, date, launcher, number, reviewNotes, reviewedLine, size, statusOf } from "../../format.js";
import { usePublish } from "../../composables/context.js";

defineProps({ addon: { type: Object, required: true } });

const { game, account, availability, subcategories } = usePublish();
const { gameInfo } = game;
const { me } = account;
const { listing, setUnlisted } = availability;
const { saving, saved, errors, choice, dirty, applies, pick, save } = subcategories;
</script>

<template>
  <div class="dash-kpis">
    <div class="dash-kpi">
      <span class="dash-kpi-label"><Icon name="download" />Downloads</span>
      <span class="dash-kpi-value">{{ number(addon.downloads) }}</span>
    </div>
    <div class="dash-kpi">
      <span class="dash-kpi-label"><Icon name="clock" />Last 30 days</span>
      <span class="dash-kpi-value">{{ number(addon.downloads_30d ?? 0) }}</span>
    </div>
    <div class="dash-kpi">
      <span class="dash-kpi-label"><Icon name="star" />Stars</span>
      <span class="dash-kpi-value">{{ number(addon.stars) }}</span>
    </div>
    <div class="dash-kpi">
      <span class="dash-kpi-label"><Icon name="layers" />Versions</span>
      <span class="dash-kpi-value">{{ number(addon.versions.length) }}</span>
    </div>
  </div>

  <div class="dash-grid">
    <section class="pub-card dash-chart">
      <div class="dash-card-head">
        <div>
          <h2 class="dash-card-title">Downloads by day</h2>
          <p class="dash-card-sub">Last {{ addon.trend?.days?.length ?? 30 }} days</p>
        </div>
      </div>
      <Trend v-if="addon.trend?.downloads?.length" :trend="addon.trend" :width="640" :height="150" />
      <p v-else class="pub-quiet">No downloads yet.</p>
    </section>

    <div class="dash-stack">
      <section class="pub-card">
        <h2 class="dash-card-title">Discover</h2>
        <div class="pub-listing" :class="{ off: addon.unlisted }">
          <span class="pub-listing-dot" aria-hidden="true"></span>
          <p v-if="addon.unlisted_by === 'swofty' && addon.delisted_reason === 'no_icon' && !me?.admin" class="pub-quiet">
            Swofty took this addon out of Discover because it has no icon. Players who have it keep it.
            Publish a version whose swofty.json "icon" names a PNG, JPG or WebP file in the zip, and the addon is
            listed again when that version is approved.
          </p>
          <p v-else-if="addon.unlisted_by === 'swofty' && !me?.admin" class="pub-quiet">
            Swofty took this addon out of Discover. Players who have it keep it. Ask Swofty to list it
            again.
          </p>
          <p v-else class="pub-quiet">
            {{
              addon.unlisted
                ? addon.uncounted
                  ? "Hidden from Discover. Players who have it keep it, and its stars still count. Its downloads don't count."
                  : "Hidden from Discover. Players who have it keep it, and its downloads and stars still count."
                : addon.uncounted
                  ? "Shown in Discover. Its downloads don't count."
                  : "Shown in Discover."
            }}
          </p>
        </div>
        <button
          v-if="!(addon.unlisted_by === 'swofty' && !me?.admin)"
          type="button"
          class="pub-btn pub-btn--small"
          :disabled="listing[addon.id]"
          :title="addon.unlisted ? 'Show this addon in Discover again' : 'Hide this addon from Discover'"
          @click="setUnlisted(addon, !addon.unlisted)"
        >
          <Icon :name="addon.unlisted ? 'eye' : 'eye-off'" />
          <span>{{ addon.unlisted ? "List again" : "Unlist" }}</span>
        </button>
      </section>

      <section v-if="applies(addon)" class="pub-card">
        <h2 class="dash-card-title">Subcategories</h2>
        <p class="dash-card-sub">Where players find it under Cars. One to three; Misc goes on its own.</p>
        <Subcategories :model-value="choice(addon)" :disabled="saving[addon.id]" @update:model-value="pick(addon, $event)" />
        <p v-if="errors[addon.id]" class="pub-error" role="alert"><Icon name="alert" /><span>{{ errors[addon.id] }}</span></p>
        <div class="pub-actions">
          <button
            type="button"
            class="pub-btn pub-btn--small"
            :disabled="saving[addon.id] || !dirty(addon) || !choice(addon).length"
            @click="save(addon)"
          >
            <span>{{ saving[addon.id] ? "Saving..." : "Save" }}</span>
          </button>
          <span v-if="saved[addon.id]" class="pub-quiet" role="status">Saved.</span>
        </div>
      </section>

      <section v-if="addon.latest" class="pub-card">
        <div class="dash-card-head">
          <h2 class="dash-card-title">Live version</h2>
          <a class="pub-text-btn" :href="addonHref(addon, 'versions')"><span>All versions</span><Icon name="arrow" /></a>
        </div>
        <dl class="dash-facts">
          <div><dt>Version</dt><dd><code>{{ addon.latest.version }}</code></dd></div>
          <div><dt>Published</dt><dd>{{ date(addon.latest.published_at) }}</dd></div>
          <div><dt>{{ gameInfo.needsName }}</dt><dd>{{ launcher(addon.latest[gameInfo.needs]) }}</dd></div>
          <div><dt>Size</dt><dd>{{ size(addon.latest.size) }}</dd></div>
        </dl>
        <p v-if="changelogLine(addon.latest)" class="dash-card-text dash-clamp">{{ changelogLine(addon.latest) }}</p>
      </section>
    </div>
  </div>

  <section v-if="reviewNotes(addon).length" class="pub-card dash-notes">
    <h2 class="dash-card-title">From review</h2>
    <ul class="dash-list">
      <li v-for="v in reviewNotes(addon)" :key="v.version" class="pub-review-note">
        <Icon :name="statusOf(v) === 'pending' ? 'clock' : 'alert'" />
        <span v-if="statusOf(v) === 'pending'">
          <span class="pub-review-head pub-review-head--warn">{{ v.version }} is waiting for review.</span>
          Submitted {{ date(v.published_at) }}. Swofty reviews each version before players get it.
        </span>
        <span v-else>
          <span class="pub-review-head">Why {{ v.version }} was rejected:</span>
          {{ v.review_note || "No reason given." }}
          <span v-if="v.reviewed_by || v.reviewed_at" class="pub-review-by">{{ reviewedLine(v) }}.</span>
        </span>
      </li>
    </ul>
  </section>
</template>
