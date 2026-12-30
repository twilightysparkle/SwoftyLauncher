<script setup>
import { SUBCATEGORIES } from "../addons/data";

const props = defineProps({ modelValue: { type: Array, required: true }, disabled: Boolean, titled: Boolean });
const emit = defineEmits(["update:modelValue"]);

const full = (id) => id !== "misc" && !props.modelValue.includes(id) && props.modelValue.length >= 3;

function toggle(id, on) {
  const kept = id === "misc" ? [] : props.modelValue.filter((x) => x !== "misc");
  const next = on ? [...kept, id] : props.modelValue.filter((x) => x !== id);
  emit(
    "update:modelValue",
    SUBCATEGORIES.map((s) => s.id).filter((x) => next.includes(x)),
  );
}
</script>

<template>
  <fieldset class="pub-subs-set">
    <legend :class="titled ? 'pub-label' : 'pub-sr'">Subcategories</legend>
    <slot />
    <ul class="pub-subs">
      <li v-for="s in SUBCATEGORIES" :key="s.id">
        <label>
          <input type="checkbox" :checked="modelValue.includes(s.id)" :disabled="disabled || full(s.id)" @change="toggle(s.id, $event.target.checked)" />
          <span><strong>{{ s.name }}</strong><small>{{ s.what }}</small></span>
        </label>
      </li>
    </ul>
  </fieldset>
</template>
