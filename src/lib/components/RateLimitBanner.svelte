<script lang="ts">
  import { t } from "#lib/i18n";
  import { formatRetryIn } from "#lib/rate-limit";

  interface Props {
    retryAtMs: number;
    account?: string;
  }
  let { retryAtMs, account }: Props = $props();

  let now = $state(Date.now());
  $effect(() => {
    void retryAtMs;
    now = Date.now();
    const timer = setInterval(() => {
      now = Date.now();
    }, 1000);
    return () => clearInterval(timer);
  });

  const retry = $derived(formatRetryIn(retryAtMs, now));
  const message = $derived(
    account ? t("rateLimit.bannerAccount", { account, retry }) : t("rateLimit.banner", { retry }),
  );
</script>

<div class="banner calm rate-limit" role="status" aria-live="polite">
  {message}
</div>

<style>
  .banner {
    padding: 2px var(--space-4) 6px;
    font-size: var(--text-sm);
    color: var(--text-secondary);
    border-bottom: 1px solid var(--border-subtle);
    overflow-wrap: anywhere;
  }
</style>
