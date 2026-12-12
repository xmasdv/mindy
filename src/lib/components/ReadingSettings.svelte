<script lang="ts">
  import { mail } from "#lib/store.svelte";
  import { tr } from "#lib/locale.svelte";
  import { MAX_READ_SECONDS, MIN_READ_SECONDS, type ReadMode } from "#lib/list-actions";
  import Card from "./settings/Card.svelte";
  import Row from "./settings/Row.svelte";
  import Segmented from "./settings/Segmented.svelte";

  const MODES: { value: ReadMode; label: string; es: string }[] = [
    { value: "open", label: "When opened", es: "Al abrir" },
    { value: "delay", label: "After a delay", es: "Después de unos segundos" },
    { value: "manual", label: "Manually", es: "Manualmente" },
  ];
  const options = $derived(MODES.map((m) => ({ value: m.value, label: tr(m.label, m.es) })));
</script>

<Card>
  <Row
    label={tr("Mark as read", "Marcar como leído")}
    hint={mail.prefs.reading.mode === "manual"
      ? tr("Messages stay unread until you mark them as read.", "Los mensajes siguen sin leer hasta que los marques como leídos.")
      : mail.prefs.reading.mode === "delay"
        ? tr("A message is marked as read once it has stayed open for this long. Opening another message cancels it.", "Un mensaje se marca como leído cuando permanece abierto ese tiempo. Abrir otro mensaje lo cancela.")
        : tr("A message is marked as read as soon as you open it.", "Un mensaje se marca como leído apenas lo abres.")}
  >
    <Segmented {options} name="read-mode" label={tr("Mark as read", "Marcar como leído")} value={mail.prefs.reading.mode} onchange={(mode) => mail.setReading({ mode })} />
  </Row>
  <!-- The delay belongs to "After a delay" only: it appears with it instead of sitting disabled. -->
  {#if mail.prefs.reading.mode === "delay"}
    <Row interactive label={tr("Seconds before marking as read", "Segundos antes de marcar como leído")} hint={tr(`From ${MIN_READ_SECONDS} to ${MAX_READ_SECONDS} seconds.`, `De ${MIN_READ_SECONDS} a ${MAX_READ_SECONDS} segundos.`)}>
      <input
        class="input secs"
        type="number"
        min={MIN_READ_SECONDS}
        max={MAX_READ_SECONDS}
        step="1"
        value={mail.prefs.reading.seconds}
        onchange={(event) => mail.setReading({ seconds: event.currentTarget.valueAsNumber })}
      />
    </Row>
  {/if}
</Card>

<style>
  .secs {
    width: 72px;
  }
</style>
