<script lang="ts">
  import { folderLabel, folderRole, type FolderNode } from "#lib/format";
  import { t } from "#lib/i18n";
  import { createTypeahead, isTypeaheadKey } from "#lib/popup";
  import type { Folder } from "#lib/types";
  import type { Location } from "../stores/ui.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    nodes: FolderNode[];
    accountId: string;
    selectedPath: string | null;
    /** Folder path whose options menu is currently open (keeps its trigger visible). */
    openOptionsPath?: string | null;
    onselect: (path: string) => void;
    /** Unread count for a folder path. Inbox and Drafts show the number, your own folders turn bold, and the tooltip always gives it. */
    unseen?: (path: string) => number;
    onoptions?: (folder: Folder, x: number, y: number) => void;
    onexpand?: (paths: string[]) => void;
    /** The folder a dragged message is hovering over (highlighted as a drop target). */
    dragHover?: Location | null;
  }
  let { nodes, accountId, selectedPath, openOptionsPath = null, onselect, unseen, onoptions, onexpand, dragHover = null }: Props = $props();

  // WAI-ARIA tree: one tab stop (roving tabindex on the treeitems), arrows/Home/End/Enter/typeahead,
  // Shift+F10 or the Menu key opens the folder menu.
  let collapsed = $state<Record<string, boolean>>({});
  let activeKey = $state<string | null>(null);
  let root = $state<HTMLUListElement>();
  const typeahead = createTypeahead();

  interface Visible {
    node: FolderNode;
    parent: FolderNode | null;
  }
  /** The treeitems currently on screen, in order (children of collapsed nodes are skipped). */
  const visible = $derived.by((): Visible[] => {
    const out: Visible[] = [];
    const walk = (list: FolderNode[], parent: FolderNode | null) => {
      for (const node of list) {
        out.push({ node, parent });
        if (node.children.length > 0 && !collapsed[node.key]) walk(node.children, node);
      }
    };
    walk(nodes, null);
    return out;
  });
  const labelOf = (node: FolderNode) => (node.folder ? folderLabel(node.folder) : node.name);

  /** Exactly one treeitem is in the tab order: the last focused, else the selected one, else the first. */
  const tabStop = $derived.by(() => {
    if (activeKey !== null && visible.some((v) => v.node.key === activeKey)) return activeKey;
    return visible.find((v) => v.node.folder && v.node.folder.path === selectedPath)?.node.key ?? visible[0]?.node.key ?? null;
  });

  const ROLE_ICONS: Record<string, string> = {
    inbox: "inbox",
    sent: "sent",
    drafts: "drafts",
    trash: "trash",
    junk: "junk",
    archive: "archive",
    all: "all",
  };

  function itemEl(key: string): HTMLElement | undefined {
    return [...(root?.querySelectorAll<HTMLElement>("[role=treeitem]") ?? [])].find((el) => el.dataset.key === key);
  }
  function focusItem(key: string | undefined) {
    if (key === undefined) return;
    activeKey = key;
    queueMicrotask(() => itemEl(key)?.focus());
  }
  function toggle(node: FolderNode, open: boolean) {
    collapsed[node.key] = !open;
    if (open && onexpand) {
      const children = node.children
        .map((c) => c.folder)
        .filter((f): f is Folder => !!f?.selectable)
        .map((f) => f.path)
        .slice(0, 20);
      if (children.length) onexpand(children);
    }
  }

  function onfocusin(event: FocusEvent) {
    const key = (event.target as HTMLElement | null)?.closest<HTMLElement>("[role=treeitem]")?.dataset.key;
    if (key !== undefined) activeKey = key;
  }

  function onkeydown(event: KeyboardEvent) {
    const target = event.target as HTMLElement;
    const element = target.closest<HTMLElement>("[role=treeitem]");
    const index = visible.findIndex((v) => v.node.key === element?.dataset.key);
    if (index < 0) return;
    const { node, parent } = visible[index];
    const hasChildren = node.children.length > 0;
    const open = hasChildren && !collapsed[node.key];
    const pressed = event.key;
    // Enter/Space on an inner button already activates it natively; only act when the treeitem itself has focus.
    const onItem = target === element;
    if (pressed === "ArrowDown") focusItem(visible[Math.min(index + 1, visible.length - 1)]?.node.key);
    else if (pressed === "ArrowUp") focusItem(visible[Math.max(index - 1, 0)]?.node.key);
    else if (pressed === "Home") focusItem(visible[0]?.node.key);
    else if (pressed === "End") focusItem(visible[visible.length - 1]?.node.key);
    else if (pressed === "ArrowRight") {
      if (hasChildren && !open) toggle(node, true);
      else if (open) focusItem(node.children[0]?.key);
    } else if (pressed === "ArrowLeft") {
      if (open) toggle(node, false);
      else if (parent) focusItem(parent.key);
    } else if ((pressed === "Enter" || pressed === " ") && onItem) {
      if (node.folder?.selectable) onselect(node.folder.path);
      else if (hasChildren) toggle(node, !open);
    } else if ((pressed === "ContextMenu" || (pressed === "F10" && event.shiftKey)) && node.folder && onoptions) {
      const rect = (element?.querySelector(".row") ?? element)!.getBoundingClientRect();
      onoptions(node.folder, rect.left + 24, rect.bottom - 4);
    } else if (isTypeaheadKey(event)) {
      const hit = typeahead(pressed, visible.map((v) => labelOf(v.node)), index);
      if (hit >= 0) focusItem(visible[hit].node.key);
      else return;
    } else return;
    event.preventDefault();
  }
