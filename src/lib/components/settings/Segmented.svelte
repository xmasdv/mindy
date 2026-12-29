<script lang="ts" generics="T extends string">
  let { options, value, name, label, onchange }: { options: { value: T; label: string }[]; value: T; name: string; label: string; onchange: (value: T) => void } = $props();
</script>

<div class="seg" role="radiogroup" aria-label={label}>
  {#each options as o (o.value)}
    <label class={["opt", value === o.value && "selected"]}>
      <input type="radio" {name} value={o.value} checked={value === o.value} onchange={() => onchange(o.value)} />
      <span>{o.label}</span>
    </label>
  {/each}
</div>

<style>
  .seg {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    min-height: 32px;
    padding: 2px;
    border: 1px solid var(--border-subtle);
    border-radius: calc(var(--radius-md) + 2px);
    background: var(--surface-sunken);
  }
  .opt {
    position: relative;
    padding: 4px 12px;
    border-radius: calc(var(--radius-md) - 1px);
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--text-secondary);
    cursor: pointer;
    white-space: nowrap;
    transition:
      background-color var(--dur-fast) var(--ease),
      color var(--dur-fast) var(--ease),
      box-shadow var(--dur-fast) var(--ease);
  }
  .opt:hover:not(.selected) {
    color: var(--text-primary);
    background: var(--action-quiet-hover);
  }
  .opt.selected {
    background: var(--surface-raised);
    color: var(--text-primary);
    font-weight: 600;
    box-shadow: var(--btn-shadow);
  }
  .opt input {
    position: absolute;
    opacity: 0;
    inset: 0;
    margin: 0;
    cursor: pointer;
  }
  .opt:has(input:focus-visible) {
    outline: 2px solid var(--border-focus);
    outline-offset: 1px;
  }
</style>
