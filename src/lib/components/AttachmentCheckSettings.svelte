<script lang="ts">
  import { t } from "#lib/i18n";
  import { mail } from "#lib/store.svelte";
  import Row from "./settings/Row.svelte";
  import Switch from "./settings/Switch.svelte";
</script>

<Row interactive label={t("compose.attachmentCheck.settingLabel")} hint={t("compose.attachmentCheck.settingHint")}>
  <Switch
    checked={mail.prefs.forgottenAttachmentCheck}
    label={t("compose.attachmentCheck.settingLabel")}
    onchange={(on) => mail.setForgottenAttachmentCheck(on)}
  />
</Row>
