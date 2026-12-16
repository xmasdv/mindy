<script lang="ts">
  import { untrack } from "svelte";
  import { api } from "#lib/api";
  import { t, type MessageKey } from "#lib/i18n";
  import { userMessage } from "#lib/errors";
  import { contacts } from "#lib/stores/contacts.svelte";
  import { toasts } from "#lib/toast.svelte";
  import { scrollEdge } from "#lib/actions/scroll-edge";
  import type { Contact, LabeledValue, PhotoInput, PostalAddress } from "#lib/ipc-types.generated";
  import type { Address } from "#lib/types";
  import ThemedSelect from "./ThemedSelect.svelte";
  import Modal from "./Modal.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Icon from "./Icon.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";

  // Add or edit one contact. The form works on its own copy; nothing is written until Save.
  // Repeatable rows keep the label of the row they came from (new rows get a default label).
  // `inline`: the form fills the contacts window's detail pane (edit in place); otherwise it is a dialog
  // over the main window. Fields are grouped like the person's record: Contact, Work, Personal, More.
  interface Props {
    contactId: string | null;
    prefill?: Address | null;
    onclose: () => void;
    onsaved?: (contact: Contact) => void;
    inline?: boolean;
  }
  const uid = $props.id();
  let { contactId, prefill = null, onclose, onsaved, inline = false }: Props = $props();

  const original = $derived<Contact | null>(contactId ? (contacts.book.contacts.find((c) => c.id === contactId) ?? null) : null);

  interface Row { label: string; value: string }
  interface AddressRow { label: string; street: string; city: string; region: string; postal: string; country: string }
  interface RelatedRow { label: string; name: string }
  /** The optional fields: each one shows when it is filled, or when the user adds it with "Add field". */
  type Extra = "nickname" | "birthday" | "anniversary" | "department" | "addresses" | "websites" | "handles" | "related";
  const EXTRAS: Extra[] = ["nickname", "birthday", "anniversary", "department", "addresses", "websites", "handles", "related"];
  const EXTRA_LABEL: Record<Extra, MessageKey> = {
    nickname: "contacts.card.nickname",
    birthday: "contacts.card.birthday",
    anniversary: "contacts.card.anniversary",
    department: "contacts.card.department",
    addresses: "contacts.editor.addresses",
    websites: "contacts.card.website",
    handles: "contacts.editor.handles",
    related: "contacts.editor.related",
  };
  // The form's starting values, read once when the editor opens (it then edits its own copy).
  const seed = untrack(() => {
    const addresses: AddressRow[] = (original?.addresses ?? []).map((a) => ({
      label: a.label, street: a.street ?? "", city: a.city ?? "", region: a.region ?? "", postal: a.postalCode ?? "", country: a.country ?? "",
    }));
    const websites: Row[] = (original?.websites ?? []).map((w) => ({ ...w }));
    const handles: Row[] = (original?.handles ?? []).map((h) => ({ ...h }));
    const related: RelatedRow[] = (original?.related ?? []).map((r) => ({ ...r }));
    const filled: Extra[] = [];
    if (original?.nickname) filled.push("nickname");
    if (original?.birthday) filled.push("birthday");
    if (original?.anniversary) filled.push("anniversary");
    if (original?.department) filled.push("department");
    if (addresses.length) filled.push("addresses");
    if (websites.length) filled.push("websites");
    if (handles.length) filled.push("handles");
    if (related.length) filled.push("related");
    const extraEmail =
      original &&
      prefill?.email &&
      !original.emails.some((e) => e.value.trim().toLowerCase() === prefill.email.trim().toLowerCase())
        ? [{ label: "work", value: prefill.email.trim() }]
        : [];
    return {
      displayName: original?.displayName ?? prefill?.name ?? "",
      emails: original ? [...original.emails.map((e) => ({ ...e })), ...extraEmail] : [{ label: "work", value: prefill?.email ?? "" }],
      phones: original?.phones.map((p) => ({ ...p })) ?? [],
      org: original?.org ?? "",
      title: original?.title ?? "",
      notes: original?.notes ?? "",
      groups: [...(original?.groups ?? [])],
      nickname: original?.nickname ?? "",
      department: original?.department ?? "",
      birthday: original?.birthday ?? "",
      anniversary: original?.anniversary ?? "",
      addresses,
      websites,
      handles,
      related,
      filled,
    };
  });
  let displayName = $state(seed.displayName);
  let emails = $state<Row[]>(seed.emails);
  let phones = $state<Row[]>(seed.phones);
  let org = $state(seed.org);
  let title = $state(seed.title);
  let notes = $state(seed.notes);
  let groupIds = $state<string[]>(seed.groups);
  let newGroup = $state("");
  let nickname = $state(seed.nickname);
  let department = $state(seed.department);
  let birthday = $state(seed.birthday);
  let anniversary = $state(seed.anniversary);
  let addressRows = $state<AddressRow[]>(seed.addresses);
  let webRows = $state<Row[]>(seed.websites);
  let handleRows = $state<Row[]>(seed.handles);
  let relatedRows = $state<RelatedRow[]>(seed.related);
  let shown = $state<Extra[]>(seed.filled);
  let addMenu = $state<{ x: number; y: number } | null>(null);
  const addItems = $derived<MenuItem[]>(
    EXTRAS.filter((key) => !shown.includes(key)).map((key) => ({ label: t(EXTRA_LABEL[key]), run: () => reveal(key) })),
  );

  /** Shows an optional field; a list gets one empty row to start with. */
  function reveal(key: Extra) {
    shown = [...shown, key];
    if (key === "addresses" && addressRows.length === 0) addressRows = [{ label: "home", street: "", city: "", region: "", postal: "", country: "" }];
    if (key === "websites" && webRows.length === 0) webRows = [{ label: "work", value: "" }];
    if (key === "handles" && handleRows.length === 0) handleRows = [{ label: "teams", value: "" }];
    if (key === "related" && relatedRows.length === 0) relatedRows = [{ label: "spouse", name: "" }];
  }

  /** Hides an optional field and drops what it held. */
  function hide(key: Extra) {
    shown = shown.filter((k) => k !== key);
    if (key === "nickname") nickname = "";
    if (key === "department") department = "";
    if (key === "birthday") birthday = "";
    if (key === "anniversary") anniversary = "";
    if (key === "addresses") addressRows = [];
    if (key === "websites") webRows = [];
    if (key === "handles") handleRows = [];
    if (key === "related") relatedRows = [];
  }

  /** A date as typed: YYYY-MM-DD, or --MM-DD without a year; a real calendar day. Empty is fine. */
  function validDay(text: string): boolean {
    const value = text.trim();
    if (!value) return true;
    const full = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
    const yearless = /^--(\d{2})-(\d{2})$/.exec(value);
    const m = full ?? yearless;
    if (!m) return false;
    const year = full ? Number(m[1]) : 2000;
    const month = Number(m[full ? 2 : 1]);
    const day = Number(m[full ? 3 : 2]);
    const date = new Date(Date.UTC(year, month - 1, day));
    return date.getUTCMonth() === month - 1 && date.getUTCDate() === day;
  }

  const badBirthday = $derived(!validDay(birthday));
  const badAnniversary = $derived(!validDay(anniversary));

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
  let moreMenuAt = $state<{ x: number; y: number } | null>(null);
  let nameInput = $state<HTMLInputElement>();

  /** The address types the editor offers for e-mail rows; a row with another label keeps it (its own option is added). */
  const EMAIL_TYPES: { value: string; key: MessageKey }[] = [
    { value: "work", key: "contacts.label.work" },
    { value: "home", key: "contacts.label.personal" },
    { value: "other", key: "contacts.label.other" },
  ];

  /** The options of a type picker; a row whose label is not one of the offered types keeps it as its own option. */
  function typeOptions(offered: { value: string; key: MessageKey }[], current: string): { value: string; label: string }[] {
    const options = offered.map((entry) => ({ value: entry.value, label: t(entry.key) }));
    return offered.some((entry) => entry.value === current) ? options : [...options, { value: current, label: current }];
  }

  /** The first address is the principal one: it is what Write and the cards use. Moving a row to the top keeps the rest in order. */
  function makePrincipal(index: number) {
    emails = [emails[index], ...emails.filter((_, j) => j !== index)];
  }

  /** The phone types the editor offers; a row with another label keeps it (its own option is added). */
  const PHONE_TYPES: { value: string; key: MessageKey }[] = [
    { value: "mobile", key: "contacts.label.mobile" },
    { value: "work", key: "contacts.label.work" },
    { value: "home", key: "contacts.label.home" },
    { value: "other", key: "contacts.label.other" },
  ];

  /** What the form would save, minus the timestamp: a change of any of it is an unsaved change. */
  function snapshot(): string {
    return JSON.stringify([displayName, emails, phones, org, title, notes, groupIds, nickname, department, birthday, anniversary, addressRows, webRows, handleRows, relatedRows, photoInput, picked]);
  }
  const baseline = untrack(snapshot);
  const dirty = $derived(snapshot() !== baseline);
  /** The leave the user asked for while the form had unsaved changes; the dialog asks what to do with it. */
  let pendingLeave = $state<(() => void) | null>(null);

  /** Runs `leave` at once, or asks first when the form is dirty. */
  function leaveWith(leave: () => void) {
    if (dirty) pendingLeave = leave;
    else leave();
  }

  /** Cancel, Escape and the dialog's close all leave the form the same way. */
  function requestClose() {
    leaveWith(onclose);
  }

  // The contacts window asks through the store before it selects another contact, opens a new one, or closes.
  $effect(() => {
    contacts.setLeaveGuard(leaveWith);
    return () => contacts.setLeaveGuard(null);
  });

  function onformkeydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      requestClose();
    }
  }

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

  /** The postal address rows that have at least one part; a row with none is not saved. */
  function postalOf(list: AddressRow[]): PostalAddress[] {
    return list
      .map((row) => ({
        label: row.label.trim() || "other",
        street: row.street.trim() || undefined,
        city: row.city.trim() || undefined,
        region: row.region.trim() || undefined,
        postalCode: row.postal.trim() || undefined,
        country: row.country.trim() || undefined,
      }))
      .filter((a) => a.street || a.city || a.region || a.postalCode || a.country);
  }

  function clean(list: Row[], label: string): LabeledValue[] {
    return list.filter((r) => r.value.trim()).map((r) => ({ label: r.label || label, value: r.value.trim() }));
  }

  /** Saves the form. True when the contact was written; the caller decides where the user goes next. */
  async function save(): Promise<boolean> {
    if (badBirthday || badAnniversary) {
      error = t("contacts.editor.badDate");
      return false;
    }
    const websites = webRows.filter((r) => r.value.trim());
    if (websites.some((r) => !/^https?:\/\/\S+$/i.test(r.value.trim()))) {
      error = t("contacts.editor.badWeb");
      return false;
    }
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
      nickname: nickname.trim() || undefined,
      department: department.trim() || undefined,
      birthday: birthday.trim() || undefined,
      anniversary: anniversary.trim() || undefined,
      addresses: postalOf(addressRows),
      websites: clean(webRows, "website").map((w) => ({ ...w, value: w.value.trim() })),
      handles: clean(handleRows, "other"),
      related: relatedRows.filter((r) => r.name.trim()).map((r) => ({ label: r.label.trim() || "other", name: r.name.trim() })),
      hasPhoto: original?.hasPhoto ?? false,
      groups: groupIds,
      source: original?.source ?? { kind: "local" },
      etag: original?.etag ?? null,
      readOnly: original?.readOnly ?? false,
      favorite: original?.favorite ?? false,
      updated: original?.updated ?? new Date().toISOString(),
    };
    if (!contact.displayName && contact.emails.length === 0) {
      error = t("contacts.editor.needName");
      nameInput?.focus();
      return false;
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
      return true;
    } catch (e) {
      error = userMessage(e);
      return false;
    } finally {
      busy = false;
    }
  }

  /** The form's submit: saves, then closes. */
  async function submit() {
    if (await save()) onclose();
  }

  /** The dialog's Save: saves, then carries out the leave the user asked for (if the save failed, nothing leaves). */
  async function saveThenLeave() {
    const leave = pendingLeave;
    if (!leave) return;
    pendingLeave = null;
    if (await save()) leave();
  }

  /** The dialog's Discard: drops the edits and carries out the leave. */
  function discardThenLeave() {
    const leave = pendingLeave;
    pendingLeave = null;
    leave?.();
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

{#snippet fields()}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -- Escape leaves the form, as it closes the dialog -->
  <form class={["editor", inline && "inline"]} onsubmit={(e) => { e.preventDefault(); void submit(); }} onkeydown={inline ? onformkeydown : undefined}>
    <header class="head">
      <h2 id="{uid}-title">{original ? t("contacts.editor.editTitle") : t("contacts.editor.newTitle")}</h2>
      {#if original && !original.readOnly}
        <button class="icon-btn" type="button" aria-label={t("contacts.action.more")} title={t("contacts.action.more")} aria-haspopup="menu" disabled={busy} onclick={(e) => (moreMenuAt = { x: e.clientX, y: e.clientY })}><Icon name="more" size={16} /></button>
      {/if}
    </header>

    <div class="body" use:scrollEdge>
      <section class="identity">
        <div class="photo">
          <span class="avatar" aria-hidden="true">{#if preview}<img src={preview} alt="" />{:else}<Icon name="user" size={26} />{/if}</span>
          <div class="photo-actions">
            <button class="btn small" type="button" disabled={busy} onclick={choosePhoto}>{t("contacts.editor.choosePhoto")}</button>
            {#if preview}<button class="btn small quiet" type="button" disabled={busy} onclick={removePhoto}>{t("contacts.editor.removePhoto")}</button>{/if}
          </div>
        </div>
        <label class="field">
          <span>{t("contacts.editor.name")}</span>
          <!-- svelte-ignore a11y_autofocus -- a new contact starts at its name; the dialog or the pane focuses this field -->
          <input bind:this={nameInput} bind:value={displayName} autocomplete="off" autofocus />
        </label>
      </section>

      <section class="group" aria-labelledby="{uid}-g-contact">
        <h3 id="{uid}-g-contact"><Icon name="card" size={14} /> {t("contacts.section.contact")}</h3>
        <fieldset class="rows">
          <legend class="sr-only">{t("contacts.editor.emails")}</legend>
          {#each emails as row, i (i)}
            <div class="row">
              <ThemedSelect class="type" variant="field" label={t("contacts.editor.emailType", { n: i + 1 })} value={row.label} options={typeOptions(EMAIL_TYPES, row.label)} onchange={(v) => (row.label = v)} />
              <input type="email" bind:value={row.value} aria-label={t("contacts.editor.emailN", { n: i + 1 })} placeholder={t("contacts.editor.emails")} autocomplete="off" spellcheck="false" />
              <span class="slot">
                {#if i === 0}
                  <span class="principal">{t("contacts.editor.principal")}</span>
                {:else}
                  <button class="btn small quiet" type="button" onclick={() => makePrincipal(i)}>{t("contacts.editor.makePrincipal")}</button>
                {/if}
              </span>
              <button class="icon-btn" type="button" aria-label={t("contacts.editor.removeRow")} onclick={() => (emails = emails.filter((_, j) => j !== i))}><Icon name="x" size={14} /></button>
            </div>
          {/each}
          <button class="btn small quiet add" type="button" onclick={() => addRow(emails, "work")}><Icon name="plus" size={14} /> {t("contacts.editor.addEmail")}</button>
        </fieldset>
        <fieldset class="rows">
          <legend class="sr-only">{t("contacts.editor.phones")}</legend>
          {#each phones as row, i (i)}
            <div class="row">
              <ThemedSelect class="type" variant="field" label={t("contacts.editor.phoneType", { n: i + 1 })} value={row.label} options={typeOptions(PHONE_TYPES, row.label)} onchange={(v) => (row.label = v)} />
              <input type="tel" bind:value={row.value} aria-label={t("contacts.editor.phoneN", { n: i + 1 })} placeholder={t("contacts.editor.phones")} autocomplete="off" />
              <button class="icon-btn" type="button" aria-label={t("contacts.editor.removeRow")} onclick={() => (phones = phones.filter((_, j) => j !== i))}><Icon name="x" size={14} /></button>
            </div>
          {/each}
          <button class="btn small quiet add" type="button" onclick={() => addRow(phones, "mobile")}><Icon name="plus" size={14} /> {t("contacts.editor.addPhone")}</button>
        </fieldset>
      </section>

      <section class="group" aria-labelledby="{uid}-g-work">
        <h3 id="{uid}-g-work"><Icon name="briefcase" size={14} /> {t("contacts.section.work")}</h3>
        <div class="two">
          <label class="field"><span>{t("contacts.editor.org")}</span><input bind:value={org} autocomplete="off" /></label>
          <label class="field"><span>{t("contacts.editor.title")}</span><input bind:value={title} autocomplete="off" /></label>
        </div>
        {#if shown.includes("department")}
          <label class="field"><span>{t("contacts.card.department")}</span><input bind:value={department} autocomplete="off" /></label>
        {/if}
      </section>

      {#if shown.includes("nickname") || shown.includes("birthday") || shown.includes("anniversary") || shown.includes("addresses")}
        <section class="group" aria-labelledby="{uid}-g-personal">
          <h3 id="{uid}-g-personal"><Icon name="cake" size={14} /> {t("contacts.section.personal")}</h3>
          {#if shown.includes("nickname")}
            <label class="field"><span>{t("contacts.card.nickname")}</span><input bind:value={nickname} autocomplete="off" /></label>
          {/if}
          {#if shown.includes("birthday") || shown.includes("anniversary")}
            <div class="two">
              {#if shown.includes("birthday")}
                <label class="field">
                  <span>{t("contacts.card.birthday")}</span>
                  <input bind:value={birthday} placeholder="1990-05-14" autocomplete="off" aria-invalid={badBirthday} aria-describedby="{uid}-dates" />
                </label>
              {/if}
              {#if shown.includes("anniversary")}
                <label class="field">
                  <span>{t("contacts.card.anniversary")}</span>
                  <input bind:value={anniversary} placeholder="--02-29" autocomplete="off" aria-invalid={badAnniversary} aria-describedby="{uid}-dates" />
                </label>
              {/if}
            </div>
            <p id="{uid}-dates" class={["hint", (badBirthday || badAnniversary) && "error"]}>{badBirthday || badAnniversary ? t("contacts.editor.badDate") : t("contacts.editor.dateHint")}</p>
          {/if}
          {#if shown.includes("addresses")}
            <fieldset class="rows">
              <legend>{t("contacts.editor.addresses")}</legend>
              {#each addressRows as row, i (i)}
                <div class="address">
                  <input bind:value={row.label} aria-label={t("contacts.editor.label")} placeholder={t("contacts.editor.label")} />
                  <input bind:value={row.street} placeholder={t("contacts.editor.street")} aria-label={t("contacts.editor.street")} />
                  <div class="two">
                    <input bind:value={row.city} placeholder={t("contacts.editor.city")} aria-label={t("contacts.editor.city")} />
                    <input bind:value={row.region} placeholder={t("contacts.editor.region")} aria-label={t("contacts.editor.region")} />
                  </div>
                  <div class="two">
                    <input bind:value={row.postal} placeholder={t("contacts.editor.postalCode")} aria-label={t("contacts.editor.postalCode")} />
                    <input bind:value={row.country} placeholder={t("contacts.editor.country")} aria-label={t("contacts.editor.country")} />
                  </div>
                  <button class="icon-btn" type="button" aria-label={t("contacts.editor.removeRow")} onclick={() => (addressRows = addressRows.filter((_, j) => j !== i))}><Icon name="x" size={14} /></button>
                </div>
              {/each}
              <button class="btn small quiet add" type="button" onclick={() => (addressRows = [...addressRows, { label: "work", street: "", city: "", region: "", postal: "", country: "" }])}><Icon name="plus" size={14} /> {t("contacts.editor.addMore")}</button>
            </fieldset>
          {/if}
        </section>
      {/if}

      <section class="group" aria-labelledby="{uid}-g-more">
        <h3 id="{uid}-g-more"><Icon name="more" size={14} /> {t("contacts.section.more")}</h3>
        {#if shown.includes("websites")}
          <fieldset class="rows">
            <legend>{t("contacts.card.website")}</legend>
            {#each webRows as row, i (i)}
              <div class="row">
                <input type="url" bind:value={row.value} aria-label={t("contacts.card.website")} placeholder="https://" autocomplete="off" spellcheck="false" />
                <button class="icon-btn" type="button" aria-label={t("contacts.editor.removeRow")} onclick={() => (webRows = webRows.filter((_, j) => j !== i))}><Icon name="x" size={14} /></button>
              </div>
            {/each}
            <button class="btn small quiet add" type="button" onclick={() => (webRows = [...webRows, { label: "work", value: "" }])}><Icon name="plus" size={14} /> {t("contacts.editor.addMore")}</button>
          </fieldset>
        {/if}
        {#if shown.includes("handles")}
          <fieldset class="rows">
            <legend>{t("contacts.editor.handles")}</legend>
            {#each handleRows as row, i (i)}
              <div class="two">
                <input bind:value={row.label} aria-label={t("contacts.editor.service")} placeholder={t("contacts.editor.service")} autocomplete="off" />
                <div class="row">
                  <input bind:value={row.value} aria-label={t("contacts.editor.account")} placeholder={t("contacts.editor.account")} autocomplete="off" spellcheck="false" />
                  <button class="icon-btn" type="button" aria-label={t("contacts.editor.removeRow")} onclick={() => (handleRows = handleRows.filter((_, j) => j !== i))}><Icon name="x" size={14} /></button>
                </div>
              </div>
            {/each}
            <button class="btn small quiet add" type="button" onclick={() => (handleRows = [...handleRows, { label: "teams", value: "" }])}><Icon name="plus" size={14} /> {t("contacts.editor.addMore")}</button>
          </fieldset>
        {/if}
        {#if shown.includes("related")}
          <fieldset class="rows">
            <legend>{t("contacts.editor.related")}</legend>
            {#each relatedRows as row, i (i)}
              <div class="two">
                <input bind:value={row.label} aria-label={t("contacts.editor.relation")} placeholder={t("contacts.editor.relation")} autocomplete="off" />
                <div class="row">
                  <input bind:value={row.name} aria-label={t("contacts.editor.name")} placeholder={t("contacts.editor.name")} autocomplete="off" />
                  <button class="icon-btn" type="button" aria-label={t("contacts.editor.removeRow")} onclick={() => (relatedRows = relatedRows.filter((_, j) => j !== i))}><Icon name="x" size={14} /></button>
                </div>
              </div>
            {/each}
            <button class="btn small quiet add" type="button" onclick={() => (relatedRows = [...relatedRows, { label: "friend", name: "" }])}><Icon name="plus" size={14} /> {t("contacts.editor.addMore")}</button>
          </fieldset>
        {/if}
        <label class="field"><span>{t("contacts.editor.notes")}</span><textarea bind:value={notes} rows="3"></textarea></label>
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
      </section>

      {#if addItems.length || shown.length}
        <div class="optional">
          {#if addItems.length}
            <button class="btn small quiet add-field" type="button" onclick={(e) => (addMenu = { x: e.clientX, y: e.clientY })}><Icon name="plus" size={14} /> {t("contacts.editor.addField")}</button>
          {/if}
          {#each shown as key (key)}
            <button class="btn small quiet hide" type="button" onclick={() => hide(key)}>{t("contacts.editor.removeField", { field: t(EXTRA_LABEL[key]) })}</button>
          {/each}
        </div>
      {/if}

      {#if error}<p class="error" role="alert">{error}</p>{/if}
    </div>

    <footer>
      <button class="btn" type="button" disabled={busy} onclick={requestClose}>{t("common.cancel")}</button>
      <button class="btn primary" type="submit" disabled={busy}>{t("common.save")}</button>
    </footer>
  </form>
{/snippet}

{#if inline}
  {@render fields()}
{:else}
  <Modal labelledby="{uid}-title" width="560px" onrequestclose={requestClose}>
    {@render fields()}
  </Modal>
{/if}

{#if pendingLeave}
  <Modal labelledby="{uid}-unsaved" describedby="{uid}-unsaved-body" role="alertdialog" width="420px" onrequestclose={() => (pendingLeave = null)}>
    <div class="unsaved">
      <h2 id="{uid}-unsaved">{t("contacts.unsaved.title")}</h2>
      <p id="{uid}-unsaved-body">{t("contacts.unsaved.body")}</p>
      <footer>
        <button class="btn" type="button" disabled={busy} onclick={() => (pendingLeave = null)}>{t("common.cancel")}</button>
        <button class="btn" type="button" disabled={busy} onclick={discardThenLeave}>{t("contacts.unsaved.discard")}</button>
        <button class="btn primary" type="button" disabled={busy} onclick={() => void saveThenLeave()}>{t("common.save")}</button>
      </footer>
    </div>
  </Modal>
{/if}

{#if addMenu}
  <Menu x={addMenu.x} y={addMenu.y} label={t("contacts.editor.addField")} items={addItems} onclose={() => (addMenu = null)} />
{/if}

{#if moreMenuAt}
  <Menu x={moreMenuAt.x} y={moreMenuAt.y} label={t("contacts.action.more")} items={[{ label: t("contacts.editor.delete"), icon: "trash", danger: true, run: () => (confirmingDelete = true) }]} onclose={() => (moreMenuAt = null)} />
{/if}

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
  .editor { display: flex; flex-direction: column; min-height: 0; max-height: min(720px, calc(100vh - 80px)); color: var(--text-primary); }
  .editor.inline { height: 100%; max-height: none; }
  .head { display: flex; align-items: center; justify-content: space-between; gap: var(--space-2); padding: var(--space-4) var(--space-5) var(--space-2); }
  h2 { margin: 0; font-size: var(--text-xl); font-weight: 600; letter-spacing: -0.01em; }
  /* The body scrolls above the footer; the bottom padding clears the shared fade so the last row stays readable. */
  .body { flex: 1; min-height: 0; overflow-y: auto; display: flex; flex-direction: column; gap: var(--space-4); padding: var(--space-2) var(--space-5) var(--space-5); --scroll-fade-bg: var(--surface-overlay); --scroll-fade-inset-x: var(--space-5); }
  .identity { display: flex; flex-direction: column; gap: var(--space-3); }
  .photo { display: flex; align-items: center; gap: var(--space-3); }
  .avatar { flex: none; display: grid; place-items: center; overflow: hidden; width: 56px; height: 56px; border-radius: 50%; background: var(--surface-sunken); color: var(--text-secondary); }
  .avatar img { width: 100%; height: 100%; object-fit: cover; }
  .photo-actions { display: flex; flex-wrap: wrap; gap: var(--space-2); }
  .group { display: flex; flex-direction: column; gap: var(--space-2); padding-top: var(--space-3); border-top: 1px solid var(--border-subtle); }
  .group h3 { display: flex; align-items: center; gap: 6px; margin: 0 0 2px; font-size: var(--text-xs); font-weight: 600; letter-spacing: 0.04em; text-transform: uppercase; color: var(--text-secondary); }
  .field { display: flex; flex-direction: column; gap: 4px; min-width: 0; font-size: var(--text-sm); }
  .field span, legend { color: var(--text-secondary); }
  input, textarea { width: 100%; box-sizing: border-box; padding: 7px 10px; border: 1px solid var(--border-default); border-radius: var(--radius-sm); background: var(--surface-base); color: var(--text-primary); font: inherit; transition: border-color var(--dur-fast) var(--ease); }
  input:focus-visible, textarea:focus-visible { outline: none; border-color: var(--border-focus); }
  textarea { resize: vertical; }
  fieldset { border: 0; margin: 0; padding: 0; min-width: 0; display: flex; flex-direction: column; gap: 6px; font-size: var(--text-sm); }
  legend { padding: 0; margin-bottom: 2px; }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
  .row { display: flex; gap: 6px; align-items: center; }
  .row input { flex: 1; }
  .row > :global(.type) { flex: none; width: 9.5rem; }
  .slot { flex: none; display: flex; justify-content: flex-start; min-width: 8.5rem; }
  .principal { flex: none; padding: 2px 8px; border-radius: 999px; background: var(--selection-rest); color: var(--text-primary); font-size: var(--text-xs); font-weight: 600; }
  .unsaved { display: flex; flex-direction: column; gap: var(--space-3); padding: var(--space-5); }
  .unsaved h2 { margin: 0; font-size: var(--text-lg); color: var(--text-primary); }
  .unsaved p { margin: 0; font-size: var(--text-sm); color: var(--text-secondary); }
  .unsaved footer { border-top: 0; padding: var(--space-2) 0 0; background: transparent; }
  .address { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 6px; align-items: center; }
  .address > input { min-width: 0; }
  .address .two { grid-column: 1 / -1; }
  .address > .icon-btn { grid-column: 2; grid-row: 1; }
  /* Quiet buttons keep their text on the field's left edge, not inside the button padding. */
  .add { align-self: flex-start; display: inline-flex; align-items: center; gap: 4px; padding-inline: 0; }
  .two { display: grid; grid-template-columns: 1fr 1fr; gap: var(--space-3); }
  .hint { margin: 0; font-size: var(--text-sm); color: var(--text-secondary); }
  .hint.error, .error { color: var(--status-danger); }
  .error { margin: 0; font-size: var(--text-sm); }
  .optional { display: flex; flex-wrap: wrap; gap: var(--space-2); }
  .hide, .add-field { align-self: flex-start; }
  .chips { display: flex; flex-wrap: wrap; gap: 6px; }
  .chip { padding: 4px 10px; border: 1px solid var(--border-default); border-radius: var(--radius-pill); background: transparent; color: var(--text-primary); font: inherit; font-size: var(--text-sm); cursor: pointer; transition: background var(--dur-fast) var(--ease); }
  .chip[aria-pressed="true"] { background: var(--selection-rest); border-color: var(--selection-edge); font-weight: 600; }
  .new-group { display: flex; gap: 6px; }
  .new-group input { flex: 1; }
  /* Save and Cancel stay at the bottom of the pane, whatever the scroll position. */
  footer { display: flex; align-items: center; justify-content: flex-end; gap: var(--space-2); padding: var(--space-3) var(--space-5) var(--space-4); border-top: 1px solid var(--border-subtle); background: var(--surface-base); }
  .inline footer { position: sticky; bottom: 0; }
  @media (max-width: 520px) { .two { grid-template-columns: 1fr; } }
  @media (prefers-reduced-motion: reduce) { input, .chip { transition: none; } }
</style>
