<script setup>
import { askSignIn } from "../../site/account";
import { Icon } from "../parts.js";
import { usePublish } from "../composables/context.js";

const discord = "https://discord.swofty.net";
const { gameInfo } = usePublish().game;
</script>

<template>
  <div class="pub-welcome">
    <section class="pub-signin" aria-labelledby="sign-in-title">
      <h1 id="sign-in-title" class="dash-title">Publish your addons</h1>
      <p>
        Players find them in Discover in the launcher and install them in a click. Publishing needs the
        <span class="pub-role">Swofty Addon Creator</span> role in the
        <a :href="discord" rel="noopener">Swofty Developments Discord</a>. Swofty gives it to email accounts too.
      </p>
      <button type="button" class="sw-btn sw-btn--go pub-signin-go" @click="askSignIn">Sign in to publish</button>
    </section>

    <ol class="pub-steps" aria-label="How publishing works">
      <li>
        <span class="pub-step-n" aria-hidden="true">1</span>
        <span class="pub-step-icon"><Icon name="box" /></span>
        <h3>Zip your addon</h3>
        <p>
          Zip your {{ gameInfo.name }} addon folder with <code>swofty.json</code> at its root. See
          <a :href="gameInfo.docs">{{ gameInfo.docsName }}</a>.
        </p>
      </li>
      <li>
        <span class="pub-step-n" aria-hidden="true">2</span>
        <span class="pub-step-icon"><Icon name="upload" /></span>
        <h3>Drop it here</h3>
        <p>Check what the registry read from it: the id, version, what it needs and whether it runs code.</p>
      </li>
      <li>
        <span class="pub-step-n" aria-hidden="true">3</span>
        <span class="pub-step-icon"><Icon name="check" /></span>
        <h3>Swofty reviews it</h3>
        <p>Once it's approved, it's in Discover, and players who have the addon get the update offered.</p>
      </li>
    </ol>
  </div>

</template>
