<script lang="ts">
  import "../app.css";
  import "#lib/theme.svelte"; // applies the saved theme before the first paint
  import "#lib/locale.svelte"; // applies the saved language
  import { onMount } from "svelte";
  import { updates } from "#lib/update-client";
  import TitleBar from "#lib/components/TitleBar.svelte";
  onMount(() => { void updates.start(); });
  let { children } = $props();
</script>

<TitleBar />
{@render children()}
