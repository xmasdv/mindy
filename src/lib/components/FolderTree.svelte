<script lang="ts">
  import { folderLabel, folderRole, type FolderNode } from "#lib/format";
  import { tr } from "#lib/locale.svelte";
  import type { Folder } from "#lib/types";
  import { mail } from "#lib/store.svelte";
  import Icon from "./Icon.svelte";
  import FolderTree from "./FolderTree.svelte";

  interface Props {
    nodes: FolderNode[];
    accountId: string;
    depth?: number;
    selectedPath: string | null;
    onselect: (path: string) => void;
    /** Unread count for a folder path; 0 hides the badge. */
    unseen?: (path: string) => number;
    onoptions?: (folder: Folder, x: number, y: number) => void;
  }
  let { nodes, accountId, depth = 0, selectedPath, onselect, unseen, onoptions }: Props = $props();

  let collapsed = $state<Record<string, boolean>>({});

  const ROLE_ICONS: Record<string, string> = {
    inbox: "inbox",
    sent: "sent",
    drafts: "drafts",
    trash: "trash",
    junk: "junk",
    archive: "archive",
    all: "all",
  };
</script>

<ul role={depth === 0 ? "tree" : "group"} class="tree" aria-label={depth === 0 ? tr("Folders", "Carpetas") : undefined}>
  {#each nodes as node (node.key)}
    {@const role = node.folder ? folderRole(node.folder) : null}
    {@const label = node.folder ? folderLabel(node.folder) : node.name}
    {@const selectable = !!node.folder?.selectable}
    {@const hasChildren = node.children.length > 0}
    {@const isOpen = !collapsed[node.key]}
    <li
      role="treeitem"
      aria-selected={selectedPath === node.folder?.path}
      aria-expanded={hasChildren ? isOpen : undefined}
    >
      <div
        class={["row", selectedPath === node.folder?.path && selectable && "selected", selectable && mail.dragHover?.accountId === accountId && mail.dragHover.folder === node.folder?.path && "drop-hover"]}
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
            aria-label={isOpen ? tr(`Collapse ${label}`, `Contraer ${label}`) : tr(`Expand ${label}`, `Expandir ${label}`)}
            onclick={() => (collapsed[node.key] = isOpen)}
          >
            <Icon name={isOpen ? "chevronDown" : "chevronRight"} size={12} />
          </button>
        {:else}
          <span class="twisty-space"></span>
        {/if}
        <button
          type="button"
          class="label"
          style:--folder-icon="var(--folder-icon-{(role && ROLE_ICONS[role]) || 'folder'})"
          disabled={!selectable}
          title={node.folder?.path ?? node.key}
          onclick={() => node.folder && onselect(node.folder.path)}
          data-move-account={selectable ? accountId : undefined}
          data-move-folder={selectable ? node.folder?.path : undefined}
        >
          <Icon name={(role && ROLE_ICONS[role]) || "folder"} size={15} />
          <span class="name" title={node.folder?.path ?? node.key}>{label}</span>
          {#if node.folder && unseen?.(node.folder.path)}
            <span class="badge num" aria-label={tr(`${unseen(node.folder.path)} unread`, `${unseen(node.folder.path)} sin leer`)}>{unseen(node.folder.path)}</span>
          {/if}
        </button>
        {#if node.folder && onoptions}
          <button type="button" class="options" aria-label={tr(`Folder options for ${label}`, `Opciones de la carpeta ${label}`)} aria-haspopup="menu" onclick={(event) => {
            const rect = event.currentTarget.getBoundingClientRect();
            if (node.folder) onoptions?.(node.folder, rect.left, rect.bottom + 4);
          }}><Icon name="more" size={15} /></button>
        {/if}
      </div>
      {#if hasChildren && isOpen}
        <FolderTree nodes={node.children} {accountId} depth={depth + 1} {selectedPath} {onselect} {unseen} {onoptions} />
      {/if}
    </li>
  {/each}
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
    border-radius: var(--radius-sm);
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
    outline: 2px solid var(--accent, currentColor);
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
    gap: var(--space-2);
    min-height: 32px;
    padding: 0 8px 0 2px;
    border: 0;
    background: transparent;
    color: var(--nav-text);
    font-size: var(--text-body);
    text-align: start;
  }
  .label :global(svg) {
    color: var(--folder-icon, var(--nav-text-secondary));
  }
  .selected .label {
    color: var(--nav-selected-text);
  }
  .selected .label :global(svg) {
    color: var(--nav-selected-icon);
  }
  .selected .badge {
    background: var(--nav-selected-badge);
    color: var(--nav-selected-text);
  }
  .label:disabled {
    color: var(--nav-text-secondary);
  }
  .label:focus-visible,
  .twisty:focus-visible {
    outline: 2px solid var(--nav-focus);
    outline-offset: -2px;
    border-radius: var(--radius-sm);
  }
  .options {
    flex: none;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--nav-text-secondary);
  }
  .options:hover { background: var(--nav-hover); color: var(--nav-text); }
  .options:focus-visible { outline: 2px solid var(--nav-focus); outline-offset: -2px; }
  .name {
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
</style>
