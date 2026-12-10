<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorMessage } from "#lib/api";
  import { applyGeneralSetting } from "#lib/app-shell";
  import { tr } from "#lib/locale.svelte";
  import { toasts } from "#lib/toast.svelte";
  import type { GeneralSettings } from "#lib/types";

  let settings = $state<GeneralSettings | null>(null);
  let busy = $state(false);

  onMount(async () => {
    try {
      settings = await api.getGeneralSettings();
    } catch {
      settings = { keepInTray: true, autostart: false };
    }
  });

  async function testNotification() {
    try {
      await api.sendTestNotification();
      toasts.info(tr("Test notification sent. If you did not see it, check Windows notification settings.", "Notificación de prueba enviada. Si no la viste, revisa la configuración de notificaciones de Windows."));
    } catch (e) {
      toasts.error(tr(`Could not show the test notification: ${errorMessage(e)}`, `No se pudo mostrar la notificación de prueba: ${errorMessage(e)}`));
    }
  }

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

<section aria-labelledby="general-heading">
  <h3 id="general-heading">{tr("General", "General")}</h3>
  <div class="rows">
    <label class="row">
      <span class="text">
        <span class="name">{tr("Keep Mindy in the tray when closed", "Mantener Mindy en la bandeja al cerrar")}</span>
        <span class="hint">{tr("Closing the window keeps Mindy running in the notification area so you still get new-mail alerts. Use Quit in the tray menu to exit.", "Al cerrar la ventana, Mindy sigue ejecutándose en el área de notificaciones para que sigas recibiendo avisos de correo nuevo. Usa Salir en el menú de la bandeja para cerrarlo.")}</span>
      </span>
      <input
        class="switch"
        type="checkbox"
        role="switch"
        disabled={!settings || busy}
        checked={settings?.keepInTray ?? true}
        onchange={(event) => change("keepInTray", event.currentTarget.checked, api.setKeepInTray)}
      />
    </label>
    <label class="row">
      <span class="text">
        <span class="name">{tr("Start with Windows", "Iniciar con Windows")}</span>
        <span class="hint">{tr("Mindy starts minimized in the tray when you sign in to Windows.", "Mindy se inicia minimizado en la bandeja cuando inicias sesión en Windows.")}</span>
      </span>
      <input
        class="switch"
        type="checkbox"
        role="switch"
        disabled={!settings || busy}
        checked={settings?.autostart ?? false}
        onchange={(event) => change("autostart", event.currentTarget.checked, api.setAutostart)}
      />
    </label>
    <div class="row">
      <span class="text">
        <span class="name">{tr("Notifications", "Notificaciones")}</span>
        <span class="hint">{tr("Shows a test toast to check that Windows notifications work.", "Muestra una notificación de prueba para comprobar que las de Windows funcionan.")}</span>
      </span>
      <button type="button" onclick={testNotification}>{tr("Send test notification", "Enviar notificación de prueba")}</button>
    </div>
  </div>
</section>

<style>
  h3 {
    margin: var(--space-4) 0 var(--space-2);
    font-size: var(--text-md);
    font-weight: 600;
  }
  .rows {
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-3);
    cursor: pointer;
  }
  .row + .row {
    border-top: 1px solid var(--border-subtle);
  }
  .text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .name {
    font-weight: 600;
  }
  .hint {
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .switch {
    appearance: none;
    position: relative;
    flex: none;
    width: 34px;
    height: 20px;
    margin: 0;
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    background: var(--surface-base);
    cursor: pointer;
    transition: background-color var(--dur-fast) var(--ease), border-color var(--dur-fast) var(--ease);
  }
  .switch::after {
    content: "";
    position: absolute;
    top: 2px;
    left: 2px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--border-strong);
    transition: transform var(--dur-fast) var(--ease), background-color var(--dur-fast) var(--ease);
  }
  .switch:checked {
    border-color: var(--selection-edge);
    background: var(--selection-edge);
  }
  .switch:checked::after {
    transform: translateX(14px);
    background: var(--surface-base);
  }
  .switch:focus-visible {
    outline: 2px solid var(--border-focus);
    outline-offset: 2px;
  }
  .switch:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
