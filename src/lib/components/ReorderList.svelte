<script lang="ts" generics="T">
  // A list whose rows can be dragged into a new order (accounts, rules). While dragging, the row lifts and
  // follows the pointer and the others slide to make room, so the list always shows the order a release
  // gives. `onmove(from, to)` must apply that order synchronously; the keyboard path is each row's ⋯ menu.
  import type { Snippet } from "svelte";
  import { reorderItem, shiftOf, type DragPreview } from "#lib/reorder";
  import Icon from "./Icon.svelte";

  let {
    items,
    key,
    enabled,
    onmove,
    row,
  }: {
    items: T[];
    key: (item: T) => string;
    /** Whether dragging is on now (off while busy); a single row never drags. */
    enabled: boolean;
    onmove: (from: number, to: number) => void;
    row: Snippet<[T, number]>;
  } = $props();

  let listEl = $state<HTMLDivElement>();
  let preview = $state<DragPreview | null>(null);
  const draggable = $derived(enabled && items.length > 1);
</script>

<div class={["list", preview && "dragging"]} bind:this={listEl}>
  {#each items as item, index (key(item))}
    <div
      data-reorder-item
      class={["item", draggable && "draggable", preview?.from === index && "lifted"]}
      style:transform={preview ? `translateY(${shiftOf(index, preview)}px)` : undefined}
      {@attach reorderItem(index, () => listEl, {
        enabled: () => draggable,
        onpreview: (p) => (preview = p),
        onmove,
      })}
    >
      {#if items.length > 1}
        <span class="grip" aria-hidden="true"><Icon name="grip" size={16} /></span>
      {/if}
      <div class="content">{@render row(item, index)}</div>
    </div>
  {/each}
</div>

<style>
  .list {
    position: relative;
  }
  .list.dragging {
    user-select: none;
  }
  .item {
    position: relative;
    display: flex;
    align-items: center;
    background: var(--surface-raised);
  }
  .list > .item + .item {
    border-top: 1px solid var(--border-subtle);
  }
  /* The rows that make room glide; the lifted row follows the pointer with no delay. */
  .list.dragging > .item:not(.lifted) {
    transition: transform 160ms ease;
  }
  .item.draggable {
    cursor: grab;
    touch-action: none;
  }
  .item.lifted {
    z-index: 1;
    cursor: grabbing;
    border-radius: var(--radius-md);
    box-shadow: var(--overlay-shadow);
    outline: 1px solid var(--border-strong);
  }
  .grip {
    flex: none;
    display: grid;
    place-items: center;
    width: 20px;
    margin-left: var(--space-2);
    margin-right: calc(var(--space-2) * -1);
    color: var(--text-disabled);
  }
  .item.draggable:hover .grip,
  .item.lifted .grip {
    color: var(--text-secondary);
  }
  .content {
    flex: 1;
    min-width: 0;
  }
  @media (prefers-reduced-motion: reduce) {
    .list.dragging > .item:not(.lifted) {
      transition: none;
    }
  }
</style>
