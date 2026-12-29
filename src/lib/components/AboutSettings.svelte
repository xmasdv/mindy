<script lang="ts">
  import { t } from "#lib/i18n";
  import { onMount } from "svelte";
  import { isTauri, openExternal } from "#lib/api";
  import { GUIDE_URL, ISSUES_URL, LICENSE_URL, REPO_URL, releaseNotesUrl, resolveVersion, supportInfo } from "#lib/about";
  import { toasts } from "#lib/toast.svelte";
  import Logo from "./Logo.svelte";
  import Card from "./settings/Card.svelte";
  import Row from "./settings/Row.svelte";

  let version = $state("…");

  onMount(() => {
    void resolveVersion(isTauri, async () => (await import("@tauri-apps/api/app")).getVersion()).then((v) => (version = v));
  });

  async function copy() {
    try {
      await navigator.clipboard.writeText(supportInfo(version, navigator));
      toasts.success(t("about.supportCopied"));
    } catch {
      toasts.error(t("about.copyFailed"));
    }
  }
</script>

<div class="stack">
  <Card>
    <div class="brand"><Logo size={40} variant="icon" /><strong>Mindy</strong></div>
    <Row label={t("about.version")}><span>{version}</span></Row>
    <Row label={t("about.license")}>
      <span>MIT</span>
      <button class="btn" type="button" onclick={() => void openExternal(LICENSE_URL)}>{t("about.viewLicense")}</button>
    </Row>
  </Card>
  <Card>
    <Row label={t("about.repository")}><button class="btn" type="button" onclick={() => void openExternal(REPO_URL)}>{t("common.open")}</button></Row>
    <Row label={t("about.releaseNotes")}><button class="btn" type="button" disabled={version === "…" || version === "preview"} onclick={() => void openExternal(releaseNotesUrl(version))}>{t("common.open")}</button></Row>
    <Row label={t("about.reportProblem")}><button class="btn" type="button" onclick={() => void openExternal(ISSUES_URL)}>{t("common.open")}</button></Row>
    <Row label={t("about.userGuide")}><button class="btn" type="button" onclick={() => void openExternal(GUIDE_URL)}>{t("common.open")}</button></Row>
  </Card>
  <Card>
    <Row label={t("about.supportInfo")} hint={t("about.supportInfoHint")}>
      <button class="btn" type="button" onclick={() => void copy()}>{t("about.copySupportInfo")}</button>
    </Row>
  </Card>
</div>

<style>
  .stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }
  .brand {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    font-size: var(--text-lg);
  }
</style>
