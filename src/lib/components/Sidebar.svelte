<script lang="ts">
  import { buildFolderTree, folderLabel } from "#lib/format";
  import { tr } from "#lib/locale.svelte";
  import { canMoveToRoot, childPath, deletionMessage, deleteIfConfirmed, emptyMessage, folderLeaf, folderMenuEntries, folderNameError, hasSubfolders, moveTargets, renamedPath } from "#lib/folder-actions";
  import { api } from "#lib/api";
  import { userMessage } from "#lib/errors";
  import { toasts } from "#lib/toast.svelte";
  import { mail } from "#lib/store.svelte";
  import { ui } from "#lib/ui.svelte";
  import type { Account, Folder, FolderSnapshot } from "#lib/types";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import FolderTree from "./FolderTree.svelte";
  import Icon from "./Icon.svelte";
  import ProviderIcon from "./ProviderIcon.svelte";
  import { providerOf } from "#lib/providers";
  import Logo from "./Logo.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import Modal from "./Modal.svelte";
  import ThemedSelect from "./ThemedSelect.svelte";

  const uid = $props.id();
  let { rail = false, collapsible = false, ontoggle }: { rail?: boolean; collapsible?: boolean; ontoggle?: () => void } = $props();

  let menu = $state<{ x: number; y: number; account: Account } | null>(null);
  let confirmRemove = $state<Account | null>(null);
  let removing = $state(false);
  let folderMenu = $state<{ x: number; y: number; account: Account; folder: Folder } | null>(null);
  let folderForm = $state<{ mode: "create" | "rename"; account: Account; folder?: Folder; parent?: Folder | null } | null>(null);
  let folderName = $state("");
  let folderFormError = $state("");
  let confirmFolder = $state<{ account: Account; folder: Folder } | null>(null);
  let confirmEmpty = $state<{ account: Account; folder: Folder; snapshot: FolderSnapshot } | null>(null);
  let moveForm = $state<{ account: Account; folder: Folder; parent: string } | null>(null);
  let folderBusy = $state(false);

  /** The hierarchy delimiter of an account (every folder shares one). */
  const delimiterOf = (account: Account) => mail.accounts.folders[account.id]?.find((f) => f.delimiter)?.delimiter ?? null;

  function openFolderForm(mode: "create" | "rename", account: Account, folder?: Folder, parent: Folder | null = null) {
    folderName = mode === "rename" && folder ? folderLeaf(folder) : "";
    folderFormError = "";
    folderForm = { mode, account, folder, parent };
  }

  async function askEmpty(account: Account, folder: Folder) {
    // The confirmation is bound to this exact mailbox generation, count and highest UID.
    try {
      confirmEmpty = { account, folder, snapshot: await api.folderSnapshot(account.id, folder.path) };
    } catch (error) {
      toasts.error(tr(`Could not read the folder: ${userMessage(error)}`, `No se pudo leer la carpeta: ${userMessage(error)}`));
    }
  }

  async function markRead(account: Account, folder: Folder) {
    try {
      const count = await mail.markFolderRead(account.id, folder.path);
      toasts.success(tr(`Marked ${count} as read`, `${count} marcados como leídos`));
    } catch (error) {
      toasts.error(tr(`Could not mark as read: ${userMessage(error)}`, `No se pudo marcar como leído: ${userMessage(error)}`));
    }
  }

  function folderMenuItems(account: Account, folder: Folder): MenuItem[] {
    const labels = {
      newSubfolder: { label: tr("New subfolder…", "Nueva subcarpeta…"), icon: "plus", run: () => openFolderForm("create", account, undefined, folder) },
      rename: { label: tr("Rename…", "Renombrar…"), icon: "name", run: () => openFolderForm("rename", account, folder) },
      move: { label: tr("Move to…", "Mover a…"), icon: "move", run: () => (moveForm = { account, folder, parent: "" }) },
      markRead: { label: tr("Mark all as read", "Marcar todo como leído"), icon: "check", run: () => void markRead(account, folder) },
      empty: { label: tr("Empty folder…", "Vaciar carpeta…"), icon: "trash", danger: true, run: () => void askEmpty(account, folder) },
      delete: { label: tr("Delete folder…", "Eliminar carpeta…"), icon: "remove", danger: true, run: () => (confirmFolder = { account, folder }) },
    };
    return folderMenuEntries(folder, mail.accounts.folders[account.id] ?? []).map((entry) => ({ ...labels[entry.action], disabled: !entry.enabled }));
  }

  async function saveFolder() {
    if (!folderForm || folderBusy) return;
    const { mode, account, folder, parent } = folderForm;
    const delimiter = folder?.delimiter ?? parent?.delimiter ?? delimiterOf(account);
    const problem = folderNameError(folderName, delimiter);
    if (problem) { folderFormError = problem; return; }
    folderBusy = true;
    try {
      if (mode === "create") await mail.createFolder(account.id, childPath(parent ?? null, folderName, delimiter));
      else if (folder) await mail.renameFolder(account.id, folder.path, renamedPath(folder, folderName));
      toasts.success(mode === "create" ? tr("Folder created", "Carpeta creada") : tr("Folder renamed", "Nombre de carpeta cambiado"));
      folderForm = null;
    } catch (error) {
      toasts.error(tr(`Could not ${mode} folder: ${userMessage(error)}`, `No se pudo ${mode === "create" ? "crear la carpeta" : "cambiar el nombre de la carpeta"}: ${userMessage(error)}`));
    } finally { folderBusy = false; }
  }

  async function saveMove() {
    if (!moveForm || folderBusy) return;
    const { account, folder, parent } = moveForm;
    folderBusy = true;
    try {
      await mail.moveFolder(account.id, folder.path, parent || null);
      toasts.success(tr("Folder moved", "Carpeta movida"));
      moveForm = null;
    } catch (error) {
      toasts.error(tr(`Could not move folder: ${userMessage(error)}`, `No se pudo mover la carpeta: ${userMessage(error)}`));
    } finally { folderBusy = false; }
  }

  async function emptyIt() {
    if (!confirmEmpty || folderBusy) return;
    const { account, folder, snapshot } = confirmEmpty;
    folderBusy = true;
    try {
      const count = await mail.emptyFolder(account.id, folder.path, snapshot);
      toasts.success(tr(`Deleted ${count} message(s)`, `Se eliminaron ${count} mensaje(s)`));
      confirmEmpty = null;
    } catch (error) {
      toasts.error(tr(`Could not empty folder: ${userMessage(error)}`, `No se pudo vaciar la carpeta: ${userMessage(error)}`));
    } finally { folderBusy = false; }
  }

  async function removeFolder() {
    if (!confirmFolder || folderBusy) return;
    const { account, folder } = confirmFolder;
    folderBusy = true;
    try {
      await deleteIfConfirmed(true, account.id, folder.path, (id, path) => mail.deleteFolder(id, path));
      toasts.success(tr("Folder deleted", "Carpeta eliminada"));
      confirmFolder = null;
    } catch (error) {
      toasts.error(tr(`Could not delete folder: ${userMessage(error)}`, `No se pudo eliminar la carpeta: ${userMessage(error)}`));
    } finally { folderBusy = false; }
  }

  function openMenu(account: Account, x: number, y: number) {
    menu = { account, x, y };
  }

  function menuItems(account: Account): MenuItem[] {
    return [
      { label: tr("New folder…", "Nueva carpeta…"), icon: "plus", run: () => openFolderForm("create", account) },
      { label: tr("Refresh folders", "Actualizar carpetas"), icon: "refresh", run: () => void mail.loadFolders(account.id) },
      { label: tr("Special folders…", "Carpetas especiales…"), icon: "folder", run: () => mail.openSpecialFolders(account.id) },
      { label: tr("Remove account…", "Eliminar cuenta…"), icon: "trash", danger: true, run: () => (confirmRemove = account) },
    ];
  }

  async function remove() {
    if (!confirmRemove) return;
    removing = true;
    await mail.removeAccount(confirmRemove.id);
    removing = false;
    confirmRemove = null;
  }

