<script lang="ts">
  import { t } from "#lib/i18n";
  import { view, type Density, type PanePosition } from "#lib/view.svelte";
  import Row from "./settings/Row.svelte";
  import Segmented from "./settings/Segmented.svelte";

  const densities = $derived<{ value: Density; label: string }[]>([
    { value: "comfortable", label: t("view.density.comfortable") },
    { value: "compact", label: t("view.density.compact") },
  ]);
  const panes = $derived<{ value: PanePosition; label: string }[]>([
    { value: "right", label: t("view.pane.right") },
    { value: "bottom", label: t("view.pane.bottom") },
    { value: "hidden", label: t("view.pane.hidden") },
  ]);
</script>

<Row label={t("view.densityLabel")} hint={t("view.densityHint")}>
  <Segmented options={densities} name="density" label={t("view.densityAria")} value={view.density} onchange={(d) => view.setDensity(d)} />
</Row>
<Row label={t("view.paneLabel")} hint={t("view.paneHint")}>
  <Segmented options={panes} name="pane" label={t("view.paneLabel")} value={view.pane} onchange={(p) => view.setPane(p)} />
</Row>
