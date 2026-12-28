<script lang="ts">
  import { tick } from "svelte";
  import { filterCommands, movePaletteIndex, type PaletteCategory, type PaletteCommand } from "#lib/command-palette";
  import { folderLabel, folderRole } from "#lib/format";
  import { t, tp, type MessageKey } from "#lib/i18n";
  import { keyboardRows } from "#lib/list-actions";
  import { mail } from "#lib/store.svelte";
  import { contacts } from "#lib/stores/contacts.svelte";
  import { theme } from "#lib/theme.svelte";
  import { ui } from "#lib/ui.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  interface Props {
    onclose: () => void;
    ontoggleSidebar?: () => void;
    /** Optional explicit command list (primarily for tests). */
    commands?: readonly PaletteCommand[];
  }

  const uid = $props.id();
  let { onclose, ontoggleSidebar, commands: customCommands }: Props = $props();

  let query = $state("");
  let activeIndex = $state(0);
  let listEl = $state<HTMLElement>();

  const CATEGORY_KEYS: Record<PaletteCategory, MessageKey> = {
    actions: "palette.cat.actions",
    navigation: "palette.cat.navigation",
    move: "palette.cat.move",
    appearance: "palette.cat.appearance",
  };

  function folderIcon(role: string | null): string {
    switch (role) {
      case "inbox":
      case "sent":
      case "drafts":
      case "trash":
      case "junk":
      case "archive":
      case "all":
        return role;
      default:
        return "folder";
    }
  }

  const defaultCommands = $derived.by((): PaletteCommand[] => {
    const out: PaletteCommand[] = [];
    const cursor = mail.selection.cursorKey ?? mail.reader.openKey;
    const rows = keyboardRows(cursor, mail.selection.selected);
    const selectedCount = mail.selection.selected.size;
    const hasActiveMessage = rows.length > 0;
    const multiAccount = mail.accounts.items.length > 1;

    // ---------- Core actions ----------
    out.push({
      id: "action:compose",
      title: t("compose.title.new"),
      category: "actions",
      icon: "compose",
      keywords: ["compose", "new", "write", "redactar", "nuevo"],
      run: () => mail.startCompose("new"),
    });

    if (hasActiveMessage) {
      out.push(
        {
          id: "action:reply",
          title: t("compose.title.reply"),
          category: "actions",
          icon: "reply",
          keywords: ["reply", "responder"],
          run: () => mail.startCompose("reply"),
        },
        {
          id: "action:replyAll",
          title: t("compose.title.replyAll"),
          category: "actions",
          icon: "replyAll",
          keywords: ["reply all", "responder a todos"],
          run: () => mail.startCompose("replyAll"),
        },
        {
          id: "action:forward",
          title: t("compose.title.forward"),
          category: "actions",
          icon: "forward",
          keywords: ["forward", "reenviar"],
          run: () => mail.startCompose("forward"),
        },
      );
    }

    if (mail.list.current || mail.list.unified) {
      out.push({
        id: "action:sync",
        title: t("shortcuts.label.refresh"),
        category: "actions",
        icon: "refresh",
        keywords: ["sync", "refresh", "check", "sincronizar", "actualizar"],
        run: () => mail.refresh(),
      });
    }

    if (hasActiveMessage) {
      out.push(
        {
          id: "action:markRead",
          title: t("common.markAsRead"),
          category: "actions",
          icon: "mail",
          keywords: ["read", "leido"],
          run: () => mail.setSeen(rows, true),
        },
        {
          id: "action:markUnread",
          title: t("common.markAsUnread"),
          category: "actions",
          icon: "mail",
          keywords: ["unread", "no leido"],
          run: () => mail.setSeen(rows, false),
        },
        {
          id: "action:star",
          title: t("shortcuts.label.toggleStar"),
          category: "actions",
          icon: "star",
          keywords: ["star", "flag", "destacar"],
          run: () => mail.toggleFlagged(rows),
        },
        {
          id: "action:archive",
          title: t("common.archive"),
          category: "actions",
          icon: "archive",
          keywords: ["archive", "archivar"],
          run: () => mail.moveToSpecial("archive", rows),
        },
        {
          id: "action:spam",
          title: t("reader.reportSpam"),
          category: "actions",
          icon: "junk",
          keywords: ["spam", "junk", "correo no deseado"],
          run: () => mail.reportSpam(true, rows),
        },
        {
          id: "action:delete",
          title: t("common.delete"),
          category: "actions",
          icon: "trash",
          keywords: ["delete", "trash", "eliminar", "papelera"],
          run: () => mail.requestDelete(rows),
        },
      );
    }

    if (mail.undoMoves.size > 0) {
      out.push({
        id: "action:undoMove",
        title: t("shortcuts.label.undoMove"),
        category: "actions",
        icon: "reply",
        keywords: ["undo", "deshacer"],
        run: () => mail.undoLastMove(),
      });
    }

    out.push(
      {
        id: "action:contacts",
        title: t("contacts.window.open"),
        category: "actions",
        icon: "users",
        keywords: ["contacts", "address book", "contactos", "libreta"],
        run: () => contacts.openWindow(),
      },
      {
        id: "action:settings",
        title: t("palette.action.openSettings"),
        category: "actions",
        icon: "settings",
        keywords: ["settings", "preferences", "configuracion", "ajustes"],
        run: () => {
          ui.settingsOpen = true;
        },
      },
      {
        id: "action:shortcuts",
        title: t("reader.shortcutsLabel"),
        category: "actions",
        icon: "keyboard",
        keywords: ["shortcuts", "keys", "atajos", "teclado"],
        run: () => {
          ui.shortcutsOpen = true;
        },
      },
      {
        id: "action:addAccount",
        title: t("palette.action.addAccount"),
        category: "actions",
        icon: "plus",
        keywords: ["account", "cuenta"],
        run: () => mail.ui.openAddAccount(),
      },
    );

    if (ontoggleSidebar) {
      out.push({
        id: "action:toggleSidebar",
        title: t("shortcuts.label.toggleSidebar"),
        category: "actions",
        icon: "panelClose",
        keywords: ["sidebar", "panel", "barra lateral"],
        run: () => ontoggleSidebar(),
      });
    }

    // ---------- Appearance ----------
    const isDark = theme.resolved.scheme === "dark";
    out.push({
      id: "appearance:toggleTheme",
      title: isDark ? t("palette.action.switchLight") : t("palette.action.switchDark"),
      subtitle: t("palette.action.toggleTheme"),
      category: "appearance",
      icon: "sun",
      keywords: ["theme", "dark", "light", "tema", "oscuro", "claro", "appearance", "apariencia"],
      run: () => theme.set(isDark ? "light" : "dark"),
    });

    // ---------- Navigation: unified views & accounts / folders ----------
    if (multiAccount) {
      out.push(
        {
          id: "nav:unified:all",
          title: t("unified.title.all"),
          category: "navigation",
          icon: "inbox",
          keywords: ["unified", "all inboxes", "todas las bandejas"],
          run: () => mail.selectUnified("all"),
        },
        {
          id: "nav:unified:unseen",
          title: t("unified.title.unseen"),
          category: "navigation",
          icon: "mail",
          keywords: ["unified", "unread", "no leidos"],
          run: () => mail.selectUnified("unseen"),
        },
        {
          id: "nav:unified:flagged",
          title: t("unified.title.flagged"),
          category: "navigation",
          icon: "star",
          keywords: ["unified", "starred", "destacados"],
          run: () => mail.selectUnified("flagged"),
        },
      );
    }

    for (const account of mail.accounts.items) {
      const accountName = account.displayName?.trim() || account.email;
      const folders = mail.accounts.folders[account.id] ?? [];
      if (folders.length === 0) {
        out.push({
          id: `nav:account:${account.id}`,
          title: t("palette.action.goToAccount", { account: accountName }),
          subtitle: account.email !== accountName ? account.email : undefined,
          category: "navigation",
          icon: "inbox",
          keywords: [account.email, accountName, "inbox", "bandeja"],
          run: () => mail.expandAndOpenInbox(account.id),
        });
        continue;
      }
      for (const folder of folders) {
        if (!folder.selectable) continue;
        const label = folderLabel(folder);
        const role = folderRole(folder);
        out.push({
          id: `nav:folder:${account.id}:${folder.path}`,
          title: t("palette.action.goToFolder", { folder: label }),
          subtitle: accountName,
          category: "navigation",
          icon: folderIcon(role),
          keywords: [folder.path, folder.name, label, account.email, accountName],
          run: () => mail.selectFolder(account.id, folder.path),
        });
      }
    }

    // ---------- Move selected messages/conversations to folder ----------
    if (hasActiveMessage) {
      const moveKeys = selectedCount > 0 ? [...mail.selection.selected] : rows;
      for (const account of mail.accounts.items) {
        const accountName = account.displayName?.trim() || account.email;
        const folders = mail.accounts.folders[account.id] ?? [];
        for (const folder of folders) {
          if (!folder.selectable) continue;
          const sameCurrent =
            !mail.list.unified &&
            mail.list.current?.accountId === account.id &&
            mail.list.current?.folder === folder.path;
          if (sameCurrent) continue;
          const label = folderLabel(folder);
          out.push({
            id: `move:${account.id}:${folder.path}`,
            title:
              selectedCount > 0
                ? tp("palette.action.moveSelectedTo", moveKeys.length, { folder: label })
                : t("palette.action.moveTo", { folder: label }),
            subtitle: accountName,
            category: "move",
            icon: "move",
            keywords: ["move", "mover", folder.path, folder.name, label, account.email, accountName],
            run: () => mail.moveSelected(account.id, folder.path, moveKeys),
          });
        }
      }
    }

    return out;
  });

  const allCommands = $derived(customCommands ?? defaultCommands);
  const results = $derived(filterCommands(allCommands, query));
  const activeOptionId = $derived(
    activeIndex >= 0 && activeIndex < results.length ? `${uid}-opt-${activeIndex}` : undefined,
  );

  // Reset active highlight when the filtered list changes.
  $effect(() => {
    void query;
    const len = results.length;
    activeIndex = len > 0 ? 0 : -1;
  });

  function scrollActiveIntoView(index: number) {
    if (index < 0 || !listEl) return;
    const opt = listEl.querySelector<HTMLElement>(`#${CSS.escape(`${uid}-opt-${index}`)}`);
    opt?.scrollIntoView?.({ block: "nearest" });
  }

  function execute(command: PaletteCommand | undefined) {
    if (!command) return;
    onclose();
    void command.run();
  }

  async function onInputKeydown(event: KeyboardEvent) {
    if ((event.ctrlKey || event.metaKey) && event.shiftKey && event.key.toLowerCase() === "p") {
      event.preventDefault();
      event.stopPropagation();
      onclose();
      return;
    }

    if (event.key === "ArrowDown") {
      event.preventDefault();
      activeIndex = movePaletteIndex(activeIndex, 1, results.length);
      await tick();
      scrollActiveIntoView(activeIndex);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      activeIndex = movePaletteIndex(activeIndex, -1, results.length);
      await tick();
      scrollActiveIntoView(activeIndex);
    } else if (event.key === "Home" && results.length > 0) {
      event.preventDefault();
      activeIndex = 0;
      await tick();
      scrollActiveIntoView(0);
    } else if (event.key === "End" && results.length > 0) {
      event.preventDefault();
      activeIndex = results.length - 1;
      await tick();
      scrollActiveIntoView(activeIndex);
    } else if (event.key === "Enter") {
      event.preventDefault();
      execute(results[activeIndex]);
    }
  }
