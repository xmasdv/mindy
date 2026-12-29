<script lang="ts">
  import { t } from "#lib/i18n";
  import { theme } from "#lib/theme.svelte";
  import { THEME_LABEL_KEYS, THEMES, type Scheme, type ThemePref } from "#lib/themes";
  import Card from "./settings/Card.svelte";
  import { view, type Density } from "#lib/view.svelte";
  import Row from "./settings/Row.svelte";
  import Segmented from "./settings/Segmented.svelte";
  import Switch from "./settings/Switch.svelte";

  const densities = $derived<{ value: Density; label: string }[]>([
    { value: "comfortable", label: t("view.density.comfortable") },
    { value: "compact", label: t("view.density.compact") },
  ]);

  // One swatch card per registry entry, plus "System" (the plain light and dark themes side by side).
  // A swatch scopes its theme to its own element (data-theme + data-palette) and reads that theme's tokens.
  interface Swatch { scheme: Scheme; palette: string }
  const options = $derived<{ value: ThemePref; label: string; swatches: Swatch[] }[]>([
    { value: "system", label: t(THEME_LABEL_KEYS.system), swatches: [{ scheme: "light", palette: "light" }, { scheme: "dark", palette: "dark" }] },
    ...THEMES.map((entry) => ({
      value: entry.id as ThemePref,
      label: t(THEME_LABEL_KEYS[entry.id]),
      swatches:
        entry.scheme === "system"
          ? ([{ scheme: "light", palette: entry.id }, { scheme: "dark", palette: entry.id }] as Swatch[])
          : [{ scheme: entry.scheme, palette: entry.id }],
    })),
  ]);
</script>

<Card>
  <Row stacked label={t("appearance.theme")} hint={t("appearance.themeHint")}>
    <div class="themes" role="radiogroup" aria-label={t("appearance.theme")}>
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
    label={t("appearance.darkMessages")}
    hint={t("appearance.darkMessagesHint")}
  >
    <Switch checked={theme.darkMessages} onchange={(v) => theme.setDarkMessages(v)} />
  </Row>
  <Row label={t("view.densityLabel")} hint={t("view.densityHint")}>
    <Segmented options={densities} name="density" label={t("view.densityAria")} value={view.density} onchange={(d) => view.setDensity(d)} />
  </Row>
</Card>

<style>
  .themes {
    width: 100%;
    display: grid;
    grid-template-columns: repeat(6, minmax(0, 1fr));
    gap: 8px;
  }
  @media (max-width: 560px) {
    .themes {
      grid-template-columns: repeat(3, minmax(0, 1fr));
    }
  }
  .card {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
    padding: 6px;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    background: var(--surface-base);
    color: var(--text-secondary);
    font-size: var(--text-sm);
    font-weight: 500;
    cursor: pointer;
    transition:
      border-color var(--dur-fast) var(--ease),
      background-color var(--dur-fast) var(--ease),
      color var(--dur-fast) var(--ease),
      box-shadow var(--dur-fast) var(--ease),
      transform var(--dur-fast) var(--ease);
  }
  .card:hover {
    border-color: var(--border-strong);
    background: var(--selection-hover);
    color: var(--text-primary);
    box-shadow: var(--btn-shadow);
    transform: translateY(-1px);
  }
  .card.selected {
    border-color: var(--action-primary);
    background: var(--selection-rest);
    color: var(--text-primary);
    font-weight: 600;
    box-shadow:
      0 0 0 1px var(--action-primary),
      0 0 0 3px var(--focus-ring);
  }
  .card.selected:hover {
    transform: none;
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
    height: 44px;
    overflow: hidden;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-sm);
    box-shadow: var(--card-shadow);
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
    background: var(--nav-bg);
    border-right: 1px solid var(--pane-border);
  }
  .mini-content {
    position: relative;
    flex: 1;
    min-width: 0;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 7px 6px;
    background: var(--canvas-content);
    margin: min(var(--pane-inset), 3px) min(var(--pane-inset), 3px) min(var(--pane-inset), 3px) 0;
    border-radius: min(var(--radius-pane), 5px);
    box-shadow: var(--pane-shadow);
  }
  .mini-content b {
    height: 3px;
    border-radius: 2px;
    background: var(--text-secondary);
    opacity: 0.5;
  }
  .mini-content b.short {
    width: 62%;
  }
  .mini-content i {
    position: absolute;
    right: 5px;
    bottom: 5px;
    width: 45%;
    max-width: 15px;
    height: 7px;
    border-radius: 3px;
    background: var(--action-primary);
  }
  .sw:has(.half + .half) .mini-content {
    padding: 7px 4px;
  }
  .sw:has(.half + .half) .mini-content i {
    right: 3px;
    bottom: 4px;
    width: 9px;
    max-width: 45%;
    height: 5px;
    border-radius: 2px;
  }
  .name {
    text-align: center;
    line-height: 1.25;
  }
</style>
