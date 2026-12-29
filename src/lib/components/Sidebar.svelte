<script lang="ts">
  import { buildFolderTree, folderLabel } from "#lib/format";
  import { scrollEdge } from "#lib/actions/scroll-edge";
  import { t } from "#lib/i18n";
  import { canMoveToRoot, childPath, deletionMessage, deleteIfConfirmed, emptyMessage, folderLeaf, folderMenuEntries, folderNameError, hasSubfolders, moveTargets, renamedPath } from "#lib/folder-actions";
  import { api } from "#lib/api";
  import { userMessage } from "#lib/errors";
  import { toasts } from "#lib/toast.svelte";
  import { mail } from "#lib/store.svelte";
  import { ui } from "#lib/ui.svelte";
  import { contacts } from "#lib/stores/contacts.svelte";
  import { subscriptionsUi } from "#lib/stores/subscriptions.svelte";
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
  let { rail = false, ontoggle }: { rail?: boolean; ontoggle?: () => void } = $props();

  async function retryFolders(accountId: string) {
    await api.retryAccount(accountId).catch(() => {});
    await mail.loadFolders(accountId);
  }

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
      toasts.error(t("folder.readFailed", { reason: userMessage(error) }));
    }
  }

  async function markRead(account: Account, folder: Folder) {
    try {
      const count = await mail.markFolderRead(account.id, folder.path);
      toasts.success(t("folder.markedRead", { count }));
    } catch (error) {
      toasts.error(t("mail.actions.markReadFailed", { reason: userMessage(error) }));
    }
  }

  function folderMenuItems(account: Account, folder: Folder): MenuItem[] {
    const labels = {
      newSubfolder: { label: t("folder.menu.newSubfolder"), icon: "plus", run: () => openFolderForm("create", account, undefined, folder) },
      rename: { label: t("folder.menu.rename"), icon: "name", run: () => openFolderForm("rename", account, folder) },
      move: { label: t("common.moveTo"), icon: "move", run: () => (moveForm = { account, folder, parent: "" }) },
      markRead: { label: t("folder.menu.markAllRead"), icon: "check", run: () => void markRead(account, folder) },
      empty: { label: t("folder.menu.empty"), icon: "trash", danger: true, run: () => void askEmpty(account, folder) },
      delete: { label: t("folder.menu.delete"), icon: "remove", danger: true, run: () => (confirmFolder = { account, folder }) },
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
      toasts.success(t(mode === "create" ? "folder.created" : "folder.renamed"));
      folderForm = null;
    } catch (error) {
      toasts.error(t(mode === "create" ? "folder.createFailed" : "folder.renameFailed", { reason: userMessage(error) }));
    } finally { folderBusy = false; }
  }

  async function saveMove() {
    if (!moveForm || folderBusy) return;
    const { account, folder, parent } = moveForm;
    folderBusy = true;
    try {
      await mail.moveFolder(account.id, folder.path, parent || null);
      toasts.success(t("folder.moved"));
      moveForm = null;
    } catch (error) {
      toasts.error(t("folder.moveFailed", { reason: userMessage(error) }));
    } finally { folderBusy = false; }
  }

  async function emptyIt() {
    if (!confirmEmpty || folderBusy) return;
    const { account, folder, snapshot } = confirmEmpty;
    folderBusy = true;
    try {
      const count = await mail.emptyFolder(account.id, folder.path, snapshot);
      toasts.success(t("folder.emptied", { count }));
      confirmEmpty = null;
    } catch (error) {
      toasts.error(t("folder.emptyFailed", { reason: userMessage(error) }));
    } finally { folderBusy = false; }
  }

  async function removeFolder() {
    if (!confirmFolder || folderBusy) return;
    const { account, folder } = confirmFolder;
    folderBusy = true;
    try {
      await deleteIfConfirmed(true, account.id, folder.path, (id, path) => mail.deleteFolder(id, path));
      toasts.success(t("folder.deleted"));
      confirmFolder = null;
    } catch (error) {
      toasts.error(t("folder.deleteFailed", { reason: userMessage(error) }));
    } finally { folderBusy = false; }
  }

  function openMenu(account: Account, x: number, y: number) {
    menu = { account, x, y };
  }

  function menuItems(account: Account): MenuItem[] {
    return [
      { label: t("sidebar.accountMenu.newFolder"), icon: "plus", run: () => openFolderForm("create", account) },
      { label: t("sidebar.accountMenu.refreshFolders"), icon: "refresh", run: () => void mail.loadFolders(account.id) },
      { label: t("sidebar.accountMenu.specialFolders"), icon: "folder", run: () => mail.openSpecialFolders(account.id) },
      { label: t("sidebar.accountMenu.removeAccount"), icon: "trash", danger: true, run: () => (confirmRemove = account) },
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

<nav class={["sidebar", rail && "rail"]} aria-label={t("sidebar.nav")}>
  {#if rail}
    <div class="rail-col">
      <button type="button" class="rail-btn" aria-label={t("sidebar.expand")} title={t("sidebar.expand")} aria-expanded="false" onclick={() => ontoggle?.()}>
        <Icon name="all" size={18} />
      </button>
      <button type="button" class="rail-btn primary" aria-label={t("sidebar.compose")} title={t("sidebar.composeTitle")} onclick={() => mail.startCompose("new")}>
        <Icon name="compose" size={18} />
      </button>
      <button type="button" class="rail-btn" aria-label={t("contacts.window.open")} title={t("contacts.window.openTitle")} onclick={() => void contacts.openWindow()}>
        <Icon name="user" size={18} />
      </button>
      <div class="rail-sep"></div>
      <button type="button" class={["rail-btn", !subscriptionsUi.viewOpen && mail.list.unified && mail.list.unifiedView === "all" && "selected"]} aria-label={t("sidebar.allInboxes")} title={t("sidebar.allInboxes")} onclick={() => { subscriptionsUi.closeView(); mail.selectUnified("all"); }}>
        <Icon name="inbox" size={18} />
        {#if mail.accounts.unifiedUnseen}<span class="rail-dot" aria-hidden="true"></span>{/if}
      </button>
      <button type="button" class={["rail-btn", !subscriptionsUi.viewOpen && mail.list.unified && mail.list.unifiedView === "unseen" && "selected"]} aria-label={t("unified.title.unseen")} title={t("unified.title.unseen")} onclick={() => { subscriptionsUi.closeView(); mail.selectUnified("unseen"); }}>
        <Icon name="mail" size={18} />
      </button>
      <button type="button" class={["rail-btn", !subscriptionsUi.viewOpen && mail.list.unified && mail.list.unifiedView === "flagged" && "selected"]} aria-label={t("unified.title.flagged")} title={t("unified.title.flagged")} onclick={() => { subscriptionsUi.closeView(); mail.selectUnified("flagged"); }}>
        <Icon name="star" size={18} />
      </button>
      <button type="button" class={["rail-btn", subscriptionsUi.viewOpen && "selected"]} aria-label={t("subscriptions.nav")} title={t("subscriptions.nav")} onclick={() => subscriptionsUi.openView()}>
        <Icon name="all" size={18} />
      </button>
      <div class="rail-sep"></div>
      <div class="rail-accounts">
        {#each mail.accounts.items as account (account.id)}
          {@const here = !subscriptionsUi.viewOpen && !mail.list.unified && mail.list.current?.accountId === account.id}
          <button type="button" class={["rail-btn", here && "selected"]} aria-label={account.displayName || account.email} title={account.email} onclick={() => { subscriptionsUi.closeView(); mail.expandAndOpenInbox(account.id); }}>
            <ProviderIcon provider={providerOf(account.imap.host)} accountId={account.id} size={18} />
            {#if mail.accounts.unseenOf(account.id, "INBOX")}<span class="rail-dot" aria-hidden="true"></span>{/if}
          </button>
        {/each}
      </div>
      <button type="button" class="rail-btn" aria-pressed={mail.prefs.notificationsEnabled} aria-label={mail.prefs.notificationsEnabled ? t("sidebar.notificationsOn") : t("sidebar.notificationsOff")} title={mail.prefs.notificationsEnabled ? t("sidebar.notificationsOn") : t("sidebar.notificationsOff")} onclick={() => mail.setNotifications(!mail.prefs.notificationsEnabled)}>
        <Icon name={mail.prefs.notificationsEnabled ? "bell" : "bellOff"} size={17} />
      </button>
      <button type="button" class="rail-btn" aria-label={t("sidebar.settings")} title={t("sidebar.settings")} onclick={() => (ui.settingsOpen = true)}>
        <Icon name="settings" size={17} />
      </button>
      <button type="button" class="rail-btn" aria-label={t("sidebar.expand")} title={t("sidebar.expand")} aria-expanded="false" onclick={() => ontoggle?.()}>
        <Icon name="panelOpen" size={17} />
      </button>
    </div>
  {:else}
  <div class="brand" data-tauri-drag-region>
    <span class="mark" data-tauri-drag-region><Logo size={22} /></span>
    <span class="word" data-tauri-drag-region>Mindy</span>
  </div>
  <div class="compose-wrap">
    <div class="compose-row">
      <button class="compose btn primary block" type="button" onclick={() => mail.startCompose("new")} title={t("sidebar.composeTitle")}>
        <Icon name="compose" size={16} /> {t("sidebar.compose")}
      </button>
      <button class="people btn" type="button" aria-label={t("contacts.window.open")} title={t("contacts.window.openTitle")} onclick={() => void contacts.openWindow()}>
        <Icon name="user" size={16} />
      </button>
    </div>
  </div>

  <div class="accounts" use:scrollEdge>
    {#if mail.accounts.items.length}
      <h2 class="section">{t("sidebar.favorites")}</h2>
      <button type="button" style="--folder-icon: var(--folder-icon-all)" class={["item", !subscriptionsUi.viewOpen && mail.list.unified && mail.list.unifiedView === "all" && "selected"]} aria-current={!subscriptionsUi.viewOpen && mail.list.unified && mail.list.unifiedView === "all" ? "true" : undefined} onclick={() => { subscriptionsUi.closeView(); mail.selectUnified("all"); }}>
        <Icon name="inbox" size={16} />
        <span class="name">{t("sidebar.allInboxes")}</span>
        {#if mail.accounts.unifiedUnseen}<span class="badge num" aria-label={t("common.unreadCount", { count: mail.accounts.unifiedUnseen })}>{mail.accounts.unifiedUnseen}</span>{/if}
      </button>
      <button type="button" style="--folder-icon: var(--folder-icon-unread)" class={["item", !subscriptionsUi.viewOpen && mail.list.unified && mail.list.unifiedView === "unseen" && "selected"]} aria-current={!subscriptionsUi.viewOpen && mail.list.unified && mail.list.unifiedView === "unseen" ? "true" : undefined} onclick={() => { subscriptionsUi.closeView(); mail.selectUnified("unseen"); }}>
        <Icon name="mail" size={16} />
        <span class="name">{t("unified.title.unseen")}</span>
        {#if mail.accounts.unifiedUnseen}<span class="badge num" aria-label={t("common.unreadCount", { count: mail.accounts.unifiedUnseen })}>{mail.accounts.unifiedUnseen}</span>{/if}
      </button>
      <button type="button" style="--folder-icon: var(--folder-icon-flagged)" class={["item", !subscriptionsUi.viewOpen && mail.list.unified && mail.list.unifiedView === "flagged" && "selected"]} aria-current={!subscriptionsUi.viewOpen && mail.list.unified && mail.list.unifiedView === "flagged" ? "true" : undefined} onclick={() => { subscriptionsUi.closeView(); mail.selectUnified("flagged"); }}>
        <Icon name="star" size={16} />
        <span class="name">{t("unified.title.flagged")}</span>
      </button>
      <button type="button" style="--folder-icon: var(--folder-icon-all)" class={["item", subscriptionsUi.viewOpen && "selected"]} aria-current={subscriptionsUi.viewOpen ? "true" : undefined} onclick={() => subscriptionsUi.openView()}>
        <Icon name="all" size={16} />
        <span class="name">{t("subscriptions.nav")}</span>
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
                title={t("sidebar.watcherError", { error: mail.accounts.watcherErrors[account.id] })}
                aria-label={t("sidebar.watcherErrorLabel")}>!</span>
            {/if}
            {#if !open && mail.accounts.unseenOf(account.id, "INBOX")}
              <span class="badge num" aria-label={t("common.unreadCount", { count: mail.accounts.unseenOf(account.id, "INBOX") })}>{mail.accounts.unseenOf(account.id, "INBOX")}</span>
            {/if}
          </button>
          <button
            type="button"
            class="more"
            aria-label={t("sidebar.accountOptionsFor", { email: account.email })}
            aria-haspopup="menu"
            aria-expanded={menu?.account.id === account.id}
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
            {:else if !folders?.length && mail.accounts.foldersError[account.id]}
              <div class="folder-error">
                <span>{mail.accounts.foldersError[account.id]}</span>
                <button type="button" class="link" onclick={() => void retryFolders(account.id)}>{t("common.retry")}</button>
              </div>
            {:else if folders}
              <FolderTree
                nodes={buildFolderTree(folders)}
                accountId={account.id}
                selectedPath={!subscriptionsUi.viewOpen && mail.list.current?.accountId === account.id ? mail.list.current.folder : null}
                openOptionsPath={folderMenu?.account.id === account.id ? folderMenu.folder.path : null}
                onselect={(path) => { subscriptionsUi.closeView(); mail.selectFolder(account.id, path); }}
                unseen={(path) => mail.accounts.unseenOf(account.id, path)}
                onoptions={(folder, x, y) => (folderMenu = { account, folder, x, y })}
                onexpand={(paths) => {
                  const missing = paths.filter((p) => !mail.accounts.status[account.id]?.[p]);
                  if (missing.length) void mail.refreshStatus(account.id, missing);
                }}
                dragHover={mail.ui.dragHover}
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
      class="gear"
      aria-label={t("sidebar.collapse")}
      title={t("sidebar.collapse")}
      aria-expanded="true"
      onclick={() => ontoggle?.()}
    >
      <Icon name="panelClose" size={16} />
    </button>
    <button type="button" class="add" onclick={() => mail.ui.openAddAccount()}>
      <Icon name="plus" size={15} /> <span class="add-label">{t("common.addAccount")}</span>
    </button>
    <button
      type="button"
      class="gear"
      aria-pressed={mail.prefs.notificationsEnabled}
      aria-label={mail.prefs.notificationsEnabled ? t("sidebar.notificationsOn") : t("sidebar.notificationsOff")}
      title={mail.prefs.notificationsEnabled ? t("sidebar.notificationsOn") : t("sidebar.notificationsOff")}
      onclick={() => mail.setNotifications(!mail.prefs.notificationsEnabled)}
    >
      <Icon name={mail.prefs.notificationsEnabled ? "bell" : "bellOff"} size={16} />
    </button>
    <button type="button" class="gear" aria-label={t("sidebar.settings")} title={t("sidebar.settings")} onclick={() => (ui.settingsOpen = true)}>
      <Icon name="settings" size={16} />
    </button>
  </div>
  {/if}
</nav>

{#if menu}
  <Menu x={menu.x} y={menu.y} label={t("sidebar.accountOptions")} items={menuItems(menu.account)} onclose={() => (menu = null)} />
{/if}

{#if folderMenu}
  <Menu x={folderMenu.x} y={folderMenu.y} label={t("sidebar.folderOptions")} items={folderMenuItems(folderMenu.account, folderMenu.folder)} onclose={() => (folderMenu = null)} />
{/if}

{#if folderForm}
  <Modal labelledby="{uid}-folder-title" onrequestclose={() => !folderBusy && (folderForm = null)}>
    <form class="folder-form" onsubmit={(event) => { event.preventDefault(); void saveFolder(); }}>
      <h2 id="{uid}-folder-title">{t(folderForm.mode === "create" ? "folder.form.newTitle" : "folder.form.renameTitle")}</h2>
      <p>{t("folder.form.account")}: {folderForm.account.email}</p>
      {#if folderForm.mode === "create"}
        <p class="folder-hint">{folderForm.parent ? t("folder.form.inside", { parent: folderLabel(folderForm.parent) }) : t("folder.form.atRoot")}</p>
      {/if}
      <label class="field" for="folder-name">{t("folder.form.nameLabel")}</label>
      <!-- svelte-ignore a11y_autofocus -- the folder-name form just opened on user request and the name is the only field -->
      <input id="folder-name" class="input" bind:value={folderName} oninput={() => (folderFormError = "")} required disabled={folderBusy} autocomplete="off" autofocus />
      {#if folderFormError}<p class="folder-error-text" role="alert">{folderFormError}</p>{/if}
      <div class="folder-actions">
        <button class="btn" type="button" disabled={folderBusy} onclick={() => (folderForm = null)}>{t("common.cancel")}</button>
        <button class="btn primary" type="submit" disabled={folderBusy || !folderName.trim()}>{t(folderForm.mode === "create" ? "folder.form.create" : "folder.form.rename")}</button>
      </div>
    </form>
  </Modal>
{/if}

{#if moveForm}
  {@const targets = moveTargets(moveForm.folder, mail.accounts.folders[moveForm.account.id] ?? [])}
  <Modal labelledby="{uid}-move-title" onrequestclose={() => !folderBusy && (moveForm = null)}>
    <form class="folder-form" onsubmit={(event) => { event.preventDefault(); void saveMove(); }}>
      <h2 id="{uid}-move-title">{t("folder.move.title")}</h2>
      <p>{folderLabel(moveForm.folder)} · {moveForm.account.email}</p>
      <label class="field" for="move-parent">{t("folder.move.under")}</label>
      <ThemedSelect
        id="move-parent"
        variant="field"
        label={t("folder.move.destination")}
        value={moveForm.parent}
        options={[
          ...(canMoveToRoot(moveForm.folder) ? [{ value: "", label: t("folder.move.accountRoot") }] : []),
          ...targets.map((t) => ({ value: t.path, label: t.path })),
        ]}
        placeholder={t("folder.move.placeholder")}
        onchange={(value) => moveForm && (moveForm.parent = value)}
      />
      <div class="folder-actions">
        <button class="btn" type="button" disabled={folderBusy} onclick={() => (moveForm = null)}>{t("common.cancel")}</button>
        <button class="btn primary" type="submit" disabled={folderBusy || (moveForm.parent === "" && !canMoveToRoot(moveForm.folder))}>{t("common.move")}</button>
      </div>
    </form>
  </Modal>
{/if}

{#if confirmEmpty}
  <ConfirmDialog title={t("folder.empty.title")} message={emptyMessage(confirmEmpty.account.email, folderLabel(confirmEmpty.folder), confirmEmpty.snapshot.count)} confirmLabel={t("folder.empty.confirmButton")} danger busy={folderBusy} onconfirm={emptyIt} oncancel={() => !folderBusy && (confirmEmpty = null)} />
{/if}

{#if confirmFolder}
  <ConfirmDialog title={t("folder.delete.title")} message={deletionMessage(confirmFolder.account.email, confirmFolder.folder.path, hasSubfolders(confirmFolder.folder, mail.accounts.folders[confirmFolder.account.id] ?? []))} confirmLabel={t("folder.delete.confirmButton")} danger busy={folderBusy} onconfirm={removeFolder} oncancel={() => !folderBusy && (confirmFolder = null)} />
{/if}

{#if confirmRemove}
  <ConfirmDialog
    title={t("sidebar.removeAccount.title", { email: confirmRemove.email })}
    message={t("sidebar.removeAccount.message")}
    confirmLabel={t("sidebar.removeAccount.confirm")}
    danger
    busy={removing}
    onconfirm={remove}
    oncancel={() => !removing && (confirmRemove = null)}
  />
{/if}

<style>
  .folder-form { display: flex; flex-direction: column; flex: 1; min-height: 0; padding: var(--space-5) var(--space-6) var(--space-4); }
  .folder-form h2 { flex: none; margin: 0 0 var(--space-2); font-size: var(--text-lg); }
  .folder-form p { color: var(--text-secondary); }
  .folder-form .input { width: 100%; }
  .folder-hint { font-size: var(--text-sm); }
  .folder-error-text { margin: var(--space-1) 0 0; font-size: var(--text-sm); color: var(--status-danger); }
  .folder-actions { flex: none; display: flex; justify-content: flex-end; gap: var(--space-2); margin-top: var(--space-4); }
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
  :global(html[data-traffic-lights]) .brand {
    padding-inline-start: max(var(--space-4), calc(78px - var(--pane-inset, 0px)));
  }
  :global(html[data-traffic-lights]) .rail-col {
    padding-top: 38px;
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
  .compose-row {
    display: flex;
    gap: var(--space-2);
  }
  .compose-row .compose {
    flex: 1;
    min-width: 0;
  }
  .people {
    flex: none;
    width: 36px;
    height: 36px;
    padding: 0;
    display: grid;
    place-items: center;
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
    padding: var(--space-1) var(--space-2) 0;
    scrollbar-color: var(--nav-scrollbar) transparent;
    --scroll-fade-bg: var(--nav-bg);
    --scroll-fade-inset-x: var(--space-2);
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
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--nav-text);
    font-size: var(--text-body);
    font-weight: 500;
    text-align: start;
    transition:
      background-color var(--dur-fast) var(--ease),
      color var(--dur-fast) var(--ease);
  }
  .item > :global(svg:not(.provider)) {
    color: var(--folder-icon, var(--nav-text-secondary));
    transition: color var(--dur-fast) var(--ease);
  }
  .item:hover { background: var(--nav-hover); }
  .item.selected { background: var(--nav-selected-bg); color: var(--nav-selected-text); font-weight: 600; }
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
    border-radius: var(--radius-md);
    transition: background-color var(--dur-fast) var(--ease);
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
    opacity: 0;
    transition:
      opacity var(--dur-fast) var(--ease),
      background-color var(--dur-fast) var(--ease),
      color var(--dur-fast) var(--ease);
  }
  .account-head:hover .more,
  .account-head:focus-within .more,
  .more:focus-visible,
  .more[aria-expanded="true"] {
    opacity: 1;
  }
  .more:hover {
    color: var(--nav-text);
    background: var(--nav-hover);
    box-shadow: inset 0 0 0 1px var(--border-subtle);
  }
  .account-toggle:focus-visible,
  .more:focus-visible,
  .add:focus-visible {
    outline: 2px solid var(--nav-focus);
    outline-offset: -2px;
    border-radius: var(--radius-md);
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
    gap: 2px;
    padding: var(--space-2);
    border-top: 1px solid var(--nav-border);
  }
  .gear {
    flex: none;
    display: grid;
    place-items: center;
    width: 28px;
    height: 32px;
    border: 0;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--nav-text-secondary);
    transition:
      background-color var(--dur-fast) var(--ease),
      color var(--dur-fast) var(--ease);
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
    padding: 7px 6px;
    /* One line: the footer also holds the collapse, notifications and settings buttons. */
    white-space: nowrap;
    border: 0;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--nav-text-secondary);
    transition:
      background-color var(--dur-fast) var(--ease),
      color var(--dur-fast) var(--ease);
  }
  .add-label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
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
