<script lang="ts">
  import { tr } from "#lib/locale.svelte";
  import { theme } from "#lib/theme.svelte";
  import { SYSTEM_LABEL, THEMES, type Scheme, type ThemePref } from "#lib/themes";
  import Card from "./settings/Card.svelte";
  import Row from "./settings/Row.svelte";
  import Switch from "./settings/Switch.svelte";
  import ViewSettings from "./ViewSettings.svelte";

  // One swatch card per registry entry, plus "System" (the plain light and dark themes side by side).
  // A swatch scopes its theme to its own element (data-theme + data-palette) and reads that theme's tokens.
  interface Swatch { scheme: Scheme; palette: string }
  const options = $derived<{ value: ThemePref; label: string; swatches: Swatch[] }[]>([
    { value: "system", label: tr(SYSTEM_LABEL.en, SYSTEM_LABEL.es), swatches: [{ scheme: "light", palette: "light" }, { scheme: "dark", palette: "dark" }] },
    ...THEMES.map((t) => ({
      value: t.id as ThemePref,
      label: tr(t.label.en, t.label.es),
      swatches:
        t.scheme === "system"
          ? ([{ scheme: "light", palette: t.id }, { scheme: "dark", palette: t.id }] as Swatch[])
          : [{ scheme: t.scheme, palette: t.id }],
    })),
  ]);
</script>

<Card>
  <Row label={tr("Theme", "Tema")} hint={tr("System follows Windows between Light and Dark.", "Sistema sigue a Windows entre Claro y Oscuro.")}>
    <div class="themes" role="radiogroup" aria-label={tr("Theme", "Tema")}>
      {#each options as o (o.value)}
        <label class={["card", theme.pref === o.value && "selected"]}>
          <input type="radio" name="theme" value={o.value} checked={theme.pref === o.value} onchange={() => theme.set(o.value)} />
          <span class="sw" aria-hidden="true">
            {#each o.swatches as s (`${s.palette}-${s.scheme}`)}
              <!-- A miniature window in the theme's own tokens: sidebar, content with text lines, primary action. -->
              <span class="half" data-theme={s.scheme} data-palette={s.palette}>
                <span class="mini-side"></span>
                <span class="mini-content"><b></b><b class="short"></b><i></i></span>
              </span>
            {/each}
          </span>
          <span class="name">{o.label}</span>
        </label>
      {/each}
    </div>
  </Row>
  <Row
    interactive
    label={tr("Show messages in dark mode when the theme is dark", "Mostrar mensajes en modo oscuro cuando el tema es oscuro")}
    hint={tr("Adapts light emails to match dark themes while keeping images unchanged.", "Adapta los correos claros a los temas oscuros sin modificar las imágenes.")}
  >
    <Switch checked={theme.darkMessages} onchange={(v) => theme.setDarkMessages(v)} />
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
    display: flex;
    height: 36px;
    overflow: hidden;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-sm);
  }
  .half {
    flex: 1;
    display: flex;
    min-width: 0;
    background: var(--canvas-app);
  }
  .mini-side {
    flex: none;
    width: 30%;
    background: var(--canvas-app);
    border-right: 1px solid var(--pane-border);
  }
  .mini-content {
    position: relative;
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 6px 5px;
    background: var(--canvas-content);
    margin: min(var(--pane-inset), 3px) min(var(--pane-inset), 3px) min(var(--pane-inset), 3px) 0;
    border-radius: min(var(--radius-pane), 5px);
    box-shadow: var(--pane-shadow);
  }
  .mini-content b {
    height: 3px;
    border-radius: 2px;
    background: var(--text-secondary);
    opacity: 0.55;
  }
  .mini-content b.short {
    width: 60%;
  }
  .mini-content i {
    position: absolute;
    right: 5px;
    bottom: 5px;
    width: 14px;
    height: 7px;
    border-radius: 2px;
    background: var(--action-primary);
  }
  .name {
    text-align: center;
  }
</style>
