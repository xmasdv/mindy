<script lang="ts">
  import { tr } from "#lib/locale.svelte";
  import { theme } from "#lib/theme.svelte";
  import { getTheme, SYSTEM_LABEL, THEMES, type ThemePref } from "#lib/themes";
  import Card from "./settings/Card.svelte";
  import Row from "./settings/Row.svelte";
  import ViewSettings from "./ViewSettings.svelte";

  // "System" previews the plain light/dark pair from the registry.
  const lightSwatch = getTheme("light")!.swatch;
  const darkSwatch = getTheme("dark")!.swatch;
  const systemBackground = `linear-gradient(135deg, ${lightSwatch[0]} 50%, ${darkSwatch[0]} 50%)`;
  const systemAccent = lightSwatch[1];

  // One swatch card per registry entry, plus "System" (follows Windows).
  const options = $derived<{ value: ThemePref; label: string; swatch: [string, string] | null }[]>([
    { value: "system", label: tr(SYSTEM_LABEL.en, SYSTEM_LABEL.es), swatch: null },
    ...THEMES.map((t) => ({ value: t.id as ThemePref, label: tr(t.label.en, t.label.es), swatch: [...t.swatch] as [string, string] })),
  ]);
</script>

<Card>
  <Row label={tr("Theme", "Tema")} hint={tr("System follows Windows between Light and Dark.", "Sistema sigue a Windows entre Claro y Oscuro.")}>
    <div class="themes" role="radiogroup" aria-label={tr("Theme", "Tema")}>
      {#each options as o (o.value)}
        <label class={["card", theme.pref === o.value && "selected"]}>
          <input type="radio" name="theme" value={o.value} checked={theme.pref === o.value} onchange={() => theme.set(o.value)} />
          <span class="sw" aria-hidden="true" style:background={o.swatch ? o.swatch[0] : systemBackground}>
            <i style:background={o.swatch ? o.swatch[1] : systemAccent}></i>
          </span>
          <span class="name">{o.label}</span>
        </label>
      {/each}
    </div>
  </Row>
  <ViewSettings />
</Card>

<style>
  .themes {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    justify-content: flex-end;
  }
  .card {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    width: 84px;
    padding: var(--space-2);
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    background: var(--surface-base);
    font-size: var(--text-sm);
    cursor: pointer;
  }
  .card:hover {
    background: var(--selection-hover);
  }
  .card.selected {
    border-color: var(--selection-edge);
    background: var(--selection-rest);
    font-weight: 600;
  }
  .card input {
    position: absolute;
    opacity: 0;
    inset: 0;
    margin: 0;
    cursor: pointer;
  }
  .card:has(input:focus-visible) {
    outline: 2px solid var(--border-focus);
    outline-offset: 2px;
  }
  .sw {
    display: block;
    position: relative;
    height: 36px;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-sm);
  }
  .sw i {
    position: absolute;
    right: 6px;
    bottom: 6px;
    width: 16px;
    height: 8px;
    border-radius: 2px;
  }
  .name {
    text-align: center;
  }
</style>
