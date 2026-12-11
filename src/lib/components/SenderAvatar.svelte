<script lang="ts">
  import { logoState, senderLogo } from "#lib/sender-logo.svelte";
  import type { MessageRef } from "#lib/types";

  // The sender's circle: their brand logo when one is known, else the initials.
  // The logo is looked up lazily (once per message, cached) and only if enabled in Settings. The backend reads
  // the message's own headers (dmarc=pass, never Junk), so a row without a ref (display-only) shows initials.
  let { email, message = null, label, background, size = 36 }: { email: string; message?: MessageRef | null; label: string; background: string; size?: number } = $props();

  let logo = $state<string | null>(null);

  $effect(() => {
    void logoState.version;
    const address = email;
    const ref = message;
    let live = true;
    logo = null;
    if (address && ref) void senderLogo(address, ref).then((found) => { if (live) logo = found; });
    return () => { live = false; };
  });
</script>

<span class="avatar" class:logo={!!logo} aria-hidden="true" style:background={logo ? undefined : background} style:width="{size}px" style:height="{size}px" style:font-size={size >= 40 ? "var(--text-sm)" : undefined}>
  {#if logo}<img src={logo} alt="" decoding="async" draggable="false" />{:else}{label}{/if}
</span>

<style>
  .avatar {
    flex: none;
    display: grid;
    place-items: center;
    overflow: hidden;
    border-radius: 50%;
    color: var(--avatar-text);
    font-size: var(--text-sm);
    font-weight: 600;
    letter-spacing: 0.02em;
    line-height: 1;
  }
  /* Logos sit on white in light themes and inside a subtle ring in dark ones. */
  .avatar.logo {
    background: var(--logo-tile-bg);
    box-shadow: inset 0 0 0 1px var(--border-subtle);
  }
  :global(:root[data-theme="dark"]) .avatar.logo {
    box-shadow: inset 0 0 0 1px var(--logo-ring-dark);
  }
  img {
    width: 100%;
    height: 100%;
    padding: 12%;
    box-sizing: border-box;
    object-fit: contain;
  }
</style>
