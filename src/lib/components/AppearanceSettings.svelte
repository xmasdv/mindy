<script lang="ts">
  import { tr } from "#lib/locale.svelte";
  import { theme, type ThemePref } from "#lib/theme.svelte";
  import Card from "./settings/Card.svelte";
  import Row from "./settings/Row.svelte";
  import Segmented from "./settings/Segmented.svelte";
  import ViewSettings from "./ViewSettings.svelte";

  const themes = $derived<{ value: ThemePref; label: string }[]>([
    { value: "system", label: tr("System", "Sistema") },
    { value: "light", label: tr("Light", "Claro") },
    { value: "dark", label: tr("Dark", "Oscuro") },
  ]);
</script>

<Card>
  <Row label={tr("Theme", "Tema")} hint={tr("System follows Windows; light uses a warm canvas, dark uses navy.", "Sistema sigue a Windows; claro usa un fondo cálido, oscuro usa azul marino.")}>
    <Segmented options={themes} name="theme" label={tr("Theme", "Tema")} value={theme.pref} onchange={(t) => theme.set(t)} />
  </Row>
  <ViewSettings />
</Card>
