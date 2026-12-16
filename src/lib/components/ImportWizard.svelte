<script lang="ts">
  import { api } from "#lib/api";
  import { scrollEdge } from "#lib/actions/scroll-edge";
  import { notifyContactsChanged } from "#lib/contacts/window-bridge";
  import { t } from "#lib/i18n";
  import { userMessage } from "#lib/errors";
  import {
    DUPLICATE_ACTIONS,
    actionFor,
    chipCounts,
    decisionsFor,
    filterRows,
    placeKey,
    problemKey,
    statusKey,
    willWriteTotal,
    type ImportFilter,
  } from "#lib/contacts/import";
  import { contacts } from "#lib/stores/contacts.svelte";
  import { isTabStop, onRadioKey } from "#lib/contacts/radio";
  import type { DuplicateAction, ImportFormat, ImportPreview, ImportSummary, PreviewRow } from "#lib/ipc-types.generated";
  import Avatar from "./Avatar.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    /** Ends the wizard and returns to the contacts list. */
    onclose: () => void;
  }

  let { onclose }: Props = $props();

  type Step = "source" | "preview" | "summary";

  const FILTERS: readonly ImportFilter[] = ["all", "new", "duplicate", "problem"];
  const FILTER_KEYS = {
    all: "contacts.import.filter.all",
    new: "contacts.import.filter.new",
    duplicate: "contacts.import.filter.duplicate",
    problem: "contacts.import.filter.problem",
  } as const;
  const CHOICE_KEYS = {
    merge: "contacts.import.choice.merge",
    skip: "contacts.import.choice.skip",
    keep_both: "contacts.import.choice.keepBoth",
  } as const;

  let step = $state<Step>("source");
  let preview = $state<ImportPreview | null>(null);
  let format = $state<ImportFormat>("google");
  let summary = $state<ImportSummary | null>(null);
  let filter = $state<ImportFilter>("all");
  let defaultAction = $state<DuplicateAction>("merge");
  let overrides = $state<Record<number, DuplicateAction>>({});
  let busy = $state<"choose" | "commit" | null>(null);
  let failure = $state<string | null>(null);

  const chips = $derived(preview ? chipCounts(preview) : null);
  const shown = $derived(preview ? filterRows(preview.rows, filter) : []);
  const willWrite = $derived(preview ? willWriteTotal(preview, preview.rows, defaultAction, overrides) : 0);

  /** Opens the file dialog in the backend. Cancelling the dialog keeps the source step. */
  async function chooseFile() {
    busy = "choose";
    failure = null;
    try {
      const picked = await api.startImport();
      if (picked) {
        preview = picked;
        format = picked.format;
        summary = null;
        filter = "all";
        defaultAction = "merge";
        overrides = {};
        step = "preview";
      }
    } catch (e) {
      failure = t("contacts.import.chooseFailed", { reason: userMessage(e) });
    } finally {
      busy = null;
    }
  }

  /** Writes the import in one step. The session stays open if the write fails, so the user can try again. */
  async function commit() {
    if (!preview) return;
    busy = "commit";
    failure = null;
    try {
      summary = await api.commitImport(preview.importId, defaultAction, decisionsFor(overrides));
      preview = null;
      step = "summary";
      void contacts.load();
      notifyContactsChanged();
    } catch (e) {
      failure = t("contacts.import.failed", { reason: userMessage(e) });
    } finally {
      busy = null;
    }
  }

  /** Drops the open preview (if any) without writing anything. */
  async function discard() {
    const id = preview?.importId;
    preview = null;
    if (id) await api.cancelImport(id).catch(() => {});
  }

  async function back() {
    await discard();
    failure = null;
    step = "source";
  }

  async function cancel() {
    await discard();
    onclose();
  }

  function again() {
    summary = null;
    failure = null;
    step = "source";
  }

  function setChoice(index: number, action: DuplicateAction) {
    overrides = { ...overrides, [index]: action };
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && busy === null) {
      event.preventDefault();
      void cancel();
    }
  }

  function initials(row: PreviewRow): string {
    return row.name.trim() ? row.name : (row.email ?? "?");
  }
</script>

<svelte:window onkeydown={onkeydown} />

