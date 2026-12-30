<script lang="ts">
  import { mail } from "#lib/store.svelte";
  import { t, type MessageKey } from "#lib/i18n";
  import { MAX_READ_SECONDS, MIN_READ_SECONDS, type ReadMode } from "#lib/list-actions";
  import { view, type PanePosition } from "#lib/view.svelte";
  import Card from "./settings/Card.svelte";
  import Row from "./settings/Row.svelte";
  import Segmented from "./settings/Segmented.svelte";
  import Switch from "./settings/Switch.svelte";

  const MODES: { value: ReadMode; labelKey: MessageKey }[] = [
    { value: "open", labelKey: "reading.mode.open" },
    { value: "delay", labelKey: "reading.mode.delay" },
    { value: "manual", labelKey: "reading.mode.manual" },
  ];
  const options = $derived(MODES.map((m) => ({ value: m.value, label: t(m.labelKey) })));
  const panes = $derived<{ value: PanePosition; label: string }[]>([
    { value: "right", label: t("view.pane.right") },
    { value: "bottom", label: t("view.pane.bottom") },
    { value: "hidden", label: t("view.pane.hidden") },
  ]);
</script>

<Card>
  <Row label={t("view.paneLabel")}>
    <Segmented options={panes} name="pane" label={t("view.paneLabel")} value={view.pane} onchange={(p) => view.setPane(p)} />
  </Row>
  <Row
    label={t("common.markAsRead")}
    hint={mail.prefs.reading.mode === "manual"
      ? t("reading.hint.manual")
      : mail.prefs.reading.mode === "delay"
        ? t("reading.hint.delay")
        : t("reading.hint.open")}
  >
    <Segmented {options} name="read-mode" label={t("common.markAsRead")} value={mail.prefs.reading.mode} onchange={(mode) => mail.setReading({ mode })} />
  </Row>
  <!-- The delay belongs to "After a delay" only: it appears with it instead of sitting disabled. -->
  {#if mail.prefs.reading.mode === "delay"}
    <Row interactive label={t("reading.delayLabel")} hint={t("reading.delayHint", { min: MIN_READ_SECONDS, max: MAX_READ_SECONDS })}>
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
  <Row interactive label={t("conversation.settingLabel")} hint={t("conversation.settingHint")}>
    <Switch checked={mail.prefs.conversations} onchange={(v) => void mail.setConversations(v)} />
  </Row>
</Card>

<style>
  .secs {
    width: 72px;
  }
</style>
