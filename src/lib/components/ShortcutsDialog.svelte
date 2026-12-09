<script lang="ts">
  import { SHORTCUTS, type Shortcut, type ShortcutGroup } from "$lib/shortcuts";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  let { onclose }: { onclose: () => void } = $props();

  const GROUPS: ShortcutGroup[] = ["Messages", "Navigation", "Composer", "General"];
  const byGroup = (group: ShortcutGroup): Shortcut[] => SHORTCUTS.filter((s) => s.group === group);
</script>

<Modal label="Keyboard shortcuts" width="560px" onrequestclose={onclose}>
  <div class="dialog">
    <header>
      <h2>Keyboard shortcuts</h2>
      <button class="icon-btn" type="button" aria-label="Close" onclick={onclose}><Icon name="x" /></button>
    </header>
    <div class="body">
      {#each GROUPS as group (group)}
        <section>
          <h3>{group}</h3>
          <dl>
            {#each byGroup(group) as s (s.id)}
              <dt>{s.label}</dt>
              <dd>
                {#each s.display as keys, i (keys)}
                  {#if i > 0}<span class="or">or</span>{/if}
                  <kbd>{keys}</kbd>
                {/each}
              </dd>
            {/each}
          </dl>
        </section>
      {/each}
      <p class="hint">Single-letter shortcuts are off while you type or while a dialog is open.</p>
    </div>
  </div>
</Modal>

<style>
  .dialog {
    display: flex;
    flex-direction: column;
    max-height: calc(100vh - 96px);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--space-3) var(--space-3) var(--space-3) var(--space-5);
    border-bottom: 1px solid var(--border-subtle);
  }
  h2 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
  }
  .body {
    overflow-y: auto;
    padding: var(--space-4) var(--space-5) var(--space-5);
  }
  h3 {
    margin: var(--space-3) 0 var(--space-2);
    font-size: var(--text-sm);
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-secondary);
  }
  dl {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 6px var(--space-4);
    margin: 0;
  }
  dt {
    color: var(--text-primary);
  }
  dd {
    margin: 0;
    display: flex;
    align-items: center;
    gap: 4px;
    justify-content: flex-end;
  }
  .or {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }
  .hint {
    margin: var(--space-4) 0 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
</style>
