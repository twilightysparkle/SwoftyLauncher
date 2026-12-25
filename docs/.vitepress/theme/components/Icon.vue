<script setup lang="ts">
defineProps<{ name: string }>();
</script>

<template>
  <svg
    class="icon" :class="`icon-${name}`"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="2"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >
    <template v-if="name === 'home'">
      <path d="M3 11.5 12 4l9 7.5" />
      <path d="M5.5 9.5V20h13V9.5" />
      <path d="M10 20v-5.5h4V20" />
    </template>
    <template v-else-if="name === 'book'">
      <path d="M12 6.5C10 5 7 4.5 3.5 4.5v14c3.5 0 6.5.5 8.5 2 2-1.5 5-2 8.5-2v-14C17 4.5 14 5 12 6.5Z" />
      <path d="M12 6.5v14" />
    </template>
    <template v-else-if="name === 'download'">
      <path d="M12 3.5v11" />
      <path d="m7 10 5 5 5-5" />
      <path d="M4.5 19.5h15" />
    </template>
    <template v-else-if="name === 'upload'">
      <path d="M12 15.5v-11" />
      <path d="m7 9 5-5 5 5" />
      <path d="M4.5 19.5h15" />
    </template>
    <template v-else-if="name === 'map'">
      <path d="M3.5 6.5 9 4.5l6 2 5.5-2v13l-5.5 2-6-2-5.5 2Z" />
      <path d="M9 4.5v13" />
      <path d="M15 6.5v13" />
    </template>
    <template v-else-if="name === 'box'">
      <path d="M12 3 20 7.5v9L12 21l-8-4.5v-9Z" />
      <path d="m4 7.5 8 4.5 8-4.5" />
      <path d="M12 12v9" />
    </template>
    <template v-else-if="name === 'sliders'">
      <path d="M4 7h9" />
      <path d="M19 7h1" />
      <circle cx="16" cy="7" r="2.5" />
      <path d="M4 17h1" />
      <path d="M11 17h9" />
      <circle cx="8" cy="17" r="2.5" />
    </template>
    <template v-else-if="name === 'layers'">
      <path d="M12 3.5 21 8l-9 4.5L3 8Z" />
      <path d="m3 12 9 4.5 9-4.5" />
      <path d="m3 16 9 4.5 9-4.5" />
    </template>
    <template v-else-if="name === 'offline'">
      <path d="M3 3l18 18" />
      <path d="M8.5 16a5 5 0 0 1 6.2-.8" />
      <path d="M5 12.5a10 10 0 0 1 4-2.3" />
      <path d="M14.5 10.2A10 10 0 0 1 19 12.5" />
      <path d="M2 9a14.5 14.5 0 0 1 4.3-2.6" />
      <path d="M11 5.1A14.5 14.5 0 0 1 22 9" />
      <path d="M12 19.5h.01" />
    </template>
    <template v-else-if="name === 'play'">
      <rect x="3" y="4" width="18" height="16" rx="2.5" />
      <path d="M3 8.5h18" />
      <path d="M10.5 11.5v5.5l4.5-2.75Z" />
    </template>
    <template v-else-if="name === 'code'">
      <path d="m8.5 7-5 5 5 5" />
      <path d="m15.5 7 5 5-5 5" />
    </template>
    <template v-else-if="name === 'file'">
      <path d="M6 3h8.5L19 7.5V21H6Z" />
      <path d="M14 3v5h5" />
      <path d="M9 13h6" />
      <path d="M9 17h4" />
    </template>
    <template v-else-if="name === 'chip'">
      <rect x="6.5" y="6.5" width="11" height="11" rx="1.5" />
      <path d="M10 10h4v4h-4Z" />
      <path d="M9.5 3v3.5M14.5 3v3.5M9.5 17.5V21M14.5 17.5V21M3 9.5h3.5M3 14.5h3.5M17.5 9.5H21M17.5 14.5H21" />
    </template>
    <template v-else-if="name === 'tag'">
      <path d="M3.5 12.5v-8h8l9 9-8 8Z" />
      <circle cx="8" cy="8.5" r="1.5" />
    </template>
    <template v-else-if="name === 'alert'">
      <circle cx="12" cy="12" r="8.5" />
      <path d="M12 7.5v5.5" />
      <path d="M12 16.5h.01" />
    </template>
    <template v-else-if="name === 'flag'">
      <path d="M5.5 21V4" />
      <path d="M5.5 4.5h13l-2.5 4.25 2.5 4.25h-13" />
    </template>
    <template v-else-if="name === 'bookmark'">
      <path d="M18 21l-6-4.5L6 21V4.5A1.5 1.5 0 0 1 7.5 3h9A1.5 1.5 0 0 1 18 4.5Z" />
    </template>
    <template v-else-if="name === 'chevron'">
      <path d="m9 6 6 6-6 6" />
    </template>
    <template v-else-if="name === 'menu'">
      <path d="M3.5 6.5h17M3.5 12h17M3.5 17.5h17" />
    </template>
    <template v-else-if="name === 'panel-left-close'">
      <rect x="3" y="3" width="18" height="18" rx="2" />
      <path d="M9 3v18" />
      <path d="m16 15-3-3 3-3" />
    </template>
    <template v-else-if="name === 'panel-left-open'">
      <rect x="3" y="3" width="18" height="18" rx="2" />
      <path d="M9 3v18" />
      <path d="m14 9 3 3-3 3" />
    </template>
    <template v-else-if="name === 'moon'">
      <path d="M20.5 13.5A8.5 8.5 0 1 1 10.5 3.5a6.5 6.5 0 0 0 10 10Z" />
    </template>
    <template v-else-if="name === 'feather'">
      <path d="M20 12.5a6 6 0 0 0-8.5-8.5L5 10.5V19h8.5Z" />
      <path d="M16 8 2.5 21.5" />
      <path d="M17.5 15H9" />
    </template>
    <template v-else-if="name === 'umbrella'">
      <path d="M22 12a10 10 0 0 0-20 0Z" />
      <path d="M12 12v6.5a2.5 2.5 0 0 0 5 0" />
    </template>
    <template v-else-if="name === 'search'">
      <circle cx="10.5" cy="10.5" r="6.5" />
      <path d="m15.5 15.5 5 5" />
    </template>
    <template v-else-if="name === 'x'">
      <path d="M6 6l12 12M18 6 6 18" />
    </template>
    <template v-else-if="name === 'struct'">
      <path d="M12 3 20 7.5v9L12 21l-8-4.5v-9Z" />
      <path d="m4 7.5 8 4.5 8-4.5" />
      <path d="M12 12v9" />
    </template>
    <template v-else-if="name === 'func'">
      <path d="m8.5 7-5 5 5 5" />
      <path d="m15.5 7 5 5-5 5" />
    </template>
    <template v-else-if="name === 'data'">
      <path d="M5 9h14M5 15h14M10 4 8 20M16 4l-2 16" />
    </template>
    <template v-else-if="name === 'site' || name === 'call' || name === 'vtable'">
      <circle cx="12" cy="12" r="7.5" />
      <path d="M12 2.5v4M12 17.5v4M2.5 12h4M17.5 12h4" />
    </template>
    <template v-else-if="name === 'arrow'">
      <path d="M5 12h14" />
      <path d="m13 6 6 6-6 6" />
    </template>
    <template v-else-if="name === 'scale'">
      <path d="M12 4v16" />
      <path d="M8 20h8" />
      <path d="M5 7h14" />
      <path d="m5 7-2.5 6a3 3 0 0 0 5 0Z" />
      <path d="m19 7-2.5 6a3 3 0 0 0 5 0Z" />
    </template>
    <template v-else-if="name === 'windows'">
      <path d="M3.5 5.5 10.5 4.5v7h-7Z" />
      <path d="M13.5 4 20.5 3v8.5h-7Z" />
      <path d="M3.5 12.5h7v7l-7-1Z" />
      <path d="M13.5 12.5h7V21l-7-1Z" />
    </template>
    <template v-else-if="name === 'linux'">
      <path d="M4 5.5h16v13H4Z" />
      <path d="m7.5 10 2.5 2-2.5 2" />
      <path d="M12 14.5h4" />
    </template>
    <template v-else-if="name === 'chef'">
      <path d="M6.5 14a4 4 0 0 1 .9-7.9 5 5 0 0 1 9.2 0 4 4 0 0 1 .9 7.9" />
      <path d="M6.5 14v6h11v-6" />
      <path d="M6.5 17h11" />
    </template>
    <template v-else-if="name === 'deck'">
      <rect x="2.5" y="7" width="19" height="10" rx="5" />
      <rect x="8" y="9" width="8" height="6" rx="1" />
      <circle cx="5.5" cy="12" r="1" />
      <circle cx="18.5" cy="12" r="1" />
    </template>
    <template v-else-if="name === 'users'">
      <circle cx="9" cy="8" r="3.5" />
      <path d="M2.5 20a6.5 6.5 0 0 1 13 0" />
      <path d="M16 4.6a3.5 3.5 0 0 1 0 6.8" />
      <path d="M18.5 14.2a6.5 6.5 0 0 1 3 5.8" />
    </template>
    <template v-else-if="name === 'user-plus'">
      <circle cx="9" cy="8" r="3.5" />
      <path d="M2.5 20a6.5 6.5 0 0 1 13 0" />
      <path d="M19 8v6" />
      <path d="M16 11h6" />
    </template>
    <template v-else-if="name === 'chat'">
      <path d="M4 5.5h16v10.5H9.5L5 20v-4H4Z" />
      <path d="M8 9.5h8" />
      <path d="M8 12.5h5" />
    </template>
    <template v-else-if="name === 'trophy'">
      <path d="M7 4h10v5a5 5 0 0 1-10 0Z" />
      <path d="M7 6H4a3 3 0 0 0 3 4" />
      <path d="M17 6h3a3 3 0 0 1-3 4" />
      <path d="M12 14v3" />
      <path d="M8.5 20h7l-1-3h-5Z" />
    </template>
    <template v-else-if="name === 'compass'">
      <circle cx="12" cy="12" r="8.5" />
      <path d="m15.5 8.5-2 5-5 2 2-5Z" />
    </template>
    <template v-else-if="name === 'heart'">
      <path d="M12 19.5s-7.5-4.4-7.5-10a4.2 4.2 0 0 1 7.5-2.6 4.2 4.2 0 0 1 7.5 2.6c0 5.6-7.5 10-7.5 10Z" />
    </template>
    <template v-else-if="name === 'bell'">
      <path d="M6 16.5V11a6 6 0 0 1 12 0v5.5l1.5 1.5h-15Z" />
      <path d="M10 20.5a2.2 2.2 0 0 0 4 0" />
    </template>
    <template v-else-if="name === 'gear'">
      <circle cx="12" cy="12" r="3" />
      <path d="M12 2.5v3M12 18.5v3M2.5 12h3M18.5 12h3M5.3 5.3l2.1 2.1M16.6 16.6l2.1 2.1M5.3 18.7l2.1-2.1M16.6 7.4l2.1-2.1" />
    </template>
    <template v-else-if="name === 'plus'">
      <path d="M12 5v14" />
      <path d="M5 12h14" />
    </template>
    <template v-else-if="name === 'key'">
      <circle cx="8" cy="15" r="4" />
      <path d="m11 12 8.5-8.5" />
      <path d="m16 7 2.5 2.5" />
      <path d="m18.5 4.5 2 2" />
    </template>
    <template v-else-if="name === 'check'">
      <path d="m4.5 12.5 5 5 10-11" />
    </template>
    <template v-else-if="name === 'star'">
      <path d="m12 3.5 2.6 5.4 5.9.8-4.3 4.1 1 5.9-5.2-2.8-5.2 2.8 1-5.9-4.3-4.1 5.9-.8Z" />
    </template>
    <template v-else-if="name === 'send'">
      <path d="M3.5 11.5 20.5 4l-7.5 17-2.5-7Z" />
      <path d="m10.5 14 10-10" />
    </template>
    <template v-else-if="name === 'lock'">
      <rect x="5" y="10.5" width="14" height="10" rx="2" />
      <path d="M8 10.5V8a4 4 0 0 1 8 0v2.5" />
    </template>
    <template v-else-if="name === 'refresh'">
      <path d="M19.5 12a7.5 7.5 0 0 1-13.3 4.8" />
      <path d="M4.5 12a7.5 7.5 0 0 1 13.3-4.8" />
      <path d="M18 3.5v4h-4" />
      <path d="M6 20.5v-4h4" />
    </template>
    <template v-else-if="name === 'puzzle'">
      <path d="M5 8h3.5a2 2 0 1 1 4 0H16v3.5a2 2 0 1 1 0 4V19H5v-3.5a2 2 0 1 0 0-4Z" />
    </template>
    <template v-else-if="name === 'timer'">
      <circle cx="12" cy="13.5" r="7" />
      <path d="M12 13.5V10" />
      <path d="M9.5 3h5" />
      <path d="m18 7 1.5-1.5" />
    </template>
    <template v-else-if="name === 'pad'">
      <path d="M7 7.5h10a4.5 4.5 0 0 1 4.4 5.5l-.8 3.6a2.4 2.4 0 0 1-4.2 1L15 16H9l-1.4 1.6a2.4 2.4 0 0 1-4.2-1L2.6 13A4.5 4.5 0 0 1 7 7.5Z" />
      <path d="M7.5 10.5v3M6 12h3" />
      <circle cx="16" cy="11" r=".6" />
      <circle cx="17.5" cy="13" r=".6" />
    </template>
    <template v-else-if="name === 'calendar'">
      <rect x="3.5" y="5" width="17" height="15.5" rx="2" />
      <path d="M3.5 10h17" />
      <path d="M8 3v4M16 3v4" />
    </template>
    <template v-else-if="name === 'swap'">
      <path d="M4 8h14l-3.5-3.5" />
      <path d="M20 16H6l3.5 3.5" />
    </template>
    <template v-else-if="name === 'undo'">
      <path d="M9 14 4 9l5-5" />
      <path d="M4 9h10.5a5.5 5.5 0 0 1 0 11H11" />
    </template>
    <template v-else-if="name === 'sparkle'">
      <path d="M12 3.5c.8 4.3 3.7 7.2 8 8-4.3.8-7.2 3.7-8 8-.8-4.3-3.7-7.2-8-8 4.3-.8 7.2-3.7 8-8Z" />
    </template>
    <template v-else-if="name === 'globe'">
      <circle cx="12" cy="12" r="8.5" />
      <path d="M3.5 12h17" />
      <path d="M12 3.5c2.5 2.6 3.5 5.4 3.5 8.5s-1 5.9-3.5 8.5c-2.5-2.6-3.5-5.4-3.5-8.5s1-5.9 3.5-8.5Z" />
    </template>
    <template v-else-if="name === 'go'">
      <path d="M7.5 5v14l11-7Z" fill="currentColor" />
    </template>
    <template v-else-if="name === 'pause'">
      <path d="M8.5 5v14M15.5 5v14" />
    </template>
    <template v-else-if="name === 'discord'">
      <path d="M20.317 4.37a19.8 19.8 0 0 0-4.885-1.515a.074.074 0 0 0-.079.037c-.21.375-.444.864-.608 1.25a18.3 18.3 0 0 0-5.487 0a13 13 0 0 0-.617-1.25a.08.08 0 0 0-.079-.037A19.7 19.7 0 0 0 3.677 4.37a.1.1 0 0 0-.032.027C.533 9.046-.32 13.58.099 18.057a.08.08 0 0 0 .031.057a19.9 19.9 0 0 0 5.993 3.03a.08.08 0 0 0 .084-.028a14 14 0 0 0 1.226-1.994a.076.076 0 0 0-.041-.106a13 13 0 0 1-1.872-.892a.077.077 0 0 1-.008-.128a10 10 0 0 0 .372-.292a.07.07 0 0 1 .077-.01c3.928 1.793 8.18 1.793 12.062 0a.07.07 0 0 1 .078.01q.181.149.373.292a.077.077 0 0 1-.006.127a12.3 12.3 0 0 1-1.873.892a.077.077 0 0 0-.041.107c.36.698.772 1.362 1.225 1.993a.08.08 0 0 0 .084.028a19.8 19.8 0 0 0 6.002-3.03a.08.08 0 0 0 .032-.054c.5-5.177-.838-9.674-3.549-13.66a.06.06 0 0 0-.031-.03M8.02 15.33c-1.182 0-2.157-1.085-2.157-2.419c0-1.333.956-2.419 2.157-2.419c1.21 0 2.176 1.096 2.157 2.42c0 1.333-.956 2.418-2.157 2.418m7.975 0c-1.183 0-2.157-1.085-2.157-2.419c0-1.333.955-2.419 2.157-2.419c1.21 0 2.176 1.096 2.157 2.42c0 1.333-.946 2.418-2.157 2.418" fill="currentColor" stroke="none" />
    </template>
    <template v-else-if="name === 'github'">
      <path d="M12 .297c-6.63 0-12 5.373-12 12c0 5.303 3.438 9.8 8.205 11.385c.6.113.82-.258.82-.577c0-.285-.01-1.04-.015-2.04c-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729c1.205.084 1.838 1.236 1.838 1.236c1.07 1.835 2.809 1.305 3.495.998c.108-.776.417-1.305.76-1.605c-2.665-.3-5.466-1.332-5.466-5.93c0-1.31.465-2.38 1.235-3.22c-.135-.303-.54-1.523.105-3.176c0 0 1.005-.322 3.3 1.23c.96-.267 1.98-.399 3-.405c1.02.006 2.04.138 3 .405c2.28-1.552 3.285-1.23 3.285-1.23c.645 1.653.24 2.873.12 3.176c.765.84 1.23 1.91 1.23 3.22c0 4.61-2.805 5.625-5.475 5.92c.42.36.81 1.096.81 2.22c0 1.606-.015 2.896-.015 3.286c0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12" fill="currentColor" stroke="none" />
    </template>
    <template v-else-if="name === 'expand'">
      <path d="M14.5 3.5h6v6M9.5 20.5h-6v-6M20.5 3.5 14 10M3.5 20.5 10 14" />
    </template>
    <template v-else-if="name === 'news'">
      <path d="M5 4.5h11.5v15H6.5A1.5 1.5 0 0 1 5 18Z" />
      <path d="M16.5 8.5H19v9.5a1.5 1.5 0 0 1-3 0" />
      <path d="M8 8h5.5M8 11.5h5.5M8 15h3.5" />
    </template>
  </svg>
</template>
