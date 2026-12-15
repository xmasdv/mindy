<script lang="ts">
  import { onMount } from "svelte";
  import { emit, listen } from "@tauri-apps/api/event";
  import { api, isTauri } from "#lib/api";
  import { ComposeController } from "#lib/compose-controller.svelte";
  import {
    COMPOSE_DRAFTS_CHANGED,
    COMPOSE_DRAFT_EDITING,
    COMPOSE_QUIT_READY,
    COMPOSE_QUIT_REQUESTED,
    receiveComposeHandoff,
    sendHandoffWithAck,
    type HandoffSendPayload,
  } from "#lib/compose-windows";
  import type { ComposeHandoff } from "#lib/compose-handoff";
  import { resumedDraft } from "#lib/drafts";
  import { userMessage } from "#lib/errors";
  import { emptyDraft, forwardDraft, replyDraft, type ComposeDraft } from "#lib/format";
  import { t } from "#lib/i18n";
  import { keyboard } from "#lib/keyboard.svelte";
  import { modals } from "#lib/modal-state.svelte";
  import { blocksWebViewDefault, matchShortcut } from "#lib/shortcuts";
  import { mail } from "#lib/store.svelte";
  import { toasts } from "#lib/toast.svelte";
  import ComposerDialogs from "#lib/components/ComposerDialogs.svelte";
  import ComposerForm from "#lib/components/ComposerForm.svelte";
  import SpecialFoldersDialog from "#lib/components/SpecialFoldersDialog.svelte";
  import Toasts from "#lib/components/Toasts.svelte";

  const uid = $props.id();
  let controller = $state<ComposeController | null>(null);
  let ready = $state(false);
  let loadError = $state<string | null>(null);

  function isEditable(target: EventTarget | null) {
    const el = target as HTMLElement | null;
    return !!el?.closest?.("input, textarea, select, [contenteditable=''], [contenteditable='true']");
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.defaultPrevented) return;
    const modalOpen = modals.open;
    if (event.key === "Escape" && !modalOpen && controller) {
      event.preventDefault();
      void controller.requestClose();
      return;
    }
    const target = event.target as HTMLElement | null;
    const typing = isEditable(target);
    const match = matchShortcut(event, { typing, modalOpen: true, composerOnly: !modalOpen && !!controller }, keyboard.preset);
    if (!match) {
      if (blocksWebViewDefault(event)) event.preventDefault();
      return;
    }
    const modified = event.ctrlKey || event.metaKey || /^F\d+$/.test(event.key);
    if (modified || match.run) event.preventDefault();
    if (!match.run || !controller) return;
    if (match.id === "newMessage") {
      void api.openComposeWindow(controller.draft.accountId).catch((e) => toasts.error(userMessage(e)));
    }
  }

  onMount(() => {
    let alive = true;
    let allowClose = false;
    let unmountController: (() => void) | undefined;
    let destroyRoot: (() => void) | undefined;
    let unlistenClose: (() => void) | undefined;
    let unlistenQuit: (() => void) | undefined;
    let windowLabel = "compose";
    let win: import("@tauri-apps/api/window").Window | null = null;

    let resolveBoot!: () => void;
    const bootReady = new Promise<void>((resolve) => {
      resolveBoot = resolve;
    });

    if (isTauri) {
      void listen<{ requestId: string }>(COMPOSE_QUIT_REQUESTED, async (event) => {
        await bootReady;
        if (!alive) return;
        if (!controller) {
          allowClose = true;
          if (win) void win.close();
          await emit(COMPOSE_QUIT_READY, { requestId: event.payload.requestId, windowLabel, ok: true }).catch(() => {});
          return;
        }
        await controller.requestClose();
        const ok = allowClose;
        if (!ok) {
          void api.focusComposeWindow(windowLabel).catch(() => {});
        }
        await emit(COMPOSE_QUIT_READY, { requestId: event.payload.requestId, windowLabel, ok }).catch(() => {});
      }).then((unlisten) => {
        if (!alive) unlisten();
        else unlistenQuit = unlisten;
      });
    }

    void (async () => {
      try {
        if (isTauri) {
          win = (await import("@tauri-apps/api/window")).getCurrentWindow();
          if (!alive) return;
          windowLabel = win.label;
        }

        const params = new URLSearchParams(window.location.search);
        const requestedAccountId = params.get("accountId");
        const handoffId = params.get("handoffId");
        const draftFolder = params.get("draftFolder");
        const draftUid = params.get("draftUid");
        const draftUidValidity = params.get("draftUidValidity");
        const mode = params.get("mode");
        const sourceFolder = params.get("sourceFolder");
        const sourceUid = params.get("sourceUid");
        const sourceUidValidity = params.get("sourceUidValidity");

        await mail.loadAccounts();
        void mail.ensureSignatures();
        if (!alive) return;

        const account = mail.accounts.find(requestedAccountId) ?? mail.accounts.items[0];
        if (!account) {
          ready = true;
          return;
        }

        let initialDraft: ComposeDraft = emptyDraft(account.id);
        let initialHandoff: ComposeHandoff | null = null;
        let confirmHandoff: ((ok: boolean, reason?: string) => Promise<void>) | null = null;

        if (handoffId) {
          try {
            const received = await receiveComposeHandoff(handoffId, windowLabel);
            if (!alive) return;
            initialDraft = received.init.draft;
            initialHandoff = received.init.handoff;
            confirmHandoff = received.confirm;
          } catch (e) {
            if (!alive) return;
            loadError = userMessage(e);
            toasts.error(loadError);
            ready = true;
            return;
          }
        } else if (draftFolder && draftUid && draftUidValidity) {
          const draftRef = {
            accountId: account.id,
            folder: draftFolder,
            uid: Number(draftUid),
            uidValidity: Number(draftUidValidity),
          };
          if (isTauri) void emit(COMPOSE_DRAFT_EDITING, { windowLabel, draft: draftRef }).catch(() => {});
          try {
            const detail = await api.getDraft(draftRef, false);
            if (!alive) return;
            initialDraft = resumedDraft(account.id, detail);
          } catch (e) {
            if (!alive) return;
            if (isTauri) void emit(COMPOSE_DRAFT_EDITING, { windowLabel, draft: null }).catch(() => {});
            loadError = t("mail.compose.openDraftFailed", { reason: userMessage(e) });
            toasts.error(loadError);
            ready = true;
            return;
          }
        } else if (
          (mode === "reply" || mode === "replyAll" || mode === "forward") &&
          sourceFolder &&
          sourceUid &&
          sourceUidValidity
        ) {
          const uid = Number(sourceUid);
          const uidValidity = Number(sourceUidValidity);
          if (Number.isSafeInteger(uid) && uid > 0 && Number.isSafeInteger(uidValidity) && uidValidity > 0) {
            try {
              const detail = await api.getMessage({ accountId: account.id, folder: sourceFolder, uid, uidValidity }, false);
              if (!alive) return;
              initialDraft =
                mode === "forward" ? forwardDraft(account, detail) : replyDraft(account, detail, mode === "replyAll");
            } catch (e) {
              if (!alive) return;
              loadError = userMessage(e);
              toasts.error(loadError);
              ready = true;
              return;
            }
          }
        }

        const closeWindow = () => {
          allowClose = true;
          if (win) {
            void emit(COMPOSE_DRAFT_EDITING, { windowLabel, draft: null }).catch(() => {});
            void win.close();
          } else {
            window.close();
          }
        };

        let c!: ComposeController;
        try {
          destroyRoot = $effect.root(() => {
            c = new ComposeController(initialDraft, false, {
              windowMode: true,
              handoff: initialHandoff,
              onClose: closeWindow,
              onHandoffSend: async (payload: HandoffSendPayload) => {
                if (isTauri) {
                  await sendHandoffWithAck(payload);
                } else {
                  const forward = payload.source.forward;
                  await mail.send(
                    payload.draft,
                    payload.recipients,
                    {
                      html: payload.body.html,
                      text: payload.body.text,
                      attachments: payload.source.files.map((f) => ({ path: f.path })),
                      forward:
                        forward && payload.source.forwarded.length
                          ? { message: forward.ref, indexes: payload.source.forwarded.map((f) => f.index) }
                          : null,
                    },
                    payload.identityId,
                    payload.source.saved,
                  );
                }
              },
              onDraftsChanged: (accountId) => {
                if (isTauri) void emit(COMPOSE_DRAFTS_CHANGED, { accountId }).catch(() => {});
              },
              onDraftRefChanged: (draft) => {
                if (isTauri) void emit(COMPOSE_DRAFT_EDITING, { windowLabel, draft }).catch(() => {});
              },
            });
          });

          controller = c;
          ready = true;
          unmountController = c.mount();
          if (confirmHandoff) await confirmHandoff(true);
        } catch (e) {
          if (confirmHandoff) await confirmHandoff(false, userMessage(e)).catch(() => {});
          throw e;
        }

        if (win) {
          unlistenClose = await win.onCloseRequested(async (event) => {
            if (allowClose) return;
            event.preventDefault();
            await c.requestClose();
          });
        }
      } finally {
        resolveBoot();
      }
    })();

    return () => {
      alive = false;
      resolveBoot();
      unmountController?.();
      destroyRoot?.();
      unlistenClose?.();
      unlistenQuit?.();
    };
  });
</script>

<svelte:window {onkeydown} />

{#if controller}
  <main class="compose-window">
    <ComposerForm c={controller} titleId="{uid}-title" windowMode={true} />
  </main>
  <ComposerDialogs c={controller} />
{:else if loadError}
  <main class="compose-window load-error">
    <p role="alert">{loadError}</p>
  </main>
{:else if !ready}
  <main class="compose-window boot" aria-busy="true"></main>
{/if}

{#if mail.ui.specialDialog}
  {#key mail.ui.specialDialog}
    <SpecialFoldersDialog
      accountId={mail.ui.specialDialog.accountId}
      focus={mail.ui.specialDialog.focus}
      asking={mail.ui.specialDialog.asking}
      onclose={(saved) => mail.closeSpecialFolders(saved)}
    />
  {/key}
{/if}

<Toasts />

<style>
  .compose-window {
    height: calc(100vh - var(--window-clip-bottom, 0px));
    overflow: hidden;
    background: var(--surface-base);
  }
</style>
