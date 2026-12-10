<script lang="ts">
  import { tr } from "#lib/locale.svelte";
  import { view, type Density, type PanePosition } from "#lib/view.svelte";

  const DENSITIES: { value: Density; label: string; es: string; hint: string; hintEs: string }[] = [
    { value: "comfortable", label: "Comfortable", es: "Cómoda", hint: "Avatar and preview", hintEs: "Avatar y vista previa" },
    { value: "compact", label: "Compact", es: "Compacta", hint: "One line per message", hintEs: "Una línea por mensaje" },
  ];
  const PANES: { value: PanePosition; label: string; es: string }[] = [
    { value: "right", label: "Right", es: "Derecha" },
    { value: "bottom", label: "Bottom", es: "Abajo" },
    { value: "hidden", label: "Hidden", es: "Oculto" },
  ];
</script>

<section aria-labelledby="view-heading">
  <h3 id="view-heading">{tr("View", "Vista")}</h3>
  <div class="group" role="radiogroup" aria-label={tr("Density", "Densidad")}>
    {#each DENSITIES as d (d.value)}
      <label class={["opt", view.density === d.value && "selected"]}>
        <input type="radio" name="density" value={d.value} checked={view.density === d.value} onchange={() => view.setDensity(d.value)} />
        <span class="name">{tr(d.label, d.es)}</span>
        <span class="hint">{tr(d.hint, d.hintEs)}</span>
      </label>
    {/each}
  </div>
  <div class="group three" role="radiogroup" aria-label={tr("Reading pane", "Panel de lectura")}>
    {#each PANES as p (p.value)}
      <label class={["opt", view.pane === p.value && "selected"]}>
        <input type="radio" name="pane" value={p.value} checked={view.pane === p.value} onchange={() => view.setPane(p.value)} />
        <span class="name">{tr(p.label, p.es)}</span>
        <span class="hint">{tr("Reading pane", "Panel de lectura")}</span>
      </label>
    {/each}
  </div>
</section>

<style>
  h3 {
    margin: var(--space-4) 0 var(--space-2);
    font-size: var(--text-md);
    font-weight: 600;
  }
  .group {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: var(--space-2);
    margin-bottom: var(--space-2);
  }
  .group.three {
    grid-template-columns: repeat(3, 1fr);
  }
  .opt {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: var(--space-2) var(--space-3);
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    background: var(--surface-base);
  }
  .opt:hover {
    border-color: var(--border-strong);
  }
  .opt.selected {
    border-color: var(--selection-edge);
    background: var(--selection-rest);
  }
  .opt:has(input:focus-visible) {
    outline: 2px solid var(--border-focus);
    outline-offset: 1px;
  }
  .opt input {
    position: absolute;
    opacity: 0;
    inset: 0;
    margin: 0;
  }
  .name {
    font-weight: 600;
  }
  .hint {
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
</style>
