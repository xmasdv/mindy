<script lang="ts">
  import { onMount } from "svelte";
  import ThemedSelect from "./ThemedSelect.svelte";
  import { api } from "#lib/api";
  import { applyGeneralSetting } from "#lib/app-shell";
  import { tr, currentLocale, setLocale } from "#lib/locale.svelte";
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
      settings = { keepInTray: true, autostart: false };
    }
  });

  async function change(key: keyof GeneralSettings, value: boolean, save: (value: boolean) => Promise<unknown>) {
    if (!settings || busy) return;
    busy = true;
    const result = await applyGeneralSetting($state.snapshot(settings), key, value, save);
    settings = result.settings;
    busy = false;
    if (result.error) {
      toasts.error(tr(`Could not change this setting: ${result.error}`, `No se pudo cambiar esta opción: ${result.error}`));
    }
  }
</script>

<Card>
  <Row interactive label={tr("Start with Windows", "Iniciar con Windows")} hint={tr("Mindy starts minimized in the tray when you sign in to Windows.", "Mindy se inicia minimizado en la bandeja cuando inicias sesión en Windows.")}>
    <Switch checked={settings?.autostart ?? false} disabled={!settings || busy} onchange={(v) => change("autostart", v, api.setAutostart)} />
  </Row>
  <Row interactive label={tr("Keep Mindy in the tray when closed", "Mantener Mindy en la bandeja al cerrar")} hint={tr("Closing the window keeps Mindy running in the notification area so you still get new-mail alerts. Use Quit in the tray menu to exit.", "Al cerrar la ventana, Mindy sigue ejecutándose en el área de notificaciones para que sigas recibiendo avisos de correo nuevo. Usa Salir en el menú de la bandeja para cerrarlo.")}>
    <Switch checked={settings?.keepInTray ?? true} disabled={!settings || busy} onchange={(v) => change("keepInTray", v, api.setKeepInTray)} />
  </Row>
  <Row interactive label={tr("Show counter on the taskbar", "Mostrar contador en la barra de tareas")} hint={tr("Shows the total unread count as a badge on Mindy's taskbar icon.", "Muestra el total de no leídos como una insignia en el icono de Mindy en la barra de tareas.")}>
    <Switch checked={mail.taskbarBadge} onchange={(v) => mail.setTaskbarBadge(v)} />
  </Row>
  <Row label={tr("Keyboard", "Teclado")} hint={tr("Shortcut style: Mindy, Outlook or Gmail. Single-key shortcuts never fire while you type.", "Estilo de atajos: Mindy, Outlook o Gmail. Los atajos de una sola tecla nunca se activan mientras escribes.")}>
    <ThemedSelect
      variant="field"
      label={tr("Keyboard shortcuts", "Atajos de teclado")}
      value={keyboard.preset}
      options={[
        { value: "mindy", label: "Mindy" },
        { value: "outlook", label: "Outlook" },
        { value: "gmail", label: "Gmail" },
      ]}
      onchange={(v) => keyboard.set(parsePreset(v))}
    />
  </Row>
  <p class="keys-hint">{tr("Press", "Presiona")} <kbd>?</kbd> {tr("to see the active list.", "para ver la lista activa.")}</p>
  <Row label={tr("Language", "Idioma")} hint={tr("Applies immediately, including notification text.", "Se aplica de inmediato, incluido el texto de las notificaciones.")}>
    <ThemedSelect variant="field" label={tr("Language", "Idioma")} value={currentLocale()} options={LOCALE_OPTIONS} onchange={(v) => setLocale(v as "en" | "es-419")} />
  </Row>
</Card>

<style>
  .keys-hint {
    margin: 0;
    padding: 0 var(--space-4) var(--space-3);
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
</style>