</script>

{#snippet level(list: FolderNode[], depth: number)}
    {#each list as node, position (node.key)}
      {@const role = node.folder ? folderRole(node.folder) : null}
      {@const label = labelOf(node)}
      {@const selectable = !!node.folder?.selectable}
      {@const unread = node.folder ? (unseen?.(node.folder.path) ?? 0) : 0}
      {@const counted = role === "inbox" || role === "drafts"}
      {@const hint = (node.folder?.path ?? node.key) + (unread ? ` · ${t("common.unreadCount", { count: unread })}` : "")}
      {@const hasChildren = node.children.length > 0}
      {@const isOpen = !collapsed[node.key]}
      <li
        class="item"
        role="treeitem"
        data-key={node.key}
        tabindex={tabStop === node.key ? 0 : -1}
        aria-label={label}
        aria-level={depth + 1}
        aria-posinset={position + 1}
        aria-setsize={list.length}
        aria-selected={selectedPath === node.folder?.path}
        aria-expanded={hasChildren ? isOpen : undefined}
      >
        <div
          class={["row", selectedPath === node.folder?.path && selectable && "selected", selectable && dragHover?.accountId === accountId && dragHover.folder === node.folder?.path && "drop-hover"]}
          style:padding-inline-start="{8 + depth * 14}px"
          role="presentation"
          oncontextmenu={(event) => {
            if (!node.folder || !onoptions) return;
            event.preventDefault();
            onoptions(node.folder, event.clientX, event.clientY);
          }}
        >
          {#if hasChildren}
            <button
              type="button"
              class="twisty"
              tabindex="-1"
              aria-label={isOpen ? t("folderTree.collapse", { label }) : t("folderTree.expand", { label })}
              onclick={() => toggle(node, !isOpen)}
            >
              <Icon name={isOpen ? "chevronDown" : "chevronRight"} size={12} />
            </button>
          {:else}
            <span class="twisty-space"></span>
          {/if}
          <button
            type="button"
            class="label"
            tabindex="-1"
            style:--folder-icon="var(--folder-icon-{(role && ROLE_ICONS[role]) || 'folder'})"
            disabled={!selectable}
            title={hint}
            onclick={() => node.folder && onselect(node.folder.path)}
            data-move-account={selectable ? accountId : undefined}
            data-move-folder={selectable ? node.folder?.path : undefined}
          >
            <Icon name={(role && ROLE_ICONS[role]) || "folder"} size={15} />
            <span class={["name", unread > 0 && role === null && "unread"]} title={hint}>{label}</span>
            {#if unread && counted}
              <span class="badge num" aria-label={t("common.unreadCount", { count: unread })}>{unread}</span>
            {/if}
          </button>
          {#if node.folder && onoptions}
            <button
              type="button"
              class="options"
              tabindex="-1"
              aria-label={t("folderTree.optionsFor", { label })}
              aria-haspopup="menu"
              aria-expanded={openOptionsPath === node.folder.path}
              onclick={(event) => {
                const rect = event.currentTarget.getBoundingClientRect();
                if (node.folder) onoptions?.(node.folder, rect.left, rect.bottom + 4);
              }}><Icon name="more" size={15} /></button
            >
          {/if}
        </div>
        {#if hasChildren && isOpen}
          <ul role="group" class="tree">
            {@render level(node.children, depth + 1)}
          </ul>
        {/if}
      </li>
    {/each}
{/snippet}

<ul bind:this={root} role="tree" class="tree" aria-label={t("folderTree.folders")} {onfocusin} {onkeydown}>
  {@render level(nodes, 0)}
</ul>

<style>
  .tree {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .row {
    position: relative;
    display: flex;
    align-items: center;
    gap: 2px;
    margin: 1px 0;
    border-radius: var(--radius-md);
    transition: background-color var(--dur-fast) var(--ease);
  }
  .row:hover {
    background: var(--nav-hover);
  }
  .row.selected {
    background: var(--nav-selected-bg);
  }
  .row.drop-hover {
    background: var(--nav-selected-bg);
    outline: 2px solid var(--border-focus);
    outline-offset: -2px;
  }
  .row.selected::before {
    content: "";
    position: absolute;
    inset-inline-start: 0;
    top: 6px;
    bottom: 6px;
    width: 2px;
    border-radius: 2px;
    background: var(--nav-selected-edge);
  }
  .twisty,
  .twisty-space {
    flex: none;
    width: 16px;
    height: 16px;
  }
  .twisty {
    display: grid;
    place-items: center;
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--nav-text-secondary);
  }
  .twisty:hover {
    color: var(--nav-text);
  }
  .label {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 32px;
    padding: 0 6px 0 2px;
    border: 0;
    background: transparent;
    color: var(--nav-text);
    font-size: var(--text-body);
    font-weight: 500;
    text-align: start;
    transition: color var(--dur-fast) var(--ease);
  }
  .label :global(svg) {
    color: var(--folder-icon, var(--nav-text-secondary));
    transition: color var(--dur-fast) var(--ease);
  }
  .selected .label {
    color: var(--nav-selected-text);
  }
  .selected .label :global(svg) {
    color: var(--nav-selected-icon);
  }
  .selected .badge {
    color: var(--nav-selected-text);
  }
  .label:disabled {
    color: var(--nav-text-secondary);
  }
  /* Focus lives on the treeitem (roving tabindex); the row inside it draws the ring. */
  .item {
    outline: none;
  }
  .item:focus-visible > .row {
    outline: 2px solid var(--nav-focus);
    outline-offset: -2px;
  }
  /* Over the badge, not beside it: a hidden button must not take width from the folder name. */
  .options {
    position: absolute;
    inset-inline-end: 0;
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
  .row:hover .options,
  .row:focus-within .options,
  .item:focus-visible > .row .options,
  .options:focus-visible,
  .options[aria-expanded="true"] {
    opacity: 1;
  }
  .row:has(.options):hover .badge,
  .row:has(.options:focus-visible, .options[aria-expanded="true"]) .badge,
  .item:focus-visible > .row:has(.options) .badge {
    visibility: hidden;
  }
  .options:hover { background: var(--nav-hover); color: var(--nav-text); }
  .row.selected .options { color: var(--nav-selected-text); }
  .row.selected .options:hover { background: var(--nav-selected-badge); color: var(--nav-selected-text); }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name.unread {
    font-weight: 700;
  }
  .badge {
    flex: none;
    border-radius: var(--radius-pill);
    color: var(--nav-text-secondary);
    font-size: var(--text-xs);
    font-weight: 600;
    text-align: center;
    line-height: 18px;
  }
</style>
