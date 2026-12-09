<script lang="ts">
  // Provisional logo option 01 (assets/brand-production/mindy-mark.svg), theme-aware envelope stroke.
  let { size = 28 }: { size?: number } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 512 512" fill="none" aria-hidden="true" focusable="false">
  <path
    d="M96 336V196L256 320L416 196V336"
    stroke="currentColor"
    stroke-width="36"
    stroke-linecap="round"
    stroke-linejoin="round"
  />
  <path d="M88 112Q160 118 224 198" stroke="#0EA5A4" stroke-width="30" stroke-linecap="round" />
  <path d="M288 198Q352 118 424 112" stroke="#2563EB" stroke-width="30" stroke-linecap="round" />
</svg>
