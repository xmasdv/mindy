<script lang="ts">
  import { accountColor, type Provider } from "#lib/providers";

  export type ProviderIconKind = Provider | "icloud" | "yahoo" | "custom";

  let { provider, accountId = "", size = 18 }: { provider: ProviderIconKind; accountId?: string; size?: number } = $props();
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
    <ellipse cx="9.5" cy="12" rx="3.4" ry="4" fill="none" stroke="#fff" stroke-width="2" />
    <path d="M15.2 9.5h3.8M15.2 12h3.8M15.2 14.5h3.8" stroke="#fff" stroke-width="1.4" stroke-linecap="round" opacity=".85" />
  {:else if provider === "icloud"}
    <rect x="2.5" y="4.5" width="19" height="15" rx="2.5" fill="#3b82f6" />
    <path d="M8.5 15h7.2a2.6 2.6 0 0 0 .3-5.18A3.8 3.8 0 0 0 8.8 9.2 2.8 2.8 0 0 0 8.5 15Z" fill="#fff" />
  {:else if provider === "yahoo"}
    <rect x="2.5" y="4.5" width="19" height="15" rx="2.5" fill="#6001d2" />
    <path d="M7.5 8.5 11 13.2V16.5h2v-3.3l3.5-4.7h-2.2L12 11.7 9.7 8.5H7.5Z" fill="#fff" />
    <circle cx="17.2" cy="15.3" r="1.1" fill="#fff" />
  {:else if provider === "custom"}
    <rect x="2.5" y="5" width="19" height="14" rx="2.5" fill="#475569" />
    <path d="m4.5 8 7.5 5.5L19.5 8" fill="none" stroke="#fff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" />
  {:else}
    <rect x="2.5" y="5" width="19" height="14" rx="2.5" fill={accountColor(accountId)} />
    <path d="m4 8 8 6 8-6" fill="none" stroke="#fff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" />
  {/if}
</svg>

<style>
  .provider { flex: none; }
</style>
