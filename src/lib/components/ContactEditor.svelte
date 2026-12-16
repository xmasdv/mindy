<script lang="ts">
  import { untrack } from "svelte";
  import { api } from "#lib/api";
  import { t } from "#lib/i18n";
  import { userMessage } from "#lib/errors";
  import { contacts } from "#lib/stores/contacts.svelte";
  import { toasts } from "#lib/toast.svelte";
  import { scrollEdge } from "#lib/actions/scroll-edge";
  import type { Contact, LabeledValue, PhotoInput } from "#lib/ipc-types.generated";
  import type { Address } from "#lib/types";
  import Modal from "./Modal.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Icon from "./Icon.svelte";

  // Add or edit one contact. The form works on its own copy; nothing is written until Save.
  // Repeatable rows keep the label of the row they came from (new rows get a default label).
  interface Props {
    contactId: string | null;
    prefill?: Address | null;
    onclose: () => void;
    onsaved?: (contact: Contact) => void;
  }
  const uid = $props.id();
  let { contactId, prefill = null, onclose, onsaved }: Props = $props();

  const original = $derived<Contact | null>(contactId ? (contacts.book.contacts.find((c) => c.id === contactId) ?? null) : null);

  interface Row { label: string; value: string }
  // The form's starting values, read once when the editor opens (it then edits its own copy).
  const seed = untrack(() => ({
    displayName: original?.displayName ?? prefill?.name ?? "",
    emails: original?.emails.map((e) => ({ ...e })) ?? [{ label: "work", value: prefill?.email ?? "" }],
    phones: original?.phones.map((p) => ({ ...p })) ?? [],
    org: original?.org ?? "",
    title: original?.title ?? "",
    notes: original?.notes ?? "",
    groups: [...(original?.groups ?? [])],
  }));
  let displayName = $state(seed.displayName);
  let emails = $state<Row[]>(seed.emails);
  let phones = $state<Row[]>(seed.phones);
  let org = $state(seed.org);
  let title = $state(seed.title);
  let notes = $state(seed.notes);
  let groupIds = $state<string[]>(seed.groups);
  let newGroup = $state("");

  // Photo: `keep` unless the user picks one or removes it. The preview is the picked bytes, or the stored one.
  let photoInput = $state<PhotoInput>({ kind: "keep" });
  let picked = $state<string | null>(null);
  let storedPhoto = $state<string | null>(null);
  $effect(() => {
    if (original?.hasPhoto) void contacts.photoFor(original.id).then((found) => (storedPhoto = found));
  });
  const preview = $derived(photoInput.kind === "remove" ? null : picked ? `data:image/*;base64,${picked}` : storedPhoto);

  let busy = $state(false);
  let error = $state("");
  let confirmingDelete = $state(false);
  let nameInput = $state<HTMLInputElement>();

  async function choosePhoto() {
    try {
      const bytes = await api.pickContactPhoto();
      if (bytes === null) return;
      picked = bytes;
      photoInput = { kind: "upload", dataBase64: bytes };
    } catch (e) {
      error = userMessage(e);
    }
  }

  function removePhoto() {
    picked = null;
    photoInput = { kind: "remove" };
  }

  function addRow(list: Row[], label: string) {
    list.push({ label, value: "" });
  }

  function toggleGroup(id: string) {
    groupIds = groupIds.includes(id) ? groupIds.filter((g) => g !== id) : [...groupIds, id];
  }

  /** Creates a group from the typed name and puts the contact in it. */
  async function createGroup() {
    const name = newGroup.trim();
    if (!name) return;
    try {
      const group = await contacts.saveGroup({ id: "", name, members: [] });
      groupIds = [...groupIds, group.id];
      newGroup = "";
    } catch (e) {
      error = userMessage(e);
    }
  }

  function clean(list: Row[], label: string): LabeledValue[] {
    return list.filter((r) => r.value.trim()).map((r) => ({ label: r.label || label, value: r.value.trim() }));
  }

  async function save() {
    const contact: Contact = {
      id: original?.id ?? "",
      uid: original?.uid ?? "",
      displayName: displayName.trim(),
      given: original?.given ?? null,
      family: original?.family ?? null,
      emails: clean(emails, "work"),
      phones: clean(phones, "mobile"),
      org: org.trim() || null,
      title: title.trim() || null,
      notes: notes.trim() || null,
      hasPhoto: original?.hasPhoto ?? false,
      groups: groupIds,
      source: original?.source ?? { kind: "local" },
      etag: original?.etag ?? null,
      readOnly: original?.readOnly ?? false,
      updated: original?.updated ?? new Date().toISOString(),
    };
    if (!contact.displayName && contact.emails.length === 0) {
      error = t("contacts.editor.needName");
      nameInput?.focus();
      return;
    }
    busy = true;
    error = "";
    try {
      const saved = await contacts.save(contact, photoInput.kind === "keep" ? null : photoInput);
      // Group membership is stored on the group; set it for every group whose state changed.
      for (const group of contacts.book.groups) {
        const wanted = groupIds.includes(group.id);
        const has = group.members.includes(saved.id);
        if (wanted !== has) {
          await contacts.saveGroup({ ...group, members: wanted ? [...group.members, saved.id] : group.members.filter((m) => m !== saved.id) });
        }
      }
      toasts.success(t("contacts.editor.saved"));
      onsaved?.(saved);
      onclose();
    } catch (e) {
      error = userMessage(e);
    } finally {
      busy = false;
    }
  }

  async function remove() {
    if (!original) return;
    busy = true;
    try {
      await contacts.remove([original.id]);
      toasts.success(t("contacts.editor.deleted"));
      onclose();
    } catch (e) {
      error = userMessage(e);
      confirmingDelete = false;
    } finally {
      busy = false;
    }
  }
