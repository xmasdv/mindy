<script lang="ts">
  import "../app.css";
  import "#lib/theme.svelte"; // applies the saved theme before the first paint
  import "#lib/locale.svelte"; // applies the saved language
  import { onMount } from "svelte";
  import { allowsNativeContextMenu } from "#lib/folder-actions";
  import { updates } from "#lib/update-client";
  import TitleBar from "#lib/components/TitleBar.svelte";
  onMount(() => {
    if (
      !window.location.pathname.startsWith("/compose") &&
      !window.location.pathname.startsWith("/message") &&
      !window.location.pathname.startsWith("/contacts")
    ) {
      void updates.start();
    }
    // Hide the WebView menu (Back, Reload, Print…) everywhere except editable text.
    const suppress = (event: MouseEvent) => {
      if (!allowsNativeContextMenu(event.target)) event.preventDefault();
    };
    document.addEventListener("contextmenu", suppress);
    return () => document.removeEventListener("contextmenu", suppress);
  });
  let { children } = $props();
</script>

<TitleBar />
{@render children()}
