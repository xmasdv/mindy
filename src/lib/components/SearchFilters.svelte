<script lang="ts">
  import { tr } from "#lib/locale.svelte";
  import ThemedSelect from "./ThemedSelect.svelte";
  import type { DatePreset, SearchOptions } from "#lib/search-all";
  import type { SearchScope } from "#lib/types";

  let { options = $bindable(), onsearch, onreset, onscope, onclose }: {
    onclose: () => void;
    options: SearchOptions;
    onsearch: () => void;
    onreset: () => void;
    onscope: (scope: SearchScope) => void;
  } = $props();

  const DATES: { value: DatePreset; en: string; es: string }[] = [
    { value: "any", en: "Any time", es: "Cualquier fecha" },
    { value: "7d", en: "Last 7 days", es: "Últimos 7 días" },
    { value: "30d", en: "Last 30 days", es: "Últimos 30 días" },
    { value: "year", en: "This year", es: "Este año" },
    { value: "custom", en: "Since a date…", es: "Desde una fecha…" },
  ];

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onclose();
    } else if (event.key === "Enter" && (event.target as HTMLElement).tagName === "INPUT" && (event.target as HTMLInputElement).type !== "checkbox") {
      event.preventDefault();
      onsearch();
    }
  }
</script>

      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -- the dialog container only closes on Escape; every control inside is a real input or button -->
      <div id="search-filters" class="filters" role="dialog" aria-label={tr("Search filters", "Filtros de búsqueda")} tabindex="-1" {onkeydown}>
        <label class="field">
          <span>{tr("Search in", "Buscar en")}</span>
          <ThemedSelect
            variant="field"
            label={tr("Search in", "Buscar en")}
            value={options.scope}
            options={[
              { value: "inboxes", label: tr("Inboxes", "Bandejas de entrada") },
              { value: "all", label: tr("All folders", "Todas las carpetas") },
            ]}
            onchange={(v) => onscope(v as SearchScope)}
          />
        </label>
        {#if options.scope === "all"}
          <p class="note">{tr("Trash, Junk and “All Mail” folders are skipped. Searching every folder can take longer.", "Se omiten las carpetas Papelera, Correo no deseado y “Todos los mensajes”. Buscar en todas las carpetas puede tardar más.")}</p>
        {/if}
        <label class="field">
          <span>{tr("From", "De")}</span>
          <input class="input" type="text" placeholder={tr("Sender contains…", "El remitente contiene…")} spellcheck="false" bind:value={options.from} />
        </label>
        <label class="field">
          <span>{tr("Date", "Fecha")}</span>
          <ThemedSelect
            variant="field"
            label={tr("Date", "Fecha")}
            value={options.date}
            options={DATES.map((d) => ({ value: d.value, label: tr(d.en, d.es) }))}
            onchange={(v) => (options.date = v as DatePreset)}
          />
        </label>
        {#if options.date === "custom"}
          <label class="field">
            <span>{tr("Since", "Desde")}</span>
            <input class="input" type="date" bind:value={options.customSince} />
          </label>
        {/if}
        <label class="check"><input type="checkbox" bind:checked={options.hasAttachments} /> {tr("With attachments", "Con adjuntos")}</label>
        {#if options.hasAttachments}
          <p class="note">{tr("Approximate: matches messages whose type is multipart/mixed, which usually (not always) means they carry files.", "Aproximado: coincide con mensajes de tipo multipart/mixed, que normalmente (no siempre) llevan archivos.")}</p>
        {/if}
        <label class="check"><input type="checkbox" bind:checked={options.unread} /> {tr("Unread", "No leídos")}</label>
        <div class="actions">
          <button class="btn quiet" type="button" onclick={onreset}>{tr("Reset", "Restablecer")}</button>
          <button class="btn" type="button" onclick={onsearch}>{tr("Search", "Buscar")}</button>
        </div>
      </div>

<style>
  .filters {
    position: absolute;
    z-index: 20;
    top: 34px;
    left: var(--space-3);
    right: var(--space-3);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3);
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    background: var(--surface-base);
    box-shadow: var(--overlay-shadow);
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .check {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--text-sm);
  }
  .note {
    margin: 0;
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
  }
</style>
