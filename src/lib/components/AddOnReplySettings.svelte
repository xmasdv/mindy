<script lang="ts">
  import { onMount } from "svelte";
  import { userMessage } from "#lib/errors";
  import { t } from "#lib/i18n";
  import { contacts } from "#lib/stores/contacts.svelte";
  import { toasts } from "#lib/toast.svelte";
  import Card from "./settings/Card.svelte";
  import Row from "./settings/Row.svelte";
  import Switch from "./settings/Switch.svelte";

  // Off by default. When on, a reply to people who are not in the book offers to add them (see after-send.ts).
  let busy = $state(false);

  onMount(() => {
    contacts.loadSettings().catch((e) => toasts.error(t("contacts.settingsFailed", { reason: userMessage(e) })));
  });

  async function setOn(on: boolean) {
    busy = true;
    try {
      await contacts.setSettings({ ...contacts.settings, addOnReply: on });
    } catch (e) {
      toasts.error(t("contacts.settingsFailed", { reason: userMessage(e) }));
    } finally {
      busy = false;
    }
  }
</script>

<Card title={t("contacts.addOnReply.section")}>
  <Row label={t("contacts.addOnReply.settingLabel")} hint={t("contacts.addOnReply.settingHint")}>
    <Switch checked={contacts.settings.addOnReply} disabled={busy} label={t("contacts.addOnReply.settingLabel")} onchange={(on) => void setOn(on)} />
  </Row>
</Card>
