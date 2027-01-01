<script setup>
import { Icon, VERSIONS_SHOWN } from "../../parts.js";
import { changelogLine, date, launcher, reviewTitle, reviewedLine, size, statusOf } from "../../format.js";
import { usePublish } from "../../composables/context.js";

defineProps({ addon: { type: Object, required: true } });

const { game, availability, browsing } = usePublish();
const { gameInfo } = game;
const { yanking, setYanked } = availability;
const { allVersions, shownVersions, hiddenVersions } = browsing;
</script>

<template>
  <section class="pub-card dash-table-card">
    <div class="table-wrap pub-versions">
      <table>
        <thead>
          <tr>
            <th>Version</th>
            <th>Status</th>
            <th>Published</th>
            <th>{{ gameInfo.needsName }}</th>
            <th>Size</th>
            <th>Changelog</th>
            <th><span class="pub-sr">Actions</span></th>
          </tr>
        </thead>
        <tbody>
          <template v-for="v in shownVersions(addon)" :key="v.version">
            <tr :class="{ yanked: v.yanked }">
              <td class="short">
                <code>{{ v.version }}</code>
                <span v-if="v.yanked" class="pub-tag pub-tag--warn">Yanked</span>
                <span v-else-if="addon.latest?.version === v.version" class="pub-tag pub-tag--good">Live</span>
              </td>
              <td class="short" :title="reviewTitle(v)">
                <span v-if="statusOf(v) === 'pending'" class="pub-status pub-status--warn">Pending review</span>
                <span v-else-if="statusOf(v) === 'rejected'" class="pub-status pub-status--bad">Rejected</span>
                <span v-else class="pub-status pub-status--good">Approved</span>
              </td>
              <td class="short">{{ date(v.published_at) }}</td>
              <td class="short">{{ launcher(v[gameInfo.needs]) }}</td>
              <td class="short">{{ size(v.size) }}</td>
              <td class="pub-changelog-cell" :title="v.changelog || undefined">
                <div class="pub-changelog" :class="{ 'pub-quiet': !changelogLine(v) }">{{ changelogLine(v) || "None" }}</div>
              </td>
              <td class="short">
                <button
                  v-if="statusOf(v) === 'approved'"
                  type="button"
                  class="pub-btn pub-btn--small pub-btn--ghost"
                  :disabled="yanking[addon.id + '@' + v.version]"
                  :aria-label="(v.yanked ? 'Unyank ' : 'Yank ') + v.version"
                  :title="v.yanked ? 'Offer this version to players again' : 'Stop offering this version to players'"
                  @click="setYanked(addon, v, !v.yanked)"
                >
                  {{ v.yanked ? "Unyank" : "Yank" }}
                </button>
              </td>
            </tr>
            <tr v-if="statusOf(v) === 'rejected'" class="pub-note-row">
              <td colspan="7">
                <div class="pub-review-note">
                  <Icon name="alert" />
                  <span>
                    <span class="pub-review-head">Why {{ v.version }} was rejected:</span>
                    {{ v.review_note || "No reason given." }}
                    <span v-if="v.reviewed_by || v.reviewed_at" class="pub-review-by">{{ reviewedLine(v) }}.</span>
                  </span>
                </div>
              </td>
            </tr>
          </template>
        </tbody>
      </table>
    </div>
    <div v-if="addon.versions.length > VERSIONS_SHOWN" class="dash-table-foot">
      <span class="pub-quiet">Showing {{ shownVersions(addon).length }} of {{ addon.versions.length }}</span>
      <button v-if="hiddenVersions(addon)" type="button" class="pub-text-btn" @click="allVersions[addon.id] = true">
        <span>Show all {{ addon.versions.length }} versions</span>
      </button>
      <button v-else type="button" class="pub-text-btn" @click="allVersions[addon.id] = false">
        <span>Show the latest {{ VERSIONS_SHOWN }}</span>
      </button>
    </div>
  </section>
</template>
