<script lang="ts">
  import { tr } from "#lib/locale.svelte";
  import { onMount } from "svelte";
  import { isTauri, openExternal } from "#lib/api";
  import { GUIDE_URL, ISSUES_URL, LICENSE_URL, REPO_URL, releaseNotesUrl, resolveVersion, supportInfo } from "#lib/about";
  import { updates, subscribeUpdates } from "#lib/update-client";
  import type { UpdateState } from "#lib/update";
  import { toasts } from "#lib/toast.svelte";
  import Logo from "./Logo.svelte";
  import Card from "./settings/Card.svelte";
  import Row from "./settings/Row.svelte";

  let version = $state("…");
  let upd: UpdateState = $state({ status: "unconfigured" });

  onMount(() => {
    void resolveVersion(isTauri, async () => (await import("@tauri-apps/api/app")).getVersion()).then((v) => (version = v));
    return subscribeUpdates((s) => { upd = s; });
  });

  async function copy() {
    try {
      await navigator.clipboard.writeText(supportInfo(version, navigator));
      toasts.success(tr("Support information copied.", "Información de soporte copiada."));
    } catch {
      toasts.error(tr("Could not copy.", "No se pudo copiar."));
    }
  }
</script>

<div class="stack">
  <Card>
    <div class="brand"><Logo size={40} /><strong>Mindy</strong></div>
    <Row label={tr("Version", "Versión")}><span>{version}</span></Row>
    <Row label={tr("Updates", "Actualizaciones")} hint={upd.status === "current" ? tr("Mindy is up to date.", "Mindy está actualizado.") : upd.status === "available" ? tr(`Version ${upd.version} is available.`, `La versión ${upd.version} está disponible.`) : undefined}>
      <button class="btn" type="button" onclick={() => void updates.check()} disabled={upd.status === "unconfigured" || upd.status === "checking" || upd.status === "installing"}>{tr("Check for updates", "Buscar actualizaciones")}</button>
    </Row>
    <Row label={tr("License", "Licencia")}>
      <span>MIT</span>
      <button class="btn" type="button" onclick={() => void openExternal(LICENSE_URL)}>{tr("View license", "Ver licencia")}</button>
    </Row>
  </Card>
  <Card>
    <Row label={tr("Repository", "Repositorio")}><button class="btn" type="button" onclick={() => void openExternal(REPO_URL)}>{tr("Open", "Abrir")}</button></Row>
    <Row label={tr("Release notes", "Notas de la versión")}><button class="btn" type="button" disabled={version === "…" || version === "preview"} onclick={() => void openExternal(releaseNotesUrl(version))}>{tr("Open", "Abrir")}</button></Row>
    <Row label={tr("Report a problem", "Informar un problema")}><button class="btn" type="button" onclick={() => void openExternal(ISSUES_URL)}>{tr("Open", "Abrir")}</button></Row>
    <Row label={tr("User guide", "Guía de usuario")}><button class="btn" type="button" onclick={() => void openExternal(GUIDE_URL)}>{tr("Open", "Abrir")}</button></Row>
  </Card>
  <Card>
    <Row label={tr("Support information", "Información de soporte")} hint={tr("Copies the version and operating system only. Nothing personal.", "Copia solo la versión y el sistema operativo. Nada personal.")}>
      <button class="btn" type="button" onclick={() => void copy()}>{tr("Copy support information", "Copiar información para soporte")}</button>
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
