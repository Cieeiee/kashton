<script setup lang="ts">
defineProps<{ country: string }>();
</script>

<template>
  <svg viewBox="0 0 30 20" class="flag" aria-hidden="true">
    <rect width="30" height="20" fill="#fff" />
    <circle v-if="country === 'jp'" cx="15" cy="10" r="6" fill="#d71440" />
    <g v-else-if="country === 'sg'">
      <rect width="30" height="10" fill="#ef3340" />
      <circle cx="6" cy="5" r="4" fill="white" />
      <circle cx="7.6" cy="5" r="3.4" fill="#ef3340" />
      <path d="M6 5h4 M7 3h2 M7 7h2" stroke="white" stroke-dasharray="1 1" />
    </g>
    <g v-else>
      <path d="M0 1h30M0 4h30M0 7h30M0 10h30M0 13h30M0 16h30M0 19h30" stroke="#bc2642" stroke-width="1.6" />
      <rect width="13" height="11" fill="#26427b" />
      <path d="M1 2h11M2 4h10M1 6h11M2 8h10" stroke="white" stroke-dasharray="1 1" />
    </g>
  </svg>
</template>
