<script lang="ts">
  import "../app.css";
  import "#lib/theme.svelte"; // applies the saved theme before the first paint
  import "#lib/locale.svelte"; // applies the saved language
  import { onMount } from "svelte";
  import { allowsNativeContextMenu } from "#lib/folder-actions";
  import { updates } from "#lib/update-client";
  import { mountMainUpdateNotice } from "#lib/update-notice";
  import TitleBar from "#lib/components/TitleBar.svelte";
  onMount(() => {
    let stopUpdates = () => {};
    if (
      !window.location.pathname.startsWith("/compose") &&
      !window.location.pathname.startsWith("/message") &&
      !window.location.pathname.startsWith("/contacts")
    ) {
      stopUpdates = mountMainUpdateNotice(() => updates.start());
    }
    // Hide the WebView menu (Back, Reload, Print…) everywhere except editable text.
    const suppress = (event: MouseEvent) => {
      if (!allowsNativeContextMenu(event.target)) event.preventDefault();
    };
    // Defense-in-depth: never let an external or non-app <a href> click navigate a Mindy window.
    const blockExternalLink = (event: MouseEvent) => {
      const target = event.target;
      const el = target instanceof Element ? target : (target as Node | null)?.parentElement ?? null;
      const anchor = el?.closest("a[href]") as HTMLAnchorElement | null;
      if (!anchor) return;
      const rawHref = (anchor.getAttribute("href") ?? "").trim();
      if (!rawHref || rawHref.startsWith("#")) return;
      try {
        const resolved = new URL(rawHref, window.location.href);
        const loc = window.location;
        if (
          (resolved.protocol === "http:" || resolved.protocol === "https:" || resolved.protocol === "tauri:") &&
          resolved.protocol === loc.protocol &&
          resolved.hostname === loc.hostname &&
          resolved.port === loc.port &&
          !resolved.username &&
          !resolved.password
        ) {
          return;
        }
      } catch {
        // Malformed URL: block navigation.
      }
      event.preventDefault();
    };
    document.addEventListener("contextmenu", suppress);
    document.addEventListener("click", blockExternalLink, true);
    document.addEventListener("auxclick", blockExternalLink, true);
    return () => {
      stopUpdates();
      document.removeEventListener("contextmenu", suppress);
      document.removeEventListener("click", blockExternalLink, true);
      document.removeEventListener("auxclick", blockExternalLink, true);
    };
  });
  let { children } = $props();
</script>

<TitleBar />
{@render children()}
