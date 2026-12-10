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
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    overflow: hidden;
    background: var(--surface-base);
  }
  .opt {
    position: relative;
    padding: 4px var(--space-3);
    font-size: var(--text-sm);
    cursor: pointer;
    white-space: nowrap;
  }
  .opt + .opt {
    border-left: 1px solid var(--border-default);
  }
  .opt:hover {
    background: var(--surface-hover, var(--selection-rest));
  }
  .opt.selected {
    background: var(--selection-rest);
    color: var(--text-primary);
    font-weight: 600;
    box-shadow: inset 0 -2px 0 var(--selection-edge);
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
    outline-offset: -2px;
  }
</style>
