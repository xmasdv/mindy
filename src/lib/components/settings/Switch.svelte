<script lang="ts">
  let { checked, disabled = false, onchange, label }: { checked: boolean; disabled?: boolean; onchange: (value: boolean) => void; label?: string } = $props();
</script>

<input class="switch" type="checkbox" role="switch" aria-label={label} {disabled} {checked} onchange={(event) => onchange(event.currentTarget.checked)} />

<style>
  .switch {
    appearance: none;
    position: relative;
    flex: none;
    width: 36px;
    height: 21px;
    margin: 0;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-pill);
    background: var(--surface-sunken);
    cursor: pointer;
    transition:
      background-color var(--dur-fast) var(--ease),
      border-color var(--dur-fast) var(--ease),
      box-shadow var(--dur-fast) var(--ease);
  }
  .switch:hover:not(:disabled):not(:checked) {
    border-color: var(--border-strong);
  }
  .switch::after {
    content: "";
    position: absolute;
    top: 2px;
    left: 2px;
    width: 15px;
    height: 15px;
    border-radius: 50%;
    background: var(--surface-raised);
    box-shadow: var(--thumb-shadow);
    transition:
      transform 160ms cubic-bezier(0.34, 1.56, 0.64, 1),
      background-color var(--dur-fast) var(--ease),
      box-shadow var(--dur-fast) var(--ease);
  }
  .switch:checked {
    border-color: var(--action-primary);
    background: var(--action-primary);
  }
  .switch:checked::after {
    transform: translateX(15px);
    background: var(--action-primary-text);
  }
  .switch:focus-visible {
    outline: none;
    border-color: var(--border-focus);
    box-shadow: 0 0 0 3px var(--focus-ring);
  }
  .switch:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