</script>

<nav class={["sidebar", rail && "rail"]} aria-label={tr("Accounts and folders", "Cuentas y carpetas")}>
  {#if rail}
    <div class="rail-col">
      <button type="button" class="rail-btn" aria-label={tr("Expand sidebar", "Expandir barra lateral")} title={tr("Expand sidebar", "Expandir barra lateral")} aria-expanded="false" onclick={() => ontoggle?.()}>
        <Icon name="all" size={18} />
      </button>
      <button type="button" class="rail-btn primary" aria-label={tr("Compose", "Redactar")} title={tr("New message (Ctrl+N)", "Nuevo mensaje (Ctrl+N)")} onclick={() => mail.startCompose("new")}>
        <Icon name="compose" size={18} />
      </button>
      <div class="rail-sep"></div>
      <button type="button" class={["rail-btn", mail.list.unified && mail.list.unifiedView === "all" && "selected"]} aria-label={tr("All inboxes", "Todas las bandejas")} title={tr("All inboxes", "Todas las bandejas")} onclick={() => mail.selectUnified("all")}>
        <Icon name="inbox" size={18} />
        {#if mail.accounts.unifiedUnseen}<span class="rail-dot" aria-hidden="true"></span>{/if}
      </button>
      <button type="button" class={["rail-btn", mail.list.unified && mail.list.unifiedView === "unseen" && "selected"]} aria-label={tr("Unread", "No leídos")} title={tr("Unread", "No leídos")} onclick={() => mail.selectUnified("unseen")}>
        <Icon name="mail" size={18} />
      </button>
      <button type="button" class={["rail-btn", mail.list.unified && mail.list.unifiedView === "flagged" && "selected"]} aria-label={tr("Flagged", "Destacados")} title={tr("Flagged", "Destacados")} onclick={() => mail.selectUnified("flagged")}>
        <Icon name="star" size={18} />
      </button>
      <div class="rail-sep"></div>
      <div class="rail-accounts">
        {#each mail.accounts.items as account (account.id)}
          {@const here = !mail.list.unified && mail.list.current?.accountId === account.id}
          <button type="button" class={["rail-btn", here && "selected"]} aria-label={account.displayName || account.email} title={account.email} onclick={() => mail.expandAndOpenInbox(account.id)}>
            <ProviderIcon provider={providerOf(account.imap.host)} accountId={account.id} size={18} />
            {#if mail.accounts.unseenOf(account.id, "INBOX")}<span class="rail-dot" aria-hidden="true"></span>{/if}
          </button>
        {/each}
      </div>
      <button type="button" class="rail-btn" aria-pressed={mail.prefs.notificationsEnabled} aria-label={mail.prefs.notificationsEnabled ? tr("Desktop notifications are on", "Las notificaciones de escritorio están activadas") : tr("Desktop notifications are off", "Las notificaciones de escritorio están desactivadas")} title={mail.prefs.notificationsEnabled ? tr("Desktop notifications are on", "Las notificaciones de escritorio están activadas") : tr("Desktop notifications are off", "Las notificaciones de escritorio están desactivadas")} onclick={() => mail.setNotifications(!mail.prefs.notificationsEnabled)}>
        <Icon name={mail.prefs.notificationsEnabled ? "bell" : "bellOff"} size={17} />
      </button>
      <button type="button" class="rail-btn" aria-label={tr("Settings", "Configuración")} title={tr("Settings", "Configuración")} onclick={() => (ui.settingsOpen = true)}>
        <Icon name="settings" size={17} />
      </button>
    </div>
  {:else}
  <div class="brand" data-tauri-drag-region>
    <span class="mark" data-tauri-drag-region><Logo size={22} /></span>
    <span class="word" data-tauri-drag-region>Mindy</span>
    {#if collapsible}
      <button type="button" class="rail-btn small" aria-label={tr("Collapse sidebar", "Contraer barra lateral")} title={tr("Collapse sidebar", "Contraer barra lateral")} aria-expanded="true" onclick={() => ontoggle?.()}>
        <Icon name="chevronRight" size={14} />
      </button>
    {/if}
  </div>
  <div class="compose-wrap">
    <button class="compose btn primary block" type="button" onclick={() => mail.startCompose("new")} title={tr("New message (Ctrl+N)", "Nuevo mensaje (Ctrl+N)")}>
      <Icon name="compose" size={16} /> {tr("Compose", "Redactar")}
    </button>
  </div>

  <div class="accounts">
    {#if mail.accounts.items.length}
      <h2 class="section">{tr("Favorites", "Favoritos")}</h2>
      <button type="button" style="--folder-icon: var(--folder-icon-all)" class={["item", mail.list.unified && mail.list.unifiedView === "all" && "selected"]} aria-current={mail.list.unified && mail.list.unifiedView === "all" ? "true" : undefined} onclick={() => mail.selectUnified("all")}>
        <Icon name="inbox" size={16} />
        <span class="name">{tr("All inboxes", "Todas las bandejas")}</span>
        {#if mail.accounts.unifiedUnseen}<span class="badge num" aria-label={tr(`${mail.accounts.unifiedUnseen} unread`, `${mail.accounts.unifiedUnseen} sin leer`)}>{mail.accounts.unifiedUnseen}</span>{/if}
      </button>
      <button type="button" style="--folder-icon: var(--folder-icon-unread)" class={["item", mail.list.unified && mail.list.unifiedView === "unseen" && "selected"]} aria-current={mail.list.unified && mail.list.unifiedView === "unseen" ? "true" : undefined} onclick={() => mail.selectUnified("unseen")}>
        <Icon name="mail" size={16} />
        <span class="name">{tr("Unread", "No leídos")}</span>
        {#if mail.accounts.unifiedUnseen}<span class="badge num" aria-label={tr(`${mail.accounts.unifiedUnseen} unread`, `${mail.accounts.unifiedUnseen} sin leer`)}>{mail.accounts.unifiedUnseen}</span>{/if}
      </button>
      <button type="button" style="--folder-icon: var(--folder-icon-flagged)" class={["item", mail.list.unified && mail.list.unifiedView === "flagged" && "selected"]} aria-current={mail.list.unified && mail.list.unifiedView === "flagged" ? "true" : undefined} onclick={() => mail.selectUnified("flagged")}>
        <Icon name="star" size={16} />
        <span class="name">{tr("Flagged", "Destacados")}</span>
      </button>
      <div class="section-gap"></div>
    {/if}
    {#each mail.accounts.items as account (account.id)}
      {@const open = !!mail.accounts.expanded[account.id]}
      {@const folders = mail.accounts.folders[account.id]}
      <section class="account">
        <div
          class="account-head"
          role="presentation"
          oncontextmenu={(e) => {
            e.preventDefault();
            openMenu(account, e.clientX, e.clientY);
          }}
        >
          <button
            type="button"
            class="account-toggle"
            aria-expanded={open}
            onclick={() => void mail.clickAccount(account.id)}
            title={account.email}
          >
            <Icon name={open ? "chevronDown" : "chevronRight"} size={12} />
            <ProviderIcon provider={providerOf(account.imap.host)} accountId={account.id} size={16} />
            <span class="name" title={account.displayName ? `${account.displayName} <${account.email}>` : account.email}>{account.displayName || account.email}</span>
            {#if mail.accounts.watcherErrors[account.id]}
              <span
                class="warn"
                role="img"
                title={tr(`New-mail check failing: ${mail.accounts.watcherErrors[account.id]}`, `Falla la revisión de correo nuevo: ${mail.accounts.watcherErrors[account.id]}`)}
                aria-label={tr("New-mail check failing", "Falla la revisión de correo nuevo")}>!</span>
            {/if}
            {#if !open && mail.accounts.unseenOf(account.id, "INBOX")}
              <span class="badge num" aria-label={tr(`${mail.accounts.unseenOf(account.id, 'INBOX')} unread`, `${mail.accounts.unseenOf(account.id, 'INBOX')} sin leer`)}>{mail.accounts.unseenOf(account.id, "INBOX")}</span>
            {/if}
          </button>
          <button
            type="button"
            class="more"
            aria-label={tr(`Account options for ${account.email}`, `Opciones de la cuenta ${account.email}`)}
            aria-haspopup="menu"
            onclick={(e) => {
              const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
              openMenu(account, r.left, r.bottom + 4);
            }}
          >
            <Icon name="more" size={16} />
          </button>
        </div>

        {#if open}
          <div class="folders">
            {#if mail.accounts.foldersLoading[account.id] && !folders}
              {#each [0, 1, 2, 3] as i (i)}
                <div class="folder-skel"><span class="skeleton nav-skel" style:width="{60 + i * 12}%"></span></div>
              {/each}
            {:else if mail.accounts.foldersError[account.id]}
              <div class="folder-error">
                <span>{mail.accounts.foldersError[account.id]}</span>
                <button type="button" class="link" onclick={() => mail.loadFolders(account.id)}>{tr("Retry", "Reintentar")}</button>
              </div>
            {:else if folders}
              <FolderTree
                nodes={buildFolderTree(folders)}
                accountId={account.id}
                selectedPath={mail.list.current?.accountId === account.id ? mail.list.current.folder : null}
                onselect={(path) => mail.selectFolder(account.id, path)}
                unseen={(path) => mail.accounts.unseenOf(account.id, path)}
                onoptions={(folder, x, y) => (folderMenu = { account, folder, x, y })}
                dragHover={mail.ui.dragHover}
              />
            {/if}
          </div>
        {/if}
      </section>
    {/each}
  </div>

  <div class="foot">
    <button type="button" class="add" onclick={() => mail.ui.openAddAccount()}>
      <Icon name="plus" size={15} /> {tr("Add account", "Agregar cuenta")}
    </button>
    <button
      type="button"
      class="gear"
      aria-pressed={mail.prefs.notificationsEnabled}
      aria-label={mail.prefs.notificationsEnabled ? tr("Desktop notifications are on", "Las notificaciones de escritorio están activadas") : tr("Desktop notifications are off", "Las notificaciones de escritorio están desactivadas")}
      title={mail.prefs.notificationsEnabled ? tr("Desktop notifications are on", "Las notificaciones de escritorio están activadas") : tr("Desktop notifications are off", "Las notificaciones de escritorio están desactivadas")}
      onclick={() => mail.setNotifications(!mail.prefs.notificationsEnabled)}
    >
      <Icon name={mail.prefs.notificationsEnabled ? "bell" : "bellOff"} size={16} />
    </button>
    <button type="button" class="gear" aria-label={tr("Settings", "Configuración")} title={tr("Settings", "Configuración")} onclick={() => (ui.settingsOpen = true)}>
      <Icon name="settings" size={16} />
    </button>
  </div>
  {/if}
</nav>

{#if menu}
  <Menu x={menu.x} y={menu.y} label={tr("Account options", "Opciones de la cuenta")} items={menuItems(menu.account)} onclose={() => (menu = null)} />
{/if}

{#if folderMenu}
  <Menu x={folderMenu.x} y={folderMenu.y} label={tr("Folder options", "Opciones de la carpeta")} items={folderMenuItems(folderMenu.account, folderMenu.folder)} onclose={() => (folderMenu = null)} />
{/if}

{#if folderForm}
  <Modal labelledby="{uid}-folder-title" onrequestclose={() => !folderBusy && (folderForm = null)}>
    <form class="folder-form" onsubmit={(event) => { event.preventDefault(); void saveFolder(); }}>
      <h2 id="{uid}-folder-title">{folderForm.mode === "create" ? tr("New folder", "Nueva carpeta") : tr("Rename folder", "Cambiar nombre de carpeta")}</h2>
      <p>{tr("Account", "Cuenta")}: {folderForm.account.email}</p>
      {#if folderForm.mode === "create"}
        <p class="folder-hint">{folderForm.parent ? tr(`Inside: ${folderLabel(folderForm.parent)}`, `Dentro de: ${folderLabel(folderForm.parent)}`) : tr("At the account root", "En la raíz de la cuenta")}</p>
      {/if}
      <label class="field" for="folder-name">{tr("Folder name", "Nombre de la carpeta")}</label>
      <!-- svelte-ignore a11y_autofocus -- the folder-name form just opened on user request and the name is the only field -->
      <input id="folder-name" class="input" bind:value={folderName} oninput={() => (folderFormError = "")} required disabled={folderBusy} autocomplete="off" autofocus />
      {#if folderFormError}<p class="folder-error-text" role="alert">{folderFormError}</p>{/if}
      <div class="folder-actions">
        <button class="btn" type="button" disabled={folderBusy} onclick={() => (folderForm = null)}>{tr("Cancel", "Cancelar")}</button>
        <button class="btn primary" type="submit" disabled={folderBusy || !folderName.trim()}>{folderForm.mode === "create" ? tr("Create", "Crear") : tr("Rename", "Cambiar nombre")}</button>
      </div>
    </form>
  </Modal>
{/if}

{#if moveForm}
  {@const targets = moveTargets(moveForm.folder, mail.accounts.folders[moveForm.account.id] ?? [])}
  <Modal labelledby="{uid}-move-title" onrequestclose={() => !folderBusy && (moveForm = null)}>
    <form class="folder-form" onsubmit={(event) => { event.preventDefault(); void saveMove(); }}>
      <h2 id="{uid}-move-title">{tr("Move folder", "Mover carpeta")}</h2>
      <p>{folderLabel(moveForm.folder)} · {moveForm.account.email}</p>
      <label class="field" for="move-parent">{tr("Move under", "Mover dentro de")}</label>
      <ThemedSelect
        id="move-parent"
        variant="field"
        label={tr("Destination folder", "Carpeta de destino")}
        value={moveForm.parent}
        options={[
          ...(canMoveToRoot(moveForm.folder) ? [{ value: "", label: tr("Account root", "Raíz de la cuenta") }] : []),
          ...targets.map((t) => ({ value: t.path, label: t.path })),
        ]}
        placeholder={tr("Choose a folder", "Elige una carpeta")}
        onchange={(value) => moveForm && (moveForm.parent = value)}
      />
      <div class="folder-actions">
        <button class="btn" type="button" disabled={folderBusy} onclick={() => (moveForm = null)}>{tr("Cancel", "Cancelar")}</button>
        <button class="btn primary" type="submit" disabled={folderBusy || (moveForm.parent === "" && !canMoveToRoot(moveForm.folder))}>{tr("Move", "Mover")}</button>
      </div>
    </form>
  </Modal>
{/if}

{#if confirmEmpty}
  <ConfirmDialog title={tr("Empty folder?", "¿Vaciar carpeta?")} message={emptyMessage(confirmEmpty.account.email, folderLabel(confirmEmpty.folder), confirmEmpty.snapshot.count)} confirmLabel={tr("Empty folder", "Vaciar carpeta")} danger busy={folderBusy} onconfirm={emptyIt} oncancel={() => !folderBusy && (confirmEmpty = null)} />
{/if}

{#if confirmFolder}
  <ConfirmDialog title={tr("Delete folder?", "¿Eliminar carpeta?")} message={deletionMessage(confirmFolder.account.email, confirmFolder.folder.path, hasSubfolders(confirmFolder.folder, mail.accounts.folders[confirmFolder.account.id] ?? []))} confirmLabel={tr("Delete folder", "Eliminar carpeta")} danger busy={folderBusy} onconfirm={removeFolder} oncancel={() => !folderBusy && (confirmFolder = null)} />
{/if}

{#if confirmRemove}
  <ConfirmDialog
    title={tr(`Remove ${confirmRemove.email}?`, `¿Eliminar ${confirmRemove.email}?`)}
    message={tr("Mindy will forget this account and delete its saved password or sign-in token from your system keychain. Your mail stays on the server.", "Mindy olvidará esta cuenta y eliminará su contraseña o token de acceso del llavero del sistema. Tu correo permanecerá en el servidor.")}
    confirmLabel={tr("Remove account", "Eliminar cuenta")}
    danger
    busy={removing}
    onconfirm={remove}
    oncancel={() => !removing && (confirmRemove = null)}
  />
{/if}

<style>
  .folder-form { padding: var(--space-5) var(--space-6) var(--space-4); }
  .folder-form h2 { margin: 0 0 var(--space-2); font-size: var(--text-lg); }
  .folder-form p { color: var(--text-secondary); }
  .folder-form .input { width: 100%; }
  .folder-hint { font-size: var(--text-sm); }
  .folder-error-text { margin: var(--space-1) 0 0; font-size: var(--text-sm); color: var(--status-danger); }
  .folder-actions { display: flex; justify-content: flex-end; gap: var(--space-2); margin-top: var(--space-4); }
  .sidebar {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-width: 0;
    background: var(--nav-bg);
    color: var(--nav-text);
  }
  .brand {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-3) var(--space-3) var(--space-4);
    min-height: 52px;
  }
  .mark :global(svg) {
    pointer-events: none;
  }
  .mark {
    color: var(--nav-text);
    display: grid;
  }
  .word {
    flex: 1;
    font-family: var(--font-display);
    font-weight: 600;
    font-size: var(--text-lg);
    letter-spacing: 0.01em;
  }
  .compose-wrap {
    padding: 0 var(--space-3) var(--space-2);
  }
  .compose {
    min-height: 36px;
    gap: var(--space-2);
    font-size: var(--text-body);
    font-weight: 600;
  }
  .section-gap {
    height: var(--space-2);
  }
  .compose:focus-visible {
    outline-color: var(--nav-focus);
  }
  .accounts {
    flex: 1;
    overflow-y: auto;
    padding: var(--space-1) var(--space-2) var(--space-3);
    scrollbar-color: var(--nav-scrollbar) transparent;
  }
  .section {
    margin: var(--space-3) 0 var(--space-1);
    padding: 0 10px;
    font-size: var(--text-xs);
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--nav-text-secondary);
  }
  .section:first-child { margin-top: var(--space-1); }
  .item {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    margin: 1px 0;
    min-height: 32px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--nav-text);
    font-size: var(--text-body);
    text-align: start;
    transition: background-color var(--dur-fast) var(--ease);
  }
  .item > :global(svg:not(.provider)) { color: var(--folder-icon, var(--nav-text-secondary)); }
  .item:hover { background: var(--nav-hover); }
  .item.selected { background: var(--nav-selected-bg); color: var(--nav-selected-text); }
  .item.selected > :global(svg:not(.provider)) { color: var(--nav-selected-icon); }
  .item.selected .badge { background: var(--nav-selected-badge); color: var(--nav-selected-text); }
  .item:focus-visible {
    outline: 2px solid var(--nav-focus);
    outline-offset: -2px;
  }
  .item .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .badge {
    flex: none;
    min-width: 18px;
    padding: 0 6px;
    border-radius: var(--radius-pill);
    background: var(--nav-badge);
    color: var(--nav-badge-text);
    font-size: var(--text-xs);
    font-weight: 600;
    text-align: center;
    line-height: 18px;
  }
  .warn {
    flex: none;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--status-danger);
    color: var(--text-inverse);
    font-size: var(--text-xs);
    font-weight: 700;
    text-align: center;
    line-height: 16px;
  }
  .account + .account { margin-top: 2px; }
  .account-head {
    display: flex;
    align-items: center;
    border-radius: var(--radius-sm);
  }
  .account-head:hover {
    background: var(--nav-hover);
  }
  .account-toggle {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-height: 32px;
    padding: 0 4px 0 6px;
    border: 0;
    background: transparent;
    color: var(--nav-text);
    font-size: var(--text-body);
    text-align: start;
  }
  .account-toggle > :global(svg) {
    color: var(--nav-text-secondary);
  }
  .account-toggle .name {
    flex: 1;
    min-width: 0;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .more {
    flex: none;
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    margin-inline-end: 2px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--nav-text-secondary);
  }
  .more:hover {
    color: var(--nav-text);
    background: var(--nav-hover);
  }
  .account-toggle:focus-visible,
  .more:focus-visible,
  .add:focus-visible {
    outline: 2px solid var(--nav-focus);
    outline-offset: -2px;
    border-radius: var(--radius-sm);
  }
  .folders {
    padding: 2px 0 0 10px;
  }
  .folder-skel {
    padding: 7px 10px 7px 26px;
  }
  .nav-skel {
    display: block;
    height: 10px;
    background: var(--nav-chip);
    background-image: none;
  }
  .folder-error {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 6px 10px 6px 26px;
    font-size: var(--text-sm);
    color: var(--nav-danger);
    overflow-wrap: anywhere;
  }
  .link {
    align-self: flex-start;
    padding: 0;
    border: 0;
    background: none;
    color: var(--nav-edge);
    text-decoration: underline;
  }
  .foot {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    padding: var(--space-2);
    border-top: 1px solid var(--nav-border);
  }
  .gear {
    flex: none;
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--nav-text-secondary);
  }
  .gear:hover {
    background: var(--nav-hover);
    color: var(--nav-text);
  }
  .gear:focus-visible {
    outline: 2px solid var(--nav-focus);
    outline-offset: -2px;
  }
  .add {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: 7px 10px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--nav-text-secondary);
    transition:
      background-color var(--dur-fast) var(--ease),
      color var(--dur-fast) var(--ease);
  }
  .add:hover {
    background: var(--nav-hover);
    color: var(--nav-text);
  }
  /* Icon rail (narrow windows) */
  .sidebar.rail {
    background: var(--nav-bg-rail);
  }
  .rail-col {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    height: 100%;
    padding: var(--space-2) 0;
  }
  .rail-accounts {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    scrollbar-width: none;
  }
  .rail-sep {
    width: 24px;
    height: 1px;
    margin: var(--space-1) 0;
    background: var(--nav-border);
  }
  .rail-btn {
    position: relative;
    flex: none;
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--nav-text-secondary);
  }
  .rail-btn.small {
    width: 28px;
    height: 28px;
  }
  .rail-btn:hover {
    background: var(--nav-hover);
    color: var(--nav-text);
  }
  .rail-btn.selected {
    background: var(--nav-selected);
    color: var(--nav-edge);
  }
  .rail-btn.primary {
    background: var(--action-primary);
    color: var(--action-primary-text);
  }
  .rail-btn.primary:hover {
    background: var(--action-primary-hover);
  }
  .rail-btn:focus-visible {
    outline: 2px solid var(--nav-focus);
    outline-offset: -2px;
  }
  .rail-dot {
    position: absolute;
    top: 6px;
    right: 6px;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--data-unread);
    box-shadow: 0 0 0 2px var(--nav-bg-rail);
  }
</style>
