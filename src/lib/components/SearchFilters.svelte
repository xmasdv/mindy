<script lang="ts">
  import { t, type MessageKey } from "#lib/i18n";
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

  const DATES: { value: DatePreset; key: MessageKey }[] = [
    { value: "any", key: "searchFilters.date.any" },
    { value: "7d", key: "searchFilters.date.7d" },
    { value: "30d", key: "searchFilters.date.30d" },
    { value: "year", key: "searchFilters.date.year" },
    { value: "custom", key: "searchFilters.date.custom" },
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
      <div id="search-filters" class="filters" role="dialog" aria-label={t("searchFilters.title")} tabindex="-1" {onkeydown}>
        <label class="field">
          <span>{t("searchFilters.searchIn")}</span>
          <ThemedSelect
            variant="field"
            label={t("searchFilters.searchIn")}
            value={options.scope}
            options={[
              { value: "inboxes", label: t("searchFilters.scope.inboxes") },
              { value: "all", label: t("searchFilters.scope.all") },
            ]}
            onchange={(v) => onscope(v as SearchScope)}
          />
        </label>
        {#if options.scope === "all"}
          <p class="note">{t("searchFilters.scope.allNote")}</p>
        {/if}
        <label class="field">
          <span>{t("compose.forward.from")}</span>
          <input class="input" type="text" placeholder={t("searchFilters.fromPlaceholder")} spellcheck="false" bind:value={options.from} />
        </label>
        <label class="field">
          <span>{t("compose.forward.date")}</span>
          <ThemedSelect
            variant="field"
            label={t("compose.forward.date")}
            value={options.date}
            options={DATES.map((d) => ({ value: d.value, label: t(d.key) }))}
            onchange={(v) => (options.date = v as DatePreset)}
          />
        </label>
        {#if options.date === "custom"}
          <label class="field">
            <span>{t("searchFilters.since")}</span>
            <input class="input" type="date" bind:value={options.customSince} />
          </label>
        {/if}
        <label class="check"><input type="checkbox" bind:checked={options.hasAttachments} /> {t("common.withAttachments")}</label>
        {#if options.hasAttachments}
          <p class="note">{t("searchFilters.attachmentsNote")}</p>
        {/if}
        <label class="check"><input type="checkbox" bind:checked={options.unread} /> {t("unified.title.unseen")}</label>
        <div class="actions">
          <button class="btn quiet" type="button" onclick={onreset}>{t("searchFilters.reset")}</button>
          <button class="btn" type="button" onclick={onsearch}>{t("searchFilters.search")}</button>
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
