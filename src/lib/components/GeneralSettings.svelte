<script lang="ts">
  import { onMount } from "svelte";
  import ThemedSelect from "./ThemedSelect.svelte";
  import { api } from "#lib/api";
  import { applyGeneralSetting } from "#lib/app-shell";
  import { tr } from "#lib/locale.svelte";
  import { toasts } from "#lib/toast.svelte";
  import { keyboard } from "#lib/keyboard.svelte";
  import { parsePreset } from "#lib/shortcuts";
  import type { GeneralSettings } from "#lib/types";
  import Card from "./settings/Card.svelte";
  import Row from "./settings/Row.svelte";
  import Switch from "./settings/Switch.svelte";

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
  <Row label={tr("Keyboard", "Teclado")} hint={tr("Shortcut style: Mindy, Outlook or Gmail. Single-key shortcuts never fire while you type. Press ? to see the active list.", "Estilo de atajos: Mindy, Outlook o Gmail. Los atajos de una sola tecla nunca se activan mientras escribes. Presiona ? para ver la lista activa.")}>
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
</Card>
