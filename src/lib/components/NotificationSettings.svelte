<script lang="ts">
  import { api, errorMessage } from "#lib/api";
  import { tr } from "#lib/locale.svelte";
  import { mail } from "#lib/store.svelte";
  import { toasts } from "#lib/toast.svelte";
  import Card from "./settings/Card.svelte";
  import Row from "./settings/Row.svelte";
  import Switch from "./settings/Switch.svelte";

  async function testNotification() {
    try {
      await api.sendTestNotification();
      toasts.info(tr("Test notification sent. If you did not see it, check Windows notification settings.", "Notificación de prueba enviada. Si no la viste, revisa la configuración de notificaciones de Windows."));
    } catch (e) {
      toasts.error(tr(`Could not show the test notification: ${errorMessage(e)}`, `No se pudo mostrar la notificación de prueba: ${errorMessage(e)}`));
    }
  }
</script>

<Card>
  <Row interactive label={tr("Desktop notifications", "Notificaciones de escritorio")} hint={tr("Show an alert when new mail arrives. Same switch as in the sidebar.", "Muestra un aviso cuando llega correo nuevo. Es el mismo interruptor de la barra lateral.")}>
    <Switch checked={mail.notificationsEnabled} onchange={(v) => mail.setNotifications(v)} />
  </Row>
  <Row label={tr("Test notification", "Notificación de prueba")} hint={tr("Shows a test toast to check that Windows notifications work.", "Muestra una notificación de prueba para comprobar que las de Windows funcionan.")}>
    <button class="btn" type="button" onclick={testNotification}>{tr("Send test notification", "Enviar notificación de prueba")}</button>
  </Row>
</Card>
