<script lang="ts">
  import { onMount } from "svelte";
  import ThemedSelect from "./ThemedSelect.svelte";
  import { api } from "#lib/api";
  import { applyGeneralSetting } from "#lib/app-shell";
  import { t } from "#lib/i18n";
  import { currentLocale, setLocale } from "#lib/locale.svelte";
  import { mail } from "#lib/store.svelte";
  import { toasts } from "#lib/toast.svelte";
  import { keyboard } from "#lib/keyboard.svelte";
  import { parsePreset } from "#lib/shortcuts";
  import type { GeneralSettings } from "#lib/types";
  import Card from "./settings/Card.svelte";
  import Row from "./settings/Row.svelte";
  import Switch from "./settings/Switch.svelte";

  const LOCALE_OPTIONS = [
    { value: "es-419", label: "Español (Latinoamérica)" },
    { value: "en", label: "English" },
  ];

  let settings = $state<GeneralSettings | null>(null);
  let busy = $state(false);

  onMount(async () => {
    try {
      settings = await api.getGeneralSettings();
    } catch {
      settings = { keepInTray: true, autostart: false, conversations: false };
    }
  });

  async function change(key: keyof GeneralSettings, value: boolean, save: (value: boolean) => Promise<unknown>) {
    if (!settings || busy) return;
    busy = true;
    const result = await applyGeneralSetting($state.snapshot(settings), key, value, save);
    settings = result.settings;
    busy = false;
    if (result.error) {
      toasts.error(t("settings.changeFailed", { reason: result.error }));
    }
  }
</script>

{#snippet keyboardHint()}
  {t("general.keyboardHintBefore")}
  <kbd>?</kbd> {t("general.keyboardHintAfter")}
{/snippet}

<Card>
  <Row interactive label={t("general.autostart")} hint={t("general.autostartHint")}>
    <Switch checked={settings?.autostart ?? false} disabled={!settings || busy} onchange={(v) => change("autostart", v, api.setAutostart)} />
  </Row>
  <Row interactive label={t("general.keepInTray")} hint={t("general.keepInTrayHint")}>
    <Switch checked={settings?.keepInTray ?? true} disabled={!settings || busy} onchange={(v) => change("keepInTray", v, api.setKeepInTray)} />
  </Row>
  <Row interactive label={t("general.taskbarBadge")} hint={t("general.taskbarBadgeHint")}>
    <Switch checked={mail.prefs.taskbarBadge} onchange={(v) => mail.setTaskbarBadge(v)} />
  </Row>
  <Row label={t("general.keyboard")} hint={keyboardHint}>
    <ThemedSelect
      variant="field"
      label={t("reader.shortcutsLabel")}
      value={keyboard.preset}
      options={[
        { value: "mindy", label: "Mindy" },
        { value: "outlook", label: "Outlook" },
        { value: "gmail", label: "Gmail" },
      ]}
      onchange={(v) => keyboard.set(parsePreset(v))}
    />
  </Row>
  <Row label={t("welcome.language")} hint={t("general.languageHint")}>
    <ThemedSelect variant="field" label={t("welcome.language")} value={currentLocale()} options={LOCALE_OPTIONS} onchange={(v) => setLocale(v as "en" | "es-419")} />
  </Row>
</Card>

<style>
</style>
