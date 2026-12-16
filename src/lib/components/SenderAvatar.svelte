<script lang="ts">
  import { logoState, senderLogo } from "#lib/sender-logo.svelte";

  // The sender's circle: their brand logo when one is known, else the initials. A logo is asked for only
  // when the row is verified (`verified`, decided when the list was fetched) AND this avatar is on screen;
  // the answer is cached per domain and nothing is asked at all when lookups are off in Settings.
  // Order: the contact's photo (only for a verified sender, so a spoofed "boss@" cannot show the boss's photo),
  // then the brand logo, then the initials. `photo` is a data: URI the caller already fetched.
  let { email, verified = false, label, background, size = 36, photo = null }: { email: string; verified?: boolean; label: string; background: string; size?: number; photo?: string | null } = $props();

  let logo = $state<string | null>(null);
  let failedLogo = $state<string | null>(null);
  let el = $state<HTMLElement>();
  let visible = $state(false);
  const shownPhoto = $derived(verified && photo ? photo : null);
  const shownLogo = $derived(!shownPhoto && logo && logo !== failedLogo ? logo : null);

  $effect(() => {
    if (!el || visible) return;
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) visible = true;
    });
    observer.observe(el);
    return () => observer.disconnect();
  });

  $effect(() => {
    void logoState.version;
    const address = email;
    let live = true;
    logo = null;
    failedLogo = null;
    if (address && verified && visible && !shownPhoto) void senderLogo(address).then((found) => { if (live) logo = found; });
    return () => { live = false; };
  });
</script>

<span bind:this={el} class="avatar" class:logo={!!shownLogo} aria-hidden="true" style:background={shownPhoto || shownLogo ? undefined : background} style:width="{size}px" style:height="{size}px" style:font-size={size >= 40 ? "var(--text-sm)" : undefined}>
  {#if shownPhoto}<img class="photo" src={shownPhoto} alt="" decoding="async" draggable="false" />{:else if shownLogo}<img src={shownLogo} alt="" decoding="async" draggable="false" onerror={() => { failedLogo = shownLogo; }} />{:else}{label}{/if}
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
  img.photo {
    padding: 0;
    object-fit: cover;
  }
  img {
    width: 100%;
    height: 100%;
    padding: 12%;
    box-sizing: border-box;
    object-fit: contain;
  }
</style>
