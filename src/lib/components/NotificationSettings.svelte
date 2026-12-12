<script lang="ts">
  import { api } from "#lib/api";
  import { userMessage } from "#lib/errors";
  import { tr } from "#lib/locale.svelte";
  import ThemedSelect from "./ThemedSelect.svelte";
  import { CHECK_OPTIONS, checkValue, parseCheckValue } from "#lib/check-interval";
  import { mail } from "#lib/store.svelte";
  import { toasts } from "#lib/toast.svelte";
  import Card from "./settings/Card.svelte";
  import Row from "./settings/Row.svelte";
  import Switch from "./settings/Switch.svelte";

  async function testNotification() {
    try {
      // The native Windows toast is the only feedback; the app shows errors only.
      await api.sendTestNotification();
    } catch (e) {
      toasts.error(tr(`Could not show the test notification: ${userMessage(e)}`, `No se pudo mostrar la notificación de prueba: ${userMessage(e)}`));
    }
  }
</script>

<Card>
  <Row interactive label={tr("Desktop notifications", "Notificaciones de escritorio")} hint={tr("Show an alert when new mail arrives. Same switch as in the sidebar.", "Muestra un aviso cuando llega correo nuevo. Es el mismo interruptor de la barra lateral.")}>
    <Switch checked={mail.prefs.notificationsEnabled} onchange={(v) => mail.setNotifications(v)} />
  </Row>
  <Row interactive label={tr("Play sound", "Reproducir sonido")} hint={tr("Play the default Windows notification sound with each alert. Off shows a silent alert.", "Reproduce el sonido de notificación predeterminado de Windows con cada aviso. Desactivado, el aviso es silencioso.")}>
    <Switch checked={mail.prefs.notificationSound} onchange={(v) => mail.setNotificationSound(v)} />
  </Row>
  <Row label={tr("Test notification", "Notificación de prueba")} hint={tr("Shows a native Windows test alert to check that notifications work.", "Muestra un aviso de prueba de Windows para comprobar que las notificaciones funcionan.")}>
    <button class="btn" type="button" onclick={testNotification}>{tr("Send test notification", "Enviar notificación de prueba")}</button>
  </Row>
</Card>

{#if mail.accounts.items.length}
  <Card title={tr("Check for new mail", "Buscar correo nuevo")}>
    {#each mail.accounts.items as account (account.id)}
      <Row label={account.displayName || account.email} hint={account.displayName ? account.email : undefined}>
        <ThemedSelect
          variant="field"
          label={tr(`Check for new mail: ${account.email}`, `Buscar correo nuevo: ${account.email}`)}
          value={checkValue(account.checkMinutes)}
          options={CHECK_OPTIONS.map((o) => ({ value: o.value, label: tr(o.en, o.es) }))}
          onchange={(v) => mail.setCheckInterval(account.id, parseCheckValue(v))}
        />
      </Row>
    {/each}
  </Card>
{/if}
