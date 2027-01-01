<script setup>
import { Icon } from "../parts.js";
import { addonHref, statusOf } from "../format.js";
import { usePublish } from "../composables/context.js";

const { account, upload } = usePublish();
const { emailAccount } = account;
const { published } = upload;
</script>

<template>
  <div v-if="published && statusOf(published.version) === 'pending'" class="custom-block info pub-block" role="status">
    <p class="pub-line">
      <Icon name="clock" />
      <span>
        Submitted <span class="pub-strong">{{ published.addon.name }} {{ published.version.version }}</span> for
        review.<template v-if="!emailAccount"> You'll get a message on Discord when it's reviewed, and it</template
        ><template v-else> It</template> shows in Discover once it's approved.
        <a :href="addonHref(published.addon, 'versions')">See its versions</a>.
      </span>
    </p>
  </div>
  <div v-else-if="published" class="custom-block tip pub-block" role="status">
    <p class="pub-line">
      <Icon name="check" />
      <span>
        Published <span class="pub-strong">{{ published.addon.name }} {{ published.version.version }}</span>.
        It's in Discover now, and players who have the addon get it offered in the launcher.
        <a :href="addonHref(published.addon)">Open the addon</a>.
      </span>
    </p>
  </div>
</template>
