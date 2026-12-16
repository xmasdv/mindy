<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "#lib/i18n";
  import { isTauri } from "#lib/api";
  import { contacts } from "#lib/stores/contacts.svelte";
  import { blocksWebViewDefault } from "#lib/shortcuts";
  import ContactsView from "#lib/components/ContactsView.svelte";
  import Toasts from "#lib/components/Toasts.svelte";

  // The contacts window (its own OS window in the desktop app; a tab in the browser preview). Same book as
  // the main window; writing and searching are handed to the main window (see contacts/window-bridge.ts).
  // Editing happens in the window's own pane; its unsaved-changes dialog belongs to the editor. The book is
  // reloaded when the window gains focus, so the main window's edits and favourites show up here.
  onMount(() => {
    void contacts.loadSettings().catch(() => {});
    const stopWatching = contacts.watchFocus();
    // Closing the window asks first while the form has unsaved changes: the close waits for the answer.
    let unlistenClose: (() => void) | undefined;
    let closing = false;
    let disposed = false;
    if (isTauri) {
      void import("@tauri-apps/api/window").then(async ({ getCurrentWindow }) => {
        const win = getCurrentWindow();
        const off = await win.onCloseRequested((event) => {
          if (closing) return;
          event.preventDefault();
          contacts.requestLeave(() => {
            closing = true;
            void win.close();
          });
        });
        if (disposed) off();
        else unlistenClose = off;
      });
    }
    return () => {
      disposed = true;
      stopWatching();
      unlistenClose?.();
    };
  });

  // Ctrl+F and the other WebView defaults stay off here too, as in the main window.
  function onkeydown(event: KeyboardEvent) {
    if (blocksWebViewDefault(event)) event.preventDefault();
  }
</script>

<svelte:window {onkeydown} />
<svelte:head><title>{t("contacts.window.title")}</title></svelte:head>

<main class="contacts-window" aria-label={t("contacts.window.title")}>
  <header class="window-head" data-tauri-drag-region>
    <span class="title" data-tauri-drag-region>{t("contacts.window.title")}</span>
  </header>
  <ContactsView />
</main>

<Toasts />

<style>
  .contacts-window {
    display: flex;
    flex-direction: column;
    height: calc(100vh - var(--window-clip-bottom, 0px));
    overflow: hidden;
    background: var(--surface-base);
    padding: var(--pane-inset, 0px);
    box-sizing: border-box;
  }
  /* The drag strip; its right side stays clear for the window controls. */
  /* Same strip as the main window's toolbars: the title sits on the drag region, and the right end stays
     clear for the window controls (TitleBar, fixed at the top right). */
  .window-head {
    flex: none;
    display: flex;
    align-items: center;
    height: 44px;
    padding: 0 150px 0 var(--space-4);
    box-sizing: border-box;
    border-bottom: 1px solid var(--border-subtle);
    margin-bottom: var(--space-3);
  }
  .title {
    font-size: var(--text-md);
    font-weight: 600;
    color: var(--text-primary);
  }
</style>
