// What the user has picked in the list: the selected rows, the range anchor, the keyboard cursor, the
// quick filter over the loaded rows, and whether a batch or a special-folder action is running. All of
// them hold row ids (`refKey`s). The logic that moves them lives in mail/selection.ts.
import { SvelteSet } from "svelte/reactivity";
import { indexMap } from "../selection";
import { filterMessages, type QuickFilter } from "../list-actions";
import type { ReaderStore } from "./reader.svelte";
import type { ListStore } from "./list.svelte";

export class SelectionStore {
  /** Selected row ids: a Set replaced as a whole on every change, so readers of it react. */
  selected = $state<ReadonlySet<string>>(new SvelteSet<string>());
  selectionAnchor = $state<string | null>(null);
  cursorKey = $state<string | null>(null);
  /** Quick filter over the loaded list only (client-side); reset whenever the folder changes. */
  quickFilter = $state<QuickFilter>("all");
  /** Open row id pinned while it matched the active chip when opened/selected, so marking read does not hide it. */
  keptOpenKey = $state<string | null>(null);
  batchBusy = $state(false);
  specialBusy = $state(false);

  /** The loaded rows after the quick filter; only a row that matched when opened stays visible if its flags change. */
  visibleMessages = $derived.by(() =>
    filterMessages(
      this.list.messages,
      this.quickFilter,
      (m) => this.reader.openKey !== null && this.keptOpenKey === this.reader.openKey && m.id === this.keptOpenKey,
    ),
  );
  /** Position of every visible row by id. */
  visibleIndex = $derived(indexMap(this.visibleMessages.map((m) => m.id)));

  constructor(
    private readonly list: ListStore,
    private readonly reader: ReaderStore,
  ) {}

  /** Replaces the selection with these ids (always a new set). */
  replace(ids: Iterable<string>) {
    this.selected = new SvelteSet(ids);
  }

  /** Keeps only the selected rows that satisfy `keep`; the set is replaced only when something goes. */
  retain(keep: (id: string) => boolean) {
    if ([...this.selected].some((id) => !keep(id))) this.replace([...this.selected].filter(keep));
  }
}
