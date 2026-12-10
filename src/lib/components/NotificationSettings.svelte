<script lang="ts">
  import { api, errorMessage } from "#lib/api";
  import { tr } from "#lib/locale.svelte";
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
      toasts.error(tr(`Could not show the test notification: ${errorMessage(e)}`, `No se pudo mostrar la notificación de prueba: ${errorMessage(e)}`));
    }
  }
</script>

<Card>
  <Row interactive label={tr("Desktop notifications", "Notificaciones de escritorio")} hint={tr("Show an alert when new mail arrives. Same switch as in the sidebar.", "Muestra un aviso cuando llega correo nuevo. Es el mismo interruptor de la barra lateral.")}>
    <Switch checked={mail.notificationsEnabled} onchange={(v) => mail.setNotifications(v)} />
  </Row>
  <Row interactive label={tr("Play sound", "Reproducir sonido")} hint={tr("Play the default Windows notification sound with each alert. Off shows a silent alert.", "Reproduce el sonido de notificación predeterminado de Windows con cada aviso. Desactivado, el aviso es silencioso.")}>
    <Switch checked={mail.notificationSound} onchange={(v) => mail.setNotificationSound(v)} />
  </Row>
  <Row label={tr("Test notification", "Notificación de prueba")} hint={tr("Shows a native Windows test alert to check that notifications work.", "Muestra un aviso de prueba de Windows para comprobar que las notificaciones funcionan.")}>
    <button class="btn" type="button" onclick={testNotification}>{tr("Send test notification", "Enviar notificación de prueba")}</button>
  </Row>
</Card>

{#if mail.accounts.length}
  <Card>
    {#each mail.accounts as account (account.id)}
      <Row label={tr("Check for new mail", "Buscar correo nuevo")} hint={account.email}>
        <select
          class="select"
          aria-label={tr(`Check for new mail: ${account.email}`, `Buscar correo nuevo: ${account.email}`)}
          value={checkValue(account.checkMinutes)}
          onchange={(e) => mail.setCheckInterval(account.id, parseCheckValue(e.currentTarget.value))}
        >
          {#each CHECK_OPTIONS as option (option.value)}
            <option value={option.value}>{tr(option.en, option.es)}</option>
          {/each}
        </select>
      </Row>
    {/each}
  </Card>
{/if}
