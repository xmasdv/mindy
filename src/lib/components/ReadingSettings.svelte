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
    hint={mail.reading.mode === "manual"
      ? tr("Messages stay unread until you mark them as read.", "Los mensajes siguen sin leer hasta que los marques como leídos.")
      : mail.reading.mode === "delay"
        ? tr("A message is marked as read once it has stayed open for this long. Opening another message cancels it.", "Un mensaje se marca como leído cuando permanece abierto ese tiempo. Abrir otro mensaje lo cancela.")
        : tr("A message is marked as read as soon as you open it.", "Un mensaje se marca como leído apenas lo abres.")}
  >
    <Segmented {options} name="read-mode" label={tr("Mark as read", "Marcar como leído")} value={mail.reading.mode} onchange={(mode) => mail.setReading({ mode })} />
  </Row>
  <Row interactive label={tr("Seconds before marking as read", "Segundos antes de marcar como leído")} hint={tr("Only used with a delay.", "Solo se usa con retraso.")}>
    <input
      class="input secs"
      type="number"
      min={MIN_READ_SECONDS}
      max={MAX_READ_SECONDS}
      step="1"
      disabled={mail.reading.mode !== "delay"}
      value={mail.reading.seconds}
      onchange={(event) => mail.setReading({ seconds: event.currentTarget.valueAsNumber })}
    />
  </Row>
  <Row label={tr("Remote images", "Imágenes remotas")} hint={tr("Always blocked unless the sender is trusted. Manage trusted senders in Privacy and security.", "Siempre bloqueadas salvo que el remitente sea de confianza. Administra los remitentes de confianza en Privacidad y seguridad.")}>
    <span class="status">{tr("Blocked by default", "Bloqueadas por defecto")}</span>
  </Row>
</Card>

<style>
  .secs {
    width: 72px;
  }
  .status {
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
</style>
