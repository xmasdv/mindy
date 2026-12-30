<script lang="ts">
  import { t } from "#lib/i18n";
  import { onMount } from "svelte";
  import { isTauri } from "#lib/api";
  import { GUIDE_URL, ISSUES_URL, LICENSE_URL, REPO_URL, releaseNotesUrl, resolveVersion, supportInfo } from "#lib/about";
  import { toasts } from "#lib/toast.svelte";
  import Logo from "./Logo.svelte";
  import Card from "./settings/Card.svelte";
  import LinkRow from "./settings/LinkRow.svelte";
  import Row from "./settings/Row.svelte";
  import UpdateSettings from "./UpdateSettings.svelte";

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

<UpdateSettings>
  {#snippet header()}
    <div class="brand">
      <Logo size={40} variant="icon" />
      <div class="brand-text">
        <strong>Mindy</strong>
        <span class="version">{t("about.version")} {version}</span>
      </div>
    </div>
  {/snippet}
</UpdateSettings>
<Card>
  <LinkRow label={t("about.userGuide")} url={GUIDE_URL} />
  <LinkRow label={t("about.releaseNotes")} url={releaseNotesUrl(version)} disabled={version === "…" || version === "preview"} />
  <LinkRow label={t("about.reportProblem")} url={ISSUES_URL} />
  <LinkRow label={t("about.repository")} url={REPO_URL} />
  <LinkRow label={t("about.license")} value="MIT" url={LICENSE_URL} />
</Card>
<Card>
  <Row label={t("about.supportInfo")} hint={t("about.supportInfoHint")}>
    <button class="btn" type="button" aria-label={t("about.copySupportInfo")} onclick={() => void copy()}>{t("about.copyAction")}</button>
  </Row>
</Card>

<style>
  .brand {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: 14px 16px;
  }
  .brand-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .brand strong {
    font-size: var(--text-lg);
    font-weight: 600;
  }
  .version {
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
</style>
