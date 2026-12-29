<script lang="ts">
  // Mindy brand artwork:
  // - "mark": transparent envelope M with teal/blue arcs (assets/brand-production/mindy-mark.svg).
  // - "icon": current teal rounded-tile app icon (assets/brand-production/mindy-app-icon.svg).
  const uid = $props.id();
  let { size = 28, variant = "mark" }: { size?: number; variant?: "mark" | "icon" } = $props();
</script>

{#if variant === "icon"}
  <svg width={size} height={size} viewBox="0 0 512 512" fill="none" aria-hidden="true" focusable="false">
    <defs>
      <linearGradient id="{uid}-bg" x1="0" y1="0" x2="512" y2="512" gradientUnits="userSpaceOnUse">
        <stop offset="0" stop-color="#0EA5A4" />
        <stop offset="1" stop-color="#086C6A" />
      </linearGradient>
    </defs>
    <rect x="4" y="4" width="504" height="504" rx="112" fill="url(#{uid}-bg)" />
    <rect x="5" y="5" width="502" height="502" rx="111" stroke="#FFFFFF" stroke-opacity="0.18" stroke-width="2" />
    <g transform="translate(51.2 46) scale(0.8)">
      <path d="M96 336V196L256 320L416 196V336" stroke="#FFFFFF" stroke-width="36" stroke-linecap="round" stroke-linejoin="round" />
      <path d="M88 112Q160 118 224 198" stroke="#2563EB" stroke-width="30" stroke-linecap="round" />
      <path d="M288 198Q352 118 424 112" stroke="#6096FF" stroke-width="30" stroke-linecap="round" />
    </g>
  </svg>
{:else}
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
{/if}