<section class={["wizard", step === "source" && "narrow"]} aria-label={t("contacts.import.wizard")} aria-busy={busy !== null}>
  <header class="head">
    <h2 class="title">{t("contacts.import.title")}</h2>
    <button class="icon-btn" type="button" aria-label={t("contacts.import.close")} title={t("contacts.import.close")} onclick={cancel}>
      <Icon name="x" size={16} />
    </button>
  </header>

  {#if failure}
    <p class="alert" role="alert">{failure}</p>
  {/if}

  {#if step === "source"}
    <div class="body intro-body">
      <p class="reassure"><Icon name="lock" size={14} /> {t("contacts.import.reassure")}</p>
      <div class="providers">
        <section class="provider" aria-labelledby="import-google">
          <h3 id="import-google"><Icon name="users" size={16} /> {t("contacts.import.source.google")}</h3>
          <ol class="steps">
            <li>{t("contacts.import.google.step1")}</li>
            <li>{t("contacts.import.google.step2")}</li>
            <li>{t("contacts.import.google.step3")}</li>
          </ol>
        </section>
        <section class="provider" aria-labelledby="import-outlook">
          <h3 id="import-outlook"><Icon name="mail" size={16} /> {t("contacts.import.source.outlook")}</h3>
          <ol class="steps">
            <li>{t("contacts.import.outlook.step1")}</li>
            <li>{t("contacts.import.outlook.step2")}</li>
            <li>{t("contacts.import.outlook.step3")}</li>
          </ol>
        </section>
      </div>
      <div class="dropzone">
        <span class="drop-icon" aria-hidden="true"><Icon name="upload" size={26} /></span>
        <p class="drop-title">{t("contacts.import.dropTitle")}</p>
        <button class="btn primary" type="button" disabled={busy !== null} onclick={chooseFile}>
          {busy === "choose" ? t("contacts.import.choosing") : t("contacts.import.chooseFile")}
        </button>
      </div>
      <p class="fine">{t("contacts.import.limits")}</p>
    </div>
    <footer class="foot">
      <button class="btn" type="button" onclick={cancel}>{t("contacts.import.cancel")}</button>
    </footer>
  {:else if step === "preview" && preview && chips}
    <div class="body">
      <p class="counts" aria-live="polite">{t("contacts.import.counts", { new: chips.new, duplicates: chips.duplicate, problems: chips.problem })}</p>
      <p class="intro">{t("contacts.import.previewIntro")}</p>
      <div class="controls">
        <div class="chips" role="group" aria-label={t("contacts.import.filter.label")}>
          {#each FILTERS as key (key)}
            <button class="chip" type="button" aria-pressed={filter === key} onclick={() => (filter = key)}>
              {t(FILTER_KEYS[key])} <span class="n">{chips[key]}</span>
            </button>
          {/each}
        </div>
        <div class="default">
          <span class="label" id="import-default-label">{t("contacts.import.duplicates.label")}</span>
          <div class="choices" role="radiogroup" aria-labelledby="import-default-label">
            {#each DUPLICATE_ACTIONS as action, i (action)}
              <button
                class="choice"
                type="button"
                role="radio"
                aria-checked={defaultAction === action}
                tabindex={isTabStop(action, defaultAction, DUPLICATE_ACTIONS, i) ? 0 : -1}
                onclick={() => (defaultAction = action)}
                onkeydown={(event) => onRadioKey(event, DUPLICATE_ACTIONS, defaultAction, (next) => (defaultAction = next))}>{t(CHOICE_KEYS[action])}</button>
            {/each}
          </div>
        </div>
      </div>

      <ul class="rows" aria-label={t("contacts.import.title")} use:scrollEdge>
        {#each shown as row (row.index)}
          {@const choice = actionFor(row, defaultAction, overrides)}
          <li class={["row", row.status === "dropped" && "dropped"]}>
            <Avatar name={initials(row)} email={row.email ?? ""} size={32} />
            <span class="who">
              <span class="name">{row.name.trim() ? row.name : t("contacts.card.unnamed")}</span>
              <span class="sub">{row.email ?? t(placeKey(format), { line: row.line })}</span>
              {#if row.matches}
                <span class="sub">{t("contacts.import.matches", { name: row.matches })}</span>
              {/if}
              {#if row.problem}
                <span class="problem">{t(problemKey(row.problem))}</span>
              {/if}
            </span>
            {#if row.status === "duplicate"}
              <span class="choices small" role="radiogroup" aria-label={t("contacts.import.rowChoice")}>
                {#each DUPLICATE_ACTIONS as action, i (action)}
                  <button
                    class="choice"
                    type="button"
                    role="radio"
                    aria-checked={choice === action}
                    tabindex={isTabStop(action, choice, DUPLICATE_ACTIONS, i) ? 0 : -1}
                    onclick={() => setChoice(row.index, action)}
                    onkeydown={(event) => onRadioKey(event, DUPLICATE_ACTIONS, choice, (next) => setChoice(row.index, next))}>{t(CHOICE_KEYS[action])}</button>
                {/each}
              </span>
            {:else}
              <span class={["status", row.status]}>{t(statusKey(row.status))}</span>
            {/if}
          </li>
        {/each}
      </ul>
      {#if preview.rowsTruncated}
        <p class="note">{t("contacts.import.truncated", { count: preview.rows.length })}</p>
      {/if}
    </div>
    <footer class="foot">
      <button class="btn" type="button" disabled={busy !== null} onclick={back}>{t("contacts.import.back")}</button>
      <button class="btn" type="button" disabled={busy !== null} onclick={cancel}>{t("contacts.import.cancel")}</button>
      {#if busy === "commit"}
        <span class="progress" role="progressbar" aria-label={t("contacts.import.progress")}></span>
      {/if}
      <button class="btn primary" type="button" disabled={busy !== null || willWrite === 0} aria-busy={busy === "commit"} onclick={commit}>
        {#if busy === "commit"}
          {t("contacts.import.committing")}
        {:else if willWrite === 0}
          {t("contacts.import.nothing")}
        {:else}
          {t("contacts.import.importCount", { count: willWrite })}
        {/if}
      </button>
    </footer>
  {:else if step === "summary" && summary}
    <div class="body summary">
      <h3 class="title">{t("contacts.import.summary.title")}</h3>
      <ul class="stats">
        <li class="stat ok"><span class="n">{summary.imported}</span><span class="l">{t("contacts.import.summary.imported")}</span></li>
        <li class="stat"><span class="n">{summary.merged}</span><span class="l">{t("contacts.import.summary.merged")}</span></li>
        <li class="stat"><span class="n">{summary.skipped}</span><span class="l">{t("contacts.import.summary.skipped")}</span></li>
        <li class={["stat", summary.failedCount > 0 && "warn"]}><span class="n">{summary.failedCount}</span><span class="l">{t("contacts.import.summary.failed")}</span></li>
      </ul>
      {#if summary.photosFailed > 0}
        <p class="note">{t("contacts.import.summary.photos", { count: summary.photosFailed })}</p>
      {/if}
      {#if summary.failed.length > 0}
        <h4>{t("contacts.import.summary.failedList")}</h4>
        <ul class="rows" use:scrollEdge>
          {#each summary.failed as failed, i (`${failed.line}:${i}`)}
            <li class="row dropped">
              <Avatar name="?" email="" size={32} />
              <span class="who">
                <span class="name">{t(placeKey(format), { line: failed.line })}</span>
                <span class="problem">{t(problemKey(failed.problem))}</span>
              </span>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
    <footer class="foot">
      <button class="btn" type="button" onclick={again}>{t("contacts.import.summary.again")}</button>
      <button class="btn primary" type="button" onclick={onclose}>{t("contacts.import.summary.view")}</button>
    </footer>
  {/if}
</section>

<style>
  .wizard {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
    min-width: 0;
    padding: var(--space-4);
    gap: var(--space-3);
    box-sizing: border-box;
    color: var(--text-primary);
  }
  /* The first step is a centred column, so its content does not stretch across a wide window. */
  .wizard.narrow { width: 100%; max-width: 640px; margin-inline: auto; }
  .head { display: flex; align-items: center; justify-content: space-between; }
  .title { margin: 0; font-size: var(--text-md); font-weight: 600; }
  .body { flex: 1; min-height: 0; display: flex; flex-direction: column; gap: var(--space-3); overflow: hidden; }
  .intro, .note, .counts { margin: 0; font-size: var(--text-sm); color: var(--text-secondary); }
  .counts { color: var(--text-primary); font-weight: 600; }
  .alert { margin: 0; padding: var(--space-2) var(--space-3); border-radius: 8px; background: var(--surface-raised); color: var(--text-primary); font-size: var(--text-sm); }

  /* Step 1: a reassurance line, two provider cards, and the drop-zone-style panel with the file button. */
  .intro-body { overflow: auto; justify-content: center; gap: var(--space-4); }
  .reassure { display: flex; align-items: center; justify-content: center; gap: var(--space-2); margin: 0; font-size: var(--text-md); color: var(--text-secondary); text-align: center; }
  .providers { display: grid; grid-template-columns: repeat(auto-fit, minmax(240px, 1fr)); gap: var(--space-3); }
  .provider { padding: var(--space-4); border: 1px solid var(--border-subtle); border-radius: 12px; background: var(--surface-raised); }
  .provider h3 { display: flex; align-items: center; gap: var(--space-2); margin: 0 0 var(--space-3); font-size: var(--text-md); font-weight: 600; color: var(--text-primary); }
  .steps { margin: 0; padding: 0; list-style: none; display: flex; flex-direction: column; gap: var(--space-3); counter-reset: step; }
  .steps li { counter-increment: step; display: flex; align-items: flex-start; gap: var(--space-3); font-size: var(--text-md); line-height: 1.4; color: var(--text-secondary); }
  .steps li::before { content: counter(step); flex: none; display: grid; place-items: center; width: 22px; height: 22px; border-radius: 50%; background: var(--surface-sunken); color: var(--text-primary); font-size: var(--text-sm); font-weight: 600; }
  .dropzone { display: flex; flex-direction: column; align-items: center; gap: var(--space-3); padding: var(--space-6) var(--space-4); border: 1.5px dashed var(--border-strong); border-radius: 14px; background: var(--surface-sunken); text-align: center; }
  .drop-icon { display: grid; place-items: center; width: 56px; height: 56px; border-radius: 50%; background: var(--surface-raised); color: var(--selection-edge); }
  .drop-title { margin: 0; font-size: var(--text-lg); font-weight: 600; color: var(--text-primary); }
  .fine { margin: 0; font-size: var(--text-sm); color: var(--text-secondary); text-align: center; }

  .controls { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-2); }
  .chips { display: flex; gap: var(--space-1); flex-wrap: wrap; }
  .chip { border: 1px solid var(--border-default); border-radius: 999px; padding: 3px 10px; background: transparent; color: var(--text-secondary); font: inherit; font-size: var(--text-sm); cursor: pointer; }
  .chip[aria-pressed="true"] { background: var(--selection-rest); border-color: var(--selection-edge); color: var(--text-primary); }
  .chip .n { font-variant-numeric: tabular-nums; margin-inline-start: 4px; font-weight: 600; }
  .default { display: flex; align-items: center; gap: var(--space-2); font-size: var(--text-sm); }
  .label { color: var(--text-secondary); }
  .choices { display: inline-flex; border: 1px solid var(--border-default); border-radius: 8px; overflow: hidden; }
  .choice { border: 0; background: transparent; padding: 4px 10px; font: inherit; font-size: var(--text-sm); color: var(--text-secondary); cursor: pointer; }
  .choice + .choice { border-inline-start: 1px solid var(--border-default); }
  .choice[aria-checked="true"] { background: var(--selection-rest); color: var(--text-primary); font-weight: 600; }
  /* The preview list and the summary's list of rows that were not imported share these row styles. */
  .rows { list-style: none; margin: 0; padding: 0; flex: 1; min-height: 0; overflow: auto; }
  .row { display: flex; align-items: center; gap: var(--space-3); padding: var(--space-2) var(--space-1); border-bottom: 1px solid var(--border-subtle); }
  .row.dropped { opacity: 0.7; }
  .who { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .name { font-weight: 600; font-size: var(--text-sm); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sub { font-size: var(--text-xs); color: var(--text-secondary); overflow-wrap: anywhere; }
  .problem { font-size: var(--text-xs); color: var(--text-primary); }
  .status { font-size: var(--text-xs); color: var(--text-secondary); white-space: nowrap; }
  .status.new { color: var(--text-primary); font-weight: 600; }
  .choices.small .choice { padding: 2px 8px; font-size: var(--text-xs); }
  .foot { display: flex; align-items: center; justify-content: flex-end; gap: var(--space-2); }
  .progress { flex: 1; height: 3px; border-radius: 2px; background: linear-gradient(90deg, transparent, var(--selection-edge), transparent); background-size: 200% 100%; animation: sweep 1.2s linear infinite; }
  @keyframes sweep { from { background-position: 200% 0; } to { background-position: -200% 0; } }

  /* The summary sits a little below the middle of the pane; its list takes only the room it needs. */
  .summary { justify-content: center; overflow: auto; }
  .summary .rows { flex: 0 1 auto; max-height: 50%; }
  .summary h4 { margin: var(--space-2) 0 0; font-size: var(--text-sm); font-weight: 600; }
  .summary .stats { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: repeat(auto-fit, minmax(140px, 1fr)); gap: var(--space-2); }
  .summary .stat { display: flex; flex-direction: column; gap: 2px; padding: var(--space-3); border: 1px solid var(--border-subtle); border-radius: 10px; background: var(--surface-raised); }
  .summary .stat .n { font-size: 24px; font-weight: 600; font-variant-numeric: tabular-nums; color: var(--text-primary); }
  .summary .stat .l { font-size: var(--text-sm); color: var(--text-secondary); }
  .summary .stat.ok .n { color: var(--selection-edge); }
</style>