</script>

<Modal labelledby="{uid}-title" width="560px" dismissOnBackdrop onrequestclose={onclose}>
  <div class="palette">
    <header class="header">
      <h2 id="{uid}-title">{t("palette.title")}</h2>
      <button class="icon-btn" type="button" aria-label={t("common.close")} onclick={onclose}>
        <Icon name="x" />
      </button>
    </header>
    <div class="search-row">
      <span class="search-icon" aria-hidden="true"><Icon name="search" size={16} /></span>
      <!-- svelte-ignore a11y_autofocus -- opening the command palette focuses its filter input immediately -->
      <input
        class="search-input"
        type="text"
        role="combobox"
        aria-expanded="true"
        aria-autocomplete="list"
        aria-controls="{uid}-list"
        aria-activedescendant={activeOptionId}
        aria-label={t("palette.searchLabel")}
        placeholder={t("palette.placeholder")}
        bind:value={query}
        onkeydown={onInputKeydown}
        autofocus
      />
      {#if query}
        <button class="clear-btn" type="button" aria-label={t("common.close")} onclick={() => (query = "")}>
          <Icon name="x" size={14} />
        </button>
      {/if}
    </div>

    <div
      bind:this={listEl}
      id="{uid}-list"
      class="results"
      role="listbox"
      aria-label={t("palette.resultsLabel")}
    >
      {#if results.length === 0}
        <div class="empty" role="status">{t("palette.empty")}</div>
      {:else}
        {#each results as cmd, i (cmd.id)}
          <!-- svelte-ignore a11y_click_events_have_key_events -- keyboard selection is driven from the combobox input via aria-activedescendant -->
          <div
            id="{uid}-opt-{i}"
            class={["item", i === activeIndex && "active"]}
            role="option"
            aria-selected={i === activeIndex}
            tabindex="-1"
            onmouseenter={() => (activeIndex = i)}
            onclick={() => execute(cmd)}
          >
            <span class="item-icon" aria-hidden="true">
              <Icon name={cmd.icon ?? "settings"} size={16} />
            </span>
            <span class="item-text">
              <span class="item-title">{cmd.title}</span>
              {#if cmd.subtitle}
                <span class="item-sub">{cmd.subtitle}</span>
              {/if}
            </span>
            <span class="item-cat">{t(CATEGORY_KEYS[cmd.category])}</span>
          </div>
        {/each}
      {/if}
    </div>

    <footer class="footer">
      <span>{t("palette.hint")}</span>
    </footer>
  </div>
</Modal>

<style>
  .palette {
    display: flex;
    flex-direction: column;
    max-height: min(520px, calc(100vh - var(--window-clip-bottom, 0px) - 80px));
    min-height: 0;
  }
  .header {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--space-2) var(--space-3) var(--space-2) var(--space-4);
    border-bottom: 1px solid var(--border-subtle);
  }
  .header h2 {
    margin: 0;
    font-size: var(--text-md);
    font-weight: 600;
  }
  .search-row {
    flex: none;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-4);
    border-bottom: 1px solid var(--border-subtle);
  }
  .search-icon {
    color: var(--text-secondary);
    display: inline-flex;
  }
  .search-input {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: none;
    background: transparent;
    color: var(--text-primary);
    font-size: var(--text-md);
    line-height: 1.4;
  }
  .search-input::placeholder {
    color: var(--text-secondary);
  }
  .clear-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
  }
  .clear-btn:hover {
    background: var(--action-quiet-hover);
    color: var(--text-primary);
  }
  .results {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-2);
  }
  .empty {
    padding: var(--space-6) var(--space-4);
    text-align: center;
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
  .item {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: 8px var(--space-3);
    border-radius: var(--radius-md);
    cursor: pointer;
    color: var(--text-primary);
  }
  .item.active {
    background: var(--selection-rest);
    box-shadow: inset 3px 0 0 var(--selection-edge);
  }
  .item-icon {
    flex: none;
    color: var(--text-secondary);
    display: inline-flex;
  }
  .item.active .item-icon {
    color: var(--text-primary);
  }
  .item-text {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
  }
  .item-title {
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .item-sub {
    color: var(--text-secondary);
    font-size: var(--text-sm);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .item-cat {
    flex: none;
    font-size: var(--text-xs);
    color: var(--text-secondary);
    padding: 2px 6px;
    border-radius: var(--radius-sm);
    background: var(--surface-sunken, var(--surface-base));
  }
  .footer {
    flex: none;
    padding: var(--space-2) var(--space-4);
    border-top: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: var(--text-xs);
  }
</style>
