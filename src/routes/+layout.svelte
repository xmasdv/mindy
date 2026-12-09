<script lang="ts">
  import "../app.css";
  import "$lib/theme.svelte"; // applies the saved theme before the first paint
  let { children } = $props();
</script>

{@render children()}
