<script lang="ts">
  import { api } from "#lib/api";
  import { userMessage } from "#lib/errors";
  import { t } from "#lib/i18n";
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
      toasts.error(t("notifications.testFailed", { reason: userMessage(e) }));
    }
  }
</script>

<Card>
  <Row interactive label={t("notifications.desktop")} hint={t("notifications.desktopHint")}>
    <Switch checked={mail.prefs.notificationsEnabled} onchange={(v) => mail.setNotifications(v)} />
  </Row>
  <Row interactive label={t("notifications.sound")} hint={t("notifications.soundHint")}>
    <Switch checked={mail.prefs.notificationSound} onchange={(v) => mail.setNotificationSound(v)} />
  </Row>
  <Row label={t("notifications.test")} hint={t("notifications.testHint")}>
    <button class="btn" type="button" onclick={testNotification}>{t("notifications.sendTest")}</button>
  </Row>
</Card>

{#if mail.accounts.items.length}
  <Card title={t("notifications.checkTitle")}>
    {#each mail.accounts.items as account (account.id)}
      <Row label={account.displayName || account.email} hint={account.displayName ? account.email : undefined}>
        <ThemedSelect
          variant="field"
          label={t("notifications.checkForAccount", { email: account.email })}
          value={checkValue(account.checkMinutes)}
          options={CHECK_OPTIONS.map((o) => ({ value: o.value, label: t(o.labelKey) }))}
          onchange={(v) => mail.setCheckInterval(account.id, parseCheckValue(v))}
        />
      </Row>
    {/each}
  </Card>
{/if}
