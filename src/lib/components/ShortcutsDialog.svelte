<script lang="ts">
  import { shortcutsFor, type Shortcut, type ShortcutGroup, type ShortcutId } from "#lib/shortcuts";
  import { scrollEdge } from "#lib/actions/scroll-edge";
  import { keyboard } from "#lib/keyboard.svelte";
  import { t, type MessageKey } from "#lib/i18n";
  const SHORTCUT_KEYS: Record<ShortcutId, MessageKey> = {
    newMessage: "compose.title.new",
    reply: "compose.title.reply",
    replyAll: "compose.title.replyAll",
    forward: "compose.title.forward",
    search: "searchFilters.search",
    send: "shortcuts.label.send",
    closeDialog: "shortcuts.label.closeDialog",
    toggleRead: "shortcuts.label.toggleRead",
    markRead: "common.markAsRead",
    markUnread: "common.markAsUnread",
    archive: "common.archive",
    move: "common.moveTo",
    undoMove: "shortcuts.label.undoMove",
    print: "shortcuts.label.print",
    toggleSelect: "shortcuts.label.toggleSelect",
    toggleStar: "shortcuts.label.toggleStar",
    delete: "common.delete",
    refresh: "shortcuts.label.refresh",
    next: "shortcuts.label.next",
    previous: "shortcuts.label.previous",
    open: "shortcuts.label.open",
    toggleSidebar: "shortcuts.label.toggleSidebar",
    contacts: "contacts.window.open",
    commandPalette: "palette.title",
    help: "reader.shortcutsLabel",
  };
  const GROUP_KEYS: Record<ShortcutGroup, MessageKey> = {
    Messages: "shortcuts.group.messages",
    Navigation: "shortcuts.group.navigation",
    Composer: "shortcuts.group.composer",
    General: "settings.cat.general",
  };
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  const uid = $props.id();
  let { onclose }: { onclose: () => void } = $props();

  const GROUPS: ShortcutGroup[] = ["Messages", "Navigation", "Composer", "General"];
  const byGroup = (group: ShortcutGroup): Shortcut[] => shortcutsFor(keyboard.preset).filter((s) => s.group === group);
  const presetName = $derived(
    keyboard.preset === "outlook" ? "Outlook" : keyboard.preset === "gmail" ? "Gmail" : "Mindy",
  );
</script>

<Modal labelledby="{uid}-title" width="560px" onrequestclose={onclose}>
  <div class="dialog">
    <header>
      <h2 id="{uid}-title">{t("reader.shortcutsLabel")}</h2>
      <button class="icon-btn" type="button" aria-label={t("common.close")} onclick={onclose}><Icon name="x" /></button>
    </header>
    <div class="body" use:scrollEdge>
      <p class="preset">
        {t("shortcuts.presetInfo", { preset: presetName })}
      </p>
      {#each GROUPS as group (group)}
        <section>
          <h3>{t(GROUP_KEYS[group])}</h3>
          <dl>
            {#each byGroup(group) as s (s.id)}
              <dt>{t(s.id === "newMessage" && s.label === "Compose" ? "shortcuts.label.composeGmail" : SHORTCUT_KEYS[s.id])}</dt>
              <dd>
                {#each s.display as keys, i (keys)}
                  {#if i > 0}<span class="or">{t("shortcuts.or")}</span>{/if}
                  <kbd>{keys}</kbd>
                {/each}
              </dd>
            {/each}
          </dl>
        </section>
      {/each}
      <p class="hint">{t("shortcuts.hint")}</p>
    </div>
  </div>
</Modal>

<style>
  .dialog {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
    max-height: calc(100vh - var(--window-clip-bottom, 0px) - 48px);
  }
  header {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--space-3) var(--space-3) var(--space-3) var(--space-5);
    border-bottom: 1px solid var(--border-subtle);
  }
  h2 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    margin-bottom: var(--radius-lg);
    padding: var(--space-4) var(--space-5) 0;
    --scroll-fade-bg: var(--surface-overlay);
    --scroll-fade-inset-x: var(--space-5);
  }
  h3 {
    margin: var(--space-3) 0 var(--space-2);
    font-size: var(--text-sm);
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-secondary);
  }
  dl {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 6px var(--space-4);
    margin: 0;
  }
  dt {
    color: var(--text-primary);
  }
  dd {
    margin: 0;
    display: flex;
    align-items: center;
    gap: 4px;
    justify-content: flex-end;
  }
  .or {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }
  .preset {
    margin: 0 0 var(--space-2);
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .hint {
    margin: var(--space-4) 0 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
</style>