</script>

<Modal labelledby="{uid}-title" width="560px" onrequestclose={onclose}>
  <form class="editor" onsubmit={(e) => { e.preventDefault(); void save(); }}>
    <header>
      <h2 id="{uid}-title">{original ? t("contacts.editor.editTitle") : t("contacts.editor.newTitle")}</h2>
    </header>

    <div class="body" use:scrollEdge>
      <div class="photo">
        <span class="avatar" aria-hidden="true">{#if preview}<img src={preview} alt="" />{:else}<Icon name="user" size={28} />{/if}</span>
        <div class="photo-actions">
          <button class="btn small" type="button" disabled={busy} onclick={choosePhoto}>{t("contacts.editor.choosePhoto")}</button>
          {#if preview}<button class="btn small quiet" type="button" disabled={busy} onclick={removePhoto}>{t("contacts.editor.removePhoto")}</button>{/if}
          <p class="hint">{t("contacts.editor.photoHint")}</p>
        </div>
      </div>

      <label class="field">
        <span>{t("contacts.editor.name")}</span>
        <!-- svelte-ignore a11y_autofocus -- a new contact starts at its name; Modal focuses this field -->
        <input bind:this={nameInput} bind:value={displayName} autocomplete="off" autofocus />
      </label>

      <fieldset class="rows">
        <legend>{t("contacts.editor.emails")}</legend>
        {#each emails as row, i (i)}
          <div class="row">
            <input type="email" bind:value={row.value} aria-label={t("contacts.editor.emailN", { n: i + 1 })} autocomplete="off" spellcheck="false" />
            <button class="icon-btn" type="button" aria-label={t("contacts.editor.removeRow")} onclick={() => (emails = emails.filter((_, j) => j !== i))}><Icon name="x" size={14} /></button>
          </div>
        {/each}
        <button class="btn small quiet add" type="button" onclick={() => addRow(emails, "work")}><Icon name="plus" size={14} /> {t("contacts.editor.addEmail")}</button>
      </fieldset>

      <fieldset class="rows">
        <legend>{t("contacts.editor.phones")}</legend>
        {#each phones as row, i (i)}
          <div class="row">
            <input type="tel" bind:value={row.value} aria-label={t("contacts.editor.phoneN", { n: i + 1 })} autocomplete="off" />
            <button class="icon-btn" type="button" aria-label={t("contacts.editor.removeRow")} onclick={() => (phones = phones.filter((_, j) => j !== i))}><Icon name="x" size={14} /></button>
          </div>
        {/each}
        <button class="btn small quiet add" type="button" onclick={() => addRow(phones, "mobile")}><Icon name="plus" size={14} /> {t("contacts.editor.addPhone")}</button>
      </fieldset>

      <div class="two">
        <label class="field"><span>{t("contacts.editor.org")}</span><input bind:value={org} autocomplete="off" /></label>
        <label class="field"><span>{t("contacts.editor.title")}</span><input bind:value={title} autocomplete="off" /></label>
      </div>

      <label class="field">
        <span>{t("contacts.editor.notes")}</span>
        <textarea bind:value={notes} rows="3"></textarea>
      </label>

      <fieldset class="groups">
        <legend>{t("contacts.editor.groups")}</legend>
        <div class="chips">
          {#each contacts.book.groups as group (group.id)}
            <button type="button" class="chip" aria-pressed={groupIds.includes(group.id)} onclick={() => toggleGroup(group.id)}>{group.name}</button>
          {/each}
        </div>
        <div class="new-group">
          <input bind:value={newGroup} placeholder={t("contacts.editor.newGroupPlaceholder")} aria-label={t("contacts.editor.newGroup")} onkeydown={(e) => { if (e.key === "Enter") { e.preventDefault(); void createGroup(); } }} />
          <button class="btn small" type="button" disabled={!newGroup.trim()} onclick={createGroup}>{t("contacts.editor.createGroup")}</button>
        </div>
      </fieldset>

      {#if error}<p class="error" role="alert">{error}</p>{/if}
    </div>

    <footer>
      {#if original}
        <button class="btn danger" type="button" disabled={busy} onclick={() => (confirmingDelete = true)}>{t("contacts.editor.delete")}</button>
      {:else}
        <span></span>
      {/if}
      <div class="actions">
        <button class="btn" type="button" disabled={busy} onclick={onclose}>{t("common.cancel")}</button>
        <button class="btn primary" type="submit" disabled={busy}>{t("common.save")}</button>
      </div>
    </footer>
  </form>
</Modal>

{#if confirmingDelete}
  <ConfirmDialog
    title={t("contacts.editor.deleteTitle")}
    message={t("contacts.editor.deleteMessage", { name: original?.displayName ?? "" })}
    confirmLabel={t("contacts.editor.delete")}
    danger
    {busy}
    onconfirm={remove}
    oncancel={() => (confirmingDelete = false)}
  />
{/if}

<style>
  .editor { display: flex; flex-direction: column; max-height: min(680px, calc(100vh - 80px)); }
  header { padding: var(--space-4) var(--space-5) var(--space-2); }
  h2 { margin: 0; font-size: var(--text-lg); font-weight: 600; }
  /* The body scrolls above the footer. The bottom padding clears the shared fade (36px) so the last row (groups) can sit fully visible at the end of the scroll. */
  .body { flex: 1; min-height: 0; overflow-y: auto; display: flex; flex-direction: column; gap: var(--space-3); padding: 0 var(--space-5) var(--space-6, 48px); --scroll-fade-bg: var(--surface-overlay); --scroll-fade-inset-x: var(--space-5); }
  .photo { display: flex; align-items: center; gap: var(--space-3); }
  .avatar { flex: none; display: grid; place-items: center; overflow: hidden; width: 64px; height: 64px; border-radius: 50%; background: var(--surface-sunken, var(--surface-base)); color: var(--text-secondary); }
  .avatar img { width: 100%; height: 100%; object-fit: cover; }
  .photo-actions { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-2); }
  .hint { flex-basis: 100%; margin: 0; font-size: var(--text-sm); color: var(--text-secondary); }
  .field { display: flex; flex-direction: column; gap: 4px; min-width: 0; font-size: var(--text-sm); }
  .field span, legend { color: var(--text-secondary); }
  input, textarea { width: 100%; box-sizing: border-box; padding: 7px 10px; border: 1px solid var(--border-default); border-radius: var(--radius-sm); background: var(--surface-base); color: var(--text-primary); font: inherit; }
  textarea { resize: vertical; }
  fieldset { border: 0; margin: 0; padding: 0; min-width: 0; display: flex; flex-direction: column; gap: 6px; font-size: var(--text-sm); }
  legend { padding: 0; margin-bottom: 2px; }
  .row { display: flex; gap: 6px; align-items: center; }
  .row input { flex: 1; }
  .add { align-self: flex-start; display: inline-flex; align-items: center; gap: 4px; }
  .two { display: grid; grid-template-columns: 1fr 1fr; gap: var(--space-3); }
  .chips { display: flex; flex-wrap: wrap; gap: 6px; }
  .chip { padding: 4px 10px; border: 1px solid var(--border-default); border-radius: 999px; background: transparent; color: var(--text-primary); font: inherit; font-size: var(--text-sm); cursor: pointer; }
  .chip[aria-pressed="true"] { background: var(--selection-rest); border-color: var(--selection-edge); font-weight: 600; }
  .new-group { display: flex; gap: 6px; }
  .new-group input { flex: 1; }
  .error { margin: 0; color: var(--status-danger); font-size: var(--text-sm); }
  footer { display: flex; align-items: center; justify-content: space-between; gap: var(--space-3); padding: var(--space-3) var(--space-5) var(--space-4); border-top: 1px solid var(--border-subtle); }
  .actions { display: flex; gap: var(--space-2); }
  @media (max-width: 520px) { .two { grid-template-columns: 1fr; } }
</style>
