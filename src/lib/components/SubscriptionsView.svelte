<script lang="ts">
  import { t, tp } from "#lib/i18n";
  import { mail } from "#lib/store.svelte";
  import { subscriptionsUi } from "#lib/stores/subscriptions.svelte";
  import type { SubscriptionGroup } from "#lib/types";
  import Icon from "./Icon.svelte";
  import ThemedSelect from "./ThemedSelect.svelte";

  const accounts = $derived(mail.accounts.items);
  const showAccountBadge = $derived(accounts.length > 1 && subscriptionsUi.accountFilter === null);
  const accountOptions = $derived([
    { value: "", label: t("subscriptions.allAccounts") },
    ...accounts.map((acc) => ({ value: acc.id, label: acc.email })),
  ]);

  function accountEmail(accountId: string): string {
    return accounts.find((a) => a.id === accountId)?.email ?? accountId;
  }

  function unsubscribe(group: SubscriptionGroup) {
    if (!group.unsubscribe) return;
    subscriptionsUi.requestUnsubscribe(
      group.unsubscribe,
      group.sampleMessage,
      group.name || group.senderEmail,
      group.senderEmail,
      false,
    );
  }
</script>

<section class="subscriptions-view" aria-label={t("subscriptions.title")}>
  <header class="header" data-tauri-drag-region>
    <div class="title-group">
      <h1>{t("subscriptions.title")}</h1>
    </div>
    <div class="controls">
      {#if accounts.length > 1}
        <ThemedSelect
          variant="field"
          class="account-filter"
          label={t("subscriptions.accountFilter")}
          value={subscriptionsUi.accountFilter ?? ""}
          options={accountOptions}
          onchange={(v) => subscriptionsUi.setAccountFilter(v || null)}
        />
      {/if}
      <button
        class="btn sm"
        type="button"
        disabled={subscriptionsUi.loading}
        onclick={() => void subscriptionsUi.load()}
      >
        <Icon name="refresh" size={14} />
        {t("subscriptions.refresh")}
      </button>
    </div>
  </header>

  <div class="content">
    {#if subscriptionsUi.loading && !subscriptionsUi.groups.length}
      <div class="empty">{t("subscriptions.loading")}</div>
    {:else if !subscriptionsUi.indexEnabled}
      <div class="empty">{t("subscriptions.indexOff")}</div>
    {:else if !subscriptionsUi.groups.length}
      <div class="empty">{t("subscriptions.empty")}</div>
    {:else}
      <ul class="list" role="list">
        {#each subscriptionsUi.groups as group (group.key)}
          <li class="row">
            <div class="meta">
              <div class="name-line">
                <span class="name">{group.name}</span>
                {#if group.blocked}
                  <span class="badge blocked">{t("subscriptions.blockedBadge")}</span>
                {/if}
                {#if showAccountBadge}
                  <span class="badge account">{accountEmail(group.accountId)}</span>
                {/if}
              </div>
              <div class="sub-line">
                <span class="email">{group.senderEmail}</span>
                <span class="dot" aria-hidden="true">·</span>
                <span class="count">{tp("subscriptions.count", group.messageCount)}</span>
              </div>
            </div>

            <div class="row-actions">
              {#if group.unsubscribe}
                <button
                  class="btn sm"
                  type="button"
                  onclick={() => unsubscribe(group)}
                >
                  {t("subscriptions.unsubscribe")}
                </button>
              {/if}
              <button
                class="btn sm"
                type="button"
                disabled={group.blocked}
                onclick={() => void subscriptionsUi.blockSender(group.accountId, group.senderEmail)}
              >
                {t("subscriptions.blockShort")}
              </button>
              <button
                class="btn sm"
                type="button"
                disabled={subscriptionsUi.sweepSearching}
                onclick={() =>
                  void subscriptionsUi.requestSweep(group.accountId, group.senderEmail, null, "move")}
              >
                {t("common.move")}
              </button>
              <button
                class="btn sm danger"
                type="button"
                disabled={subscriptionsUi.sweepSearching}
                onclick={() =>
                  void subscriptionsUi.requestSweep(group.accountId, group.senderEmail, null, "delete")}
              >
                {t("subscriptions.deleteAllShort")}
              </button>
            </div>
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</section>

<style>
  .subscriptions-view {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-width: 0;
    background: var(--surface-base);
  }
  .header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-4) var(--space-5);
    border-bottom: 1px solid var(--border-subtle);
  }
  h1 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
  }
  .controls {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .controls {
    min-width: 0;
  }
  .controls .btn {
    flex: none;
  }
  .controls :global(.account-filter) {
    width: auto;
    min-width: 0;
    max-width: 240px;
  }
  .content {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-3) var(--space-5);
  }
  .empty {
    padding: var(--space-8) var(--space-4);
    text-align: center;
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background: var(--surface-raised, var(--surface-base));
  }
  .meta {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .name-line {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }
  .name {
    font-weight: 600;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sub-line {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }
  .email {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .badge {
    font-size: var(--text-xs);
    padding: 1px 6px;
    border-radius: var(--radius-pill);
    flex: none;
  }
  .badge.blocked {
    background: var(--status-danger-bg);
    color: var(--status-danger);
  }
  .badge.account {
    background: var(--surface-subtle);
    color: var(--text-secondary);
  }
  .row-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex: none;
  }
</style>
