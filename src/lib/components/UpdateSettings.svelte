<script lang="ts">
  import { onMount } from "svelte";
  import { updates, subscribeUpdates } from "$lib/update-client";
  import type { UpdateState } from "$lib/update";
  let state: UpdateState = $state({ status: "unconfigured" });
  onMount(() => subscribeUpdates(value => { state = value; }));
  function install() {
    if (state.status === "available" && window.confirm(`Install Mindy ${state.version}? The application may close.`)) {
      void updates.install();
    }
  }
</script>

<section aria-labelledby="updates-heading">
  <h3 id="updates-heading">Updates</h3>
  {#if state.status === "unconfigured"}
    <p>Updates are unavailable in this build. No trusted update source is configured.</p>
  {:else if state.status === "checking"}
    <p>Checking for updates…</p>
  {:else if state.status === "available"}
    <p>Version {state.version} is available.</p>
    <button type="button" onclick={install}>Install update…</button>
  {:else if state.status === "current"}
    <p>Mindy is up to date.</p>
  {:else if state.status === "installing"}
    <p>Downloading and installing the verified update…</p>
  {:else if state.status === "installed"}
    <p>Update installed. Restart Mindy if it did not restart automatically.</p>
  {:else if state.status === "error"}
    <p role="alert">Update failed: {state.message}</p>
  {/if}
  <button type="button" onclick={() => void updates.check()} disabled={state.status === "unconfigured" || state.status === "checking" || state.status === "installing"}>Check for updates</button>
</section>
