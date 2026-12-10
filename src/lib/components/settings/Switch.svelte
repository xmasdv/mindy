<script lang="ts">
  let { checked, disabled = false, onchange, label }: { checked: boolean; disabled?: boolean; onchange: (value: boolean) => void; label?: string } = $props();
</script>

<input class="switch" type="checkbox" role="switch" aria-label={label} {disabled} {checked} onchange={(event) => onchange(event.currentTarget.checked)} />

<style>
  .switch {
    appearance: none;
    position: relative;
    flex: none;
    width: 34px;
    height: 20px;
    margin: 0;
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    background: var(--surface-base);
    cursor: pointer;
    transition: background-color var(--dur-fast) var(--ease), border-color var(--dur-fast) var(--ease);
  }
  .switch::after {
    content: "";
    position: absolute;
    top: 2px;
    left: 2px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--border-strong);
    transition: transform var(--dur-fast) var(--ease), background-color var(--dur-fast) var(--ease);
  }
  .switch:checked {
    border-color: var(--selection-edge);
    background: var(--selection-edge);
  }
  .switch:checked::after {
    transform: translateX(14px);
    background: var(--surface-base);
  }
  .switch:focus-visible {
    outline: 2px solid var(--border-focus);
    outline-offset: 2px;
  }
  .switch:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
