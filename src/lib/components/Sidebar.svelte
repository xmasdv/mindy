<script lang="ts">
  import { buildFolderTree } from "#lib/format";
  import { tr } from "#lib/locale.svelte";
  import { canManageFolder, deletionMessage, deleteIfConfirmed } from "#lib/folder-actions";
  import { errorMessage } from "#lib/api";
  import { toasts } from "#lib/toast.svelte";
  import { mail } from "#lib/store.svelte";
  import { ui } from "#lib/ui.svelte";
  import type { Account, Folder } from "#lib/types";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import FolderTree from "./FolderTree.svelte";
  import Icon from "./Icon.svelte";
  import ProviderIcon from "./ProviderIcon.svelte";
  import { providerOf } from "#lib/providers";
  import Logo from "./Logo.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import Modal from "./Modal.svelte";

  let menu = $state<{ x: number; y: number; account: Account } | null>(null);
  let confirmRemove = $state<Account | null>(null);
  let removing = $state(false);
  let folderMenu = $state<{ x: number; y: number; account: Account; folder: Folder } | null>(null);
  let folderForm = $state<{ mode: "create" | "rename"; account: Account; folder?: Folder } | null>(null);
  let folderName = $state("");
  let confirmFolder = $state<{ account: Account; folder: Folder } | null>(null);
  let folderBusy = $state(false);

  function openFolderForm(mode: "create" | "rename", account: Account, folder?: Folder) {
    folderName = folder?.path ?? "";
    folderForm = { mode, account, folder };
  }

  function folderMenuItems(account: Account, folder: Folder): MenuItem[] {
    const disabled = !canManageFolder(folder, mail.folders[account.id] ?? []);
    return [
      { label: tr("Rename folder…", "Cambiar nombre de carpeta…"), disabled, run: () => openFolderForm("rename", account, folder) },
      { label: tr("Delete folder…", "Eliminar carpeta…"), danger: true, disabled, run: () => (confirmFolder = { account, folder }) },
    ];
  }

  async function saveFolder() {
    if (!folderForm || folderBusy || !folderName.trim()) return;
    const { mode, account, folder } = folderForm;
    folderBusy = true;
    try {
      if (mode === "create") await mail.createFolder(account.id, folderName);
      else if (folder) await mail.renameFolder(account.id, folder.path, folderName);
      toasts.success(mode === "create" ? tr("Folder created", "Carpeta creada") : tr("Folder renamed", "Nombre de carpeta cambiado"));
      folderForm = null;
    } catch (error) {
      toasts.error(tr(`Could not ${mode} folder: ${errorMessage(error)}`, `No se pudo ${mode === "create" ? "crear la carpeta" : "cambiar el nombre de la carpeta"}: ${errorMessage(error)}`));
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
      toasts.error(tr(`Could not delete folder: ${errorMessage(error)}`, `No se pudo eliminar la carpeta: ${errorMessage(error)}`));
    } finally { folderBusy = false; }
  }

  function openMenu(account: Account, x: number, y: number) {
    menu = { account, x, y };
  }

  function menuItems(account: Account): MenuItem[] {
    return [
      { label: tr("New folder…", "Nueva carpeta…"), icon: "plus", run: () => openFolderForm("create", account) },
      { label: tr("Refresh folders", "Actualizar carpetas"), icon: "refresh", run: () => void mail.loadFolders(account.id) },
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

<nav class="sidebar" aria-label={tr("Accounts and folders", "Cuentas y carpetas")}>
  <div class="brand" data-tauri-drag-region>
    <span class="mark" data-tauri-drag-region><Logo size={22} /></span>
    <span class="word" data-tauri-drag-region>Mindy</span>
    <button class="compose btn primary" type="button" onclick={() => mail.startCompose("new")} title={tr("New message (Ctrl+N)", "Nuevo mensaje (Ctrl+N)")}>
      <Icon name="compose" size={15} /> {tr("Compose", "Redactar")}
    </button>
  </div>

  <div class="accounts">
    {#if mail.accounts.length}
      <h2 class="section">{tr("Inboxes", "Bandejas de entrada")}</h2>
      {#each mail.accounts as account (account.id)}
        {@const unread = mail.unseenOf(account.id, "INBOX")}
        {@const here = !mail.unified && mail.current?.accountId === account.id && mail.current.folder.toUpperCase() === "INBOX"}
        <button
          type="button"
          class={["item", here && "selected"]}
          aria-current={here ? "true" : undefined}
          title={account.email}
          onclick={() => mail.expandAndOpenInbox(account.id)}
        >
          <ProviderIcon provider={providerOf(account.imap.host)} accountId={account.id} />
          <span class="name">{account.email}</span>
          {#if unread}<span class="badge num" aria-label={tr(`${unread} unread`, `${unread} sin leer`)}>{unread}</span>{/if}
        </button>
      {/each}

      <h2 class="section">{tr("Favorites", "Favoritos")}</h2>
      {#if mail.accounts.length >= 2}
        <!-- Shown with two or more accounts; with one it would duplicate its Inbox. -->
        <button type="button" class={["item", mail.unified && mail.unifiedView === "all" && "selected"]} aria-current={mail.unified && mail.unifiedView === "all" ? "true" : undefined} onclick={() => mail.selectUnified("all")}>
          <Icon name="inbox" size={16} />
          <span class="name">{tr("All inboxes", "Todas las bandejas de entrada")}</span>
          {#if mail.unifiedUnseen}<span class="badge num" aria-label={tr(`${mail.unifiedUnseen} unread`, `${mail.unifiedUnseen} sin leer`)}>{mail.unifiedUnseen}</span>{/if}
        </button>
      {/if}
      <button type="button" class={["item", mail.unified && mail.unifiedView === "unseen" && "selected"]} aria-current={mail.unified && mail.unifiedView === "unseen" ? "true" : undefined} onclick={() => mail.selectUnified("unseen")}>
        <Icon name="mail" size={16} />
        <span class="name">{tr("Unread", "No leídos")}</span>
        {#if mail.unifiedUnseen}<span class="badge num" aria-label={tr(`${mail.unifiedUnseen} unread`, `${mail.unifiedUnseen} sin leer`)}>{mail.unifiedUnseen}</span>{/if}
      </button>
      <button type="button" class={["item", mail.unified && mail.unifiedView === "flagged" && "selected"]} aria-current={mail.unified && mail.unifiedView === "flagged" ? "true" : undefined} onclick={() => mail.selectUnified("flagged")}>
        <Icon name="star" size={16} />
        <span class="name">{tr("Flagged", "Destacados")}</span>
      </button>

      <h2 class="section">{tr("Folders", "Carpetas")}</h2>
    {/if}
    {#each mail.accounts as account (account.id)}
      {@const open = !!mail.expanded[account.id]}
      {@const folders = mail.folders[account.id]}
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
            onclick={() => mail.toggleAccount(account.id)}
            title={account.email}
          >
            <Icon name={open ? "chevronDown" : "chevronRight"} size={12} />
            <ProviderIcon provider={providerOf(account.imap.host)} accountId={account.id} size={16} />
            <span class="who">
              <span class="name">{account.displayName || account.email}</span>
              {#if account.displayName && account.displayName !== account.email}
                <span class="email">{account.email}</span>
              {/if}
            </span>
            {#if mail.watcherErrors[account.id]}
              <span
                class="warn"
                role="img"
                title={tr(`New-mail check failing: ${mail.watcherErrors[account.id]}`, `Falla la revisión de correo nuevo: ${mail.watcherErrors[account.id]}`)}
                aria-label={tr("New-mail check failing", "Falla la revisión de correo nuevo")}>!</span>
            {/if}
            {#if !open && mail.unseenOf(account.id, "INBOX")}
              <span class="badge num" aria-label={tr(`${mail.unseenOf(account.id, 'INBOX')} unread`, `${mail.unseenOf(account.id, 'INBOX')} sin leer`)}>{mail.unseenOf(account.id, "INBOX")}</span>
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
            {#if mail.foldersLoading[account.id] && !folders}
              {#each [0, 1, 2, 3] as i (i)}
                <div class="folder-skel"><span class="skeleton nav-skel" style:width="{60 + i * 12}%"></span></div>
              {/each}
            {:else if mail.foldersError[account.id]}
              <div class="folder-error">
                <span>{mail.foldersError[account.id]}</span>
                <button type="button" class="link" onclick={() => mail.loadFolders(account.id)}>{tr("Retry", "Reintentar")}</button>
              </div>
            {:else if folders}
              <FolderTree
                nodes={buildFolderTree(folders)}
                accountId={account.id}
                selectedPath={mail.current?.accountId === account.id ? mail.current.folder : null}
                onselect={(path) => mail.selectFolder(account.id, path)}
                unseen={(path) => mail.unseenOf(account.id, path)}
                onoptions={(folder, x, y) => (folderMenu = { account, folder, x, y })}
              />
            {/if}
          </div>
        {/if}
      </section>
    {/each}
  </div>

  <div class="foot">
    <button
      type="button"
      class="add"
      aria-pressed={mail.notificationsEnabled}
      title={mail.notificationsEnabled ? tr("Desktop notifications are on", "Las notificaciones de escritorio están activadas") : tr("Desktop notifications are off", "Las notificaciones de escritorio están desactivadas")}
      onclick={() => mail.setNotifications(!mail.notificationsEnabled)}
    >
      <Icon name={mail.notificationsEnabled ? "bell" : "bellOff"} size={15} />
      {mail.notificationsEnabled ? tr("Notifications on", "Notificaciones activadas") : tr("Notifications off", "Notificaciones desactivadas")}
    </button>
    <button type="button" class="add" onclick={() => (mail.addAccountOpen = true)}>
      <Icon name="plus" size={15} /> {tr("Add account", "Agregar cuenta")}
    </button>
    <button type="button" class="gear" aria-label={tr("Settings", "Configuración")} title={tr("Settings", "Configuración")} onclick={() => (ui.settingsOpen = true)}>
      <Icon name="settings" size={16} />
    </button>
  </div>
</nav>

{#if menu}
  <Menu x={menu.x} y={menu.y} label={tr("Account options", "Opciones de la cuenta")} items={menuItems(menu.account)} onclose={() => (menu = null)} />
{/if}

{#if folderMenu}
  <Menu x={folderMenu.x} y={folderMenu.y} label={tr("Folder options", "Opciones de la carpeta")} items={folderMenuItems(folderMenu.account, folderMenu.folder)} onclose={() => (folderMenu = null)} />
{/if}

{#if folderForm}
  <Modal label={folderForm.mode === "create" ? tr("New folder", "Nueva carpeta") : tr("Rename folder", "Cambiar nombre de carpeta")} onrequestclose={() => !folderBusy && (folderForm = null)}>
    <form class="folder-form" onsubmit={(event) => { event.preventDefault(); void saveFolder(); }}>
      <h2>{folderForm.mode === "create" ? tr("New folder", "Nueva carpeta") : tr("Rename folder", "Cambiar nombre de carpeta")}</h2>
      <p>{tr("Account", "Cuenta")}: {folderForm.account.email}</p>
      <label class="field" for="folder-name">{tr("Full folder path", "Ruta completa de la carpeta")}</label>
      <input id="folder-name" class="input" bind:value={folderName} required disabled={folderBusy} autocomplete="off" />
      <p class="folder-hint">{tr("For nested folders, use the hierarchy delimiter supplied by your mail server.", "Para carpetas anidadas, usa el separador de jerarquía proporcionado por tu servidor de correo.")}</p>
      <div class="folder-actions">
        <button class="btn" type="button" disabled={folderBusy} onclick={() => (folderForm = null)}>{tr("Cancel", "Cancelar")}</button>
        <button class="btn primary" type="submit" disabled={folderBusy || !folderName.trim()}>{folderForm.mode === "create" ? tr("Create", "Crear") : tr("Rename", "Cambiar nombre")}</button>
      </div>
    </form>
  </Modal>
{/if}

{#if confirmFolder}
  <ConfirmDialog title={tr("Delete folder?", "¿Eliminar carpeta?")} message={deletionMessage(confirmFolder.account.email, confirmFolder.folder.path)} confirmLabel={tr("Delete folder", "Eliminar carpeta")} danger busy={folderBusy} onconfirm={removeFolder} oncancel={() => !folderBusy && (confirmFolder = null)} />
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
  .compose {
    min-height: 28px;
    padding: 4px 10px;
    gap: 6px;
    font-size: var(--text-md);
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
    padding: 5px 10px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--nav-text);
    text-align: start;
    transition: background-color var(--dur-fast) var(--ease);
  }
  .item > :global(svg:not(.provider)) { color: var(--nav-text-secondary); }
  .item:hover { background: var(--nav-hover); }
  .item.selected { background: var(--nav-selected); }
  .item.selected > :global(svg:not(.provider)) { color: var(--nav-edge); }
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
    color: var(--nav-text);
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
    background: var(--danger, #c0392b);
    color: #fff;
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
    padding: 5px 4px 5px 6px;
    border: 0;
    background: transparent;
    color: var(--nav-text);
    text-align: start;
  }
  .account-toggle > :global(svg) {
    color: var(--nav-text-secondary);
  }
  .who {
    display: flex;
    flex-direction: column;
    min-width: 0;
    line-height: 1.25;
  }
  .who .name {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .who .email {
    font-size: var(--text-sm);
    color: var(--nav-text-secondary);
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
    opacity: 0;
    transition: opacity var(--dur-fast) var(--ease);
  }
  .account-head:hover .more,
  .more:focus-visible {
    opacity: 1;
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
</style>
