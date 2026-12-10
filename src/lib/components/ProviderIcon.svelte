<script lang="ts">
  import { accountColor, type Provider } from "#lib/providers";

  let { provider, accountId, size = 18 }: { provider: Provider; accountId: string; size?: number } = $props();
</script>

<!-- Drawn locally; decorative (the account address is always shown beside it). -->
<svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true" focusable="false" class="provider">
  {#if provider === "gmail"}
    <rect x="2.5" y="5" width="19" height="14" rx="2.5" fill="#fff" stroke="#d1d5db" />
    <path d="M3.5 7.5 12 14l8.5-6.5" fill="none" stroke="#ea4335" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" />
    <path d="M3.5 7.5V17" stroke="#4285f4" stroke-width="2.2" stroke-linecap="round" />
    <path d="M20.5 7.5V17" stroke="#34a853" stroke-width="2.2" stroke-linecap="round" />
  {:else if provider === "outlook"}
    <rect x="2.5" y="4.5" width="19" height="15" rx="2.5" fill="#0a64ad" />
    <ellipse cx="10" cy="12" rx="3.6" ry="4.2" fill="none" stroke="#fff" stroke-width="2" />
    <path d="M15.5 9.5h4M15.5 12h4M15.5 14.5h4" stroke="#fff" stroke-width="1.2" stroke-linecap="round" opacity=".8" />
  {:else}
    <rect x="2.5" y="5" width="19" height="14" rx="2.5" fill={accountColor(accountId)} />
    <path d="m4 8 8 6 8-6" fill="none" stroke="#fff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" />
  {/if}
</svg>

<style>
  .provider { flex: none; }
</style>
