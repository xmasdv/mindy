<script lang="ts">
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import SignaturesSettings from "./SignaturesSettings.svelte";

  let { onclose }: { onclose: () => void } = $props();
</script>

<Modal label="Settings" width="820px" onrequestclose={onclose}>
  <div class="settings">
    <header>
      <h2>Settings</h2>
      <button class="icon-btn" type="button" aria-label="Close settings" onclick={onclose}><Icon name="x" /></button>
    </header>
    <div class="sections">
      <SignaturesSettings />
    </div>
  </div>
</Modal>

<style>
  .settings {
    display: flex;
    flex-direction: column;
    max-height: calc(100vh - 48px);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--space-3) var(--space-3) var(--space-2) var(--space-5);
    border-bottom: 1px solid var(--border-subtle);
  }
  h2 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
    font-family: var(--font-display);
  }
  .sections {
    overflow-y: auto;
  }
</style>
