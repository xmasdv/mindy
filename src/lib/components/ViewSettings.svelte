<script lang="ts">
  import { tr } from "#lib/locale.svelte";
  import { view, type Density, type PanePosition } from "#lib/view.svelte";
  import Row from "./settings/Row.svelte";
  import Segmented from "./settings/Segmented.svelte";

  const densities = $derived<{ value: Density; label: string }[]>([
    { value: "comfortable", label: tr("Comfortable", "Cómoda") },
    { value: "compact", label: tr("Compact", "Compacta") },
  ]);
  const panes = $derived<{ value: PanePosition; label: string }[]>([
    { value: "right", label: tr("Right", "Derecha") },
    { value: "bottom", label: tr("Bottom", "Abajo") },
    { value: "hidden", label: tr("Hidden", "Oculto") },
  ]);
</script>

<Row label={tr("Message list density", "Densidad de la lista")} hint={tr("Comfortable shows avatar and preview; compact uses one line per message.", "Cómoda muestra avatar y vista previa; compacta usa una línea por mensaje.")}>
  <Segmented options={densities} name="density" label={tr("Density", "Densidad")} value={view.density} onchange={(d) => view.setDensity(d)} />
</Row>
<Row label={tr("Reading pane", "Panel de lectura")} hint={tr("Where the message opens relative to the list.", "Dónde se abre el mensaje respecto a la lista.")}>
  <Segmented options={panes} name="pane" label={tr("Reading pane", "Panel de lectura")} value={view.pane} onchange={(p) => view.setPane(p)} />
</Row>
