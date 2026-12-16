<script lang="ts">
  import { t } from "#lib/i18n";
  import { currentLocale } from "#lib/locale.svelte";
  import { userMessage } from "#lib/errors";
  import { PHONE_COUNTRIES } from "#lib/contacts/phone";
  import { contacts } from "#lib/stores/contacts.svelte";
  import { toasts } from "#lib/toast.svelte";
  import Card from "./settings/Card.svelte";
  import Row from "./settings/Row.svelte";
  import ThemedSelect from "./ThemedSelect.svelte";

  // The default country for phone numbers without a country code (used by the call and WhatsApp links).
  // It lives here, with the other writing settings, and not in the contacts window.
  const names = $derived(new Intl.DisplayNames([currentLocale()], { type: "region" }));
  const options = $derived(
    Object.keys(PHONE_COUNTRIES)
      .map((code) => ({ value: code, label: names.of(code) ?? code }))
      .sort((a, b) => a.label.localeCompare(b.label, currentLocale())),
  );

  async function setCountry(code: string) {
    try {
      await contacts.setSettings({ ...contacts.settings, defaultCountry: code });
    } catch (e) {
      toasts.error(t("contacts.settingsFailed", { reason: userMessage(e) }));
    }
  }
</script>

<Card title={t("contacts.country.section")}>
  <Row label={t("contacts.country.label")} hint={t("contacts.country.hint")}>
    <ThemedSelect variant="field" label={t("contacts.country.label")} value={contacts.settings.defaultCountry} {options} onchange={(v) => void setCountry(v)} />
  </Row>
</Card>
