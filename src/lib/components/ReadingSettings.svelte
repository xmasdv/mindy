<script lang="ts">
  import { mail } from "#lib/store.svelte";
  import { tr } from "#lib/locale.svelte";
  import { MAX_READ_SECONDS, MIN_READ_SECONDS, type ReadMode } from "#lib/list-actions";

  const MODES: { value: ReadMode; label: string; es: string }[] = [
    { value: "open", label: "When opened", es: "Al abrir" },
    { value: "delay", label: "After a delay", es: "Después de unos segundos" },
    { value: "manual", label: "Manually", es: "Manualmente" },
  ];
</script>

<section aria-labelledby="reading-heading">
  <h3 id="reading-heading">{tr("Reading", "Lectura")}</h3>
  <div class="modes" role="radiogroup" aria-label={tr("Mark as read", "Marcar como leído")}>
    {#each MODES as m (m.value)}
      <label class="mode">
        <input type="radio" name="read-mode" value={m.value} checked={mail.reading.mode === m.value} onchange={() => mail.setReading({ mode: m.value })} />
        <span>{tr(m.label, m.es)}</span>
      </label>
    {/each}
  </div>
  <label class="seconds">
    <span>{tr("Seconds before marking as read", "Segundos antes de marcar como leído")}</span>
    <input
      class="input"
      type="number"
      min={MIN_READ_SECONDS}
      max={MAX_READ_SECONDS}
      step="1"
      disabled={mail.reading.mode !== "delay"}
      value={mail.reading.seconds}
      onchange={(event) => mail.setReading({ seconds: event.currentTarget.valueAsNumber })}
    />
  </label>
  <p class="hint">
    {mail.reading.mode === "manual"
      ? tr("Messages stay unread until you mark them as read.", "Los mensajes siguen sin leer hasta que los marques como leídos.")
      : mail.reading.mode === "delay"
        ? tr("A message is marked as read once it has stayed open for this long. Opening another message cancels it.", "Un mensaje se marca como leído cuando permanece abierto ese tiempo. Abrir otro mensaje lo cancela.")
        : tr("A message is marked as read as soon as you open it.", "Un mensaje se marca como leído apenas lo abres.")}
  </p>
</section>

<style>
  h3 {
    margin: var(--space-4) 0 var(--space-2);
    font-size: var(--text-md);
    font-weight: 600;
  }
  .modes {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-4);
  }
  .mode,
  .seconds {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .seconds {
    margin-top: var(--space-2);
  }
  .seconds .input {
    width: 72px;
  }
  .hint {
    margin: var(--space-2) 0 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
</style>
