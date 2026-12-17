<script lang="ts">
  import { t, tp } from "#lib/i18n";
  import { mail } from "#lib/store.svelte";
  import { currentLocale } from "#lib/locale.svelte";
  import { cardActions, type CardAction, type PhoneEntry } from "#lib/contacts/actions";
  import { displayPhone, normalizePhone, telUrl, whatsappUrl } from "#lib/contacts/phone";
  import { nextOccurrence, dateOf } from "#lib/contacts/dates";
  import { copyText } from "#lib/contacts/copy";
  import { sendContactsAction } from "#lib/contacts/window-bridge";
  import { openCallLink, openExternal } from "#lib/api";
  import { contacts } from "#lib/stores/contacts.svelte";
  import { toasts } from "#lib/toast.svelte";
  import { userMessage } from "#lib/errors";
  import type { Contact } from "#lib/ipc-types.generated";
  import type { Address } from "#lib/types";
  import Avatar from "./Avatar.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Icon from "./Icon.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";

  // One person in full: the hero (photo, name, role, favourite), the actions that apply as round buttons,
  // then the fields in four groups (Contact, Work, Personal, More) and the latest mail from them.
  // Used in the contacts window (`remote`: writing and searching go to the main window) and in the floating
  // card's "full record" view. Editing happens in the same pane (the window swaps in ContactEditor).
  export interface RecentMail {
    id: string;
    subject: string;
    date: string | null;
    open: () => void;
  }
  interface Props {
    address: Address | null;
    contact: Contact | null;
    remote?: boolean;
    /** The latest messages from this person; null while they load. */
    recent?: RecentMail[] | null;
    /** Runs after an action that leaves the card, so a floating card can close. */
    onaction?: () => void;
  }
  let { address, contact, remote = false, recent = null, onaction }: Props = $props();

  const primary = $derived(address?.email ? address : null);
  const name = $derived(contact?.displayName || address?.name || address?.email || "");
  const country = $derived(contacts.settings.defaultCountry);
  const actions = $derived(cardActions({ address: primary, contact, country }));
  const favorite = $derived(contact ? contacts.isFavorite(contact.id) : false);
  const callable = $derived(actions.find((a): a is Extract<CardAction, { kind: "call" }> => a.kind === "call")?.phones ?? []);
  const whatsappable = $derived(actions.find((a): a is Extract<CardAction, { kind: "whatsapp" }> => a.kind === "whatsapp")?.phones ?? []);
  const teams = $derived(actions.find((a): a is Extract<CardAction, { kind: "teams" }> => a.kind === "teams") ?? null);
  const meet = $derived(actions.find((a): a is Extract<CardAction, { kind: "meet" }> => a.kind === "meet") ?? null);

  /** The tel: and WhatsApp links of a typed phone; null when it is not a number. */
  const normalizedCall = (raw: string): string | null => {
    const e164 = normalizePhone(raw, country);
    return e164 ? telUrl(e164) : null;
  };
  const normalizedWhatsapp = (raw: string): string | null => {
    const e164 = normalizePhone(raw, country);
    return e164 ? whatsappUrl(e164) : null;
  };

  let menu = $state<{ x: number; y: number; items: MenuItem[]; label: string } | null>(null);
  let confirmingDelete = $state(false);
  let deleting = $state(false);
  let confirmingExport = $state(false);
  let exporting = $state(false);

  /** Stored labels that have a name in the app; any other label is shown as typed. */
  const LABELS: Record<string, string> = {
    work: "contacts.label.work",
    home: "contacts.label.home",
    mobile: "contacts.label.mobile",
    cell: "contacts.label.mobile",
    other: "contacts.label.other",
  };
  function labelOf(label: string): string {
    const key = LABELS[label.trim().toLowerCase()];
    return key ? t(key as Parameters<typeof t>[0]) : label;
  }

  /** The birthday line: the day, then the countdown ("9 de marzo · cumple en 12 días"). */
  const birthday = $derived.by(() => {
    if (!contact?.birthday) return null;
    const today = new Date();
    const next = nextOccurrence(contact.birthday, today);
    const day = dateOf(contact.birthday);
    if (!next || !day) return { text: contact.birthday, soon: false };
    const date = day.toLocaleDateString(currentLocale(), { day: "numeric", month: "long" });
    if (next.days === 0) return { text: `${date} · ${t("contacts.birthday.today")}`, soon: true };
    if (next.days === 1) return { text: `${date} · ${t("contacts.birthday.tomorrow")}`, soon: true };
    return { text: `${date} · ${tp("contacts.birthday.in", next.days)}`, soon: next.days <= 7 };
  });

  /** A stored day in full ("14 de mayo de 1990", or "14 de mayo" without a year). */
  function dayLabel(value: string): string {
    const day = dateOf(value);
    if (!day) return value;
    const full = /^\d{4}-/.test(value.trim());
    return day.toLocaleDateString(currentLocale(), full ? { dateStyle: "long" } : { day: "numeric", month: "long" });
  }

  /** Names for the messaging services Mindy knows; any other label is shown as typed. */
  const SERVICE_NAMES: Record<string, string> = { teams: "contacts.handle.teams", skype: "contacts.handle.skype" };

  function openMenu(event: MouseEvent, items: MenuItem[], label = name) {
    menu = { x: event.clientX, y: event.clientY, items, label };
  }

  function done() {
    onaction?.();
  }

  /** A new message to the person, in the open account (main window), or handed to the main window (contacts window). */
  function write() {
    if (primary) writeTo(primary);
  }

  /** A new message to one address of the person: a standalone compose window (or handed to the main window). */
  function writeTo(to: Address) {
    if (remote) {
      sendContactsAction({ kind: "write", address: to });
    } else {
      mail.composeTo(to);
    }
    done();
  }

  /** Every address of the person, principal first: the ▾ next to Write lists them when there is more than one. */
  function chooseWriteAddress(event: MouseEvent) {
    const to = (email: string): Address => ({ name: contact?.displayName ?? name, email });
    openMenu(event, (contact?.emails ?? []).map((e) => ({ label: `${labelOf(e.label)}: ${e.value}`, run: () => writeTo(to(e.value)) })), t("contacts.card.write"));
  }

  function searchMail() {
    if (!primary) return;
    if (remote) sendContactsAction({ kind: "searchMail", address: primary });
    else mail.search(primary.email);
    done();
  }

  function addContact() {
    if (!primary) return;
    contacts.openEditor(null, primary);
    done();
  }

  function editContact() {
    if (!contact) return;
    contacts.openEditor(contact.id);
    done();
  }

  function toggleFavorite() {
    if (contact) void contacts.toggleFavorite(contact.id);
  }

  async function exportOne() {
    if (!contact) return;
    exporting = true;
    try {
      const result = await contacts.exportVcf([contact.id], "4.0");
      if (result) toasts.success(tp("contacts.export.done", result.written));
      confirmingExport = false;
    } catch (e) {
      toasts.error(t("contacts.export.failed", { reason: userMessage(e) }));
    } finally {
      exporting = false;
    }
  }

  async function deleteOne() {
    if (!contact) return;
    deleting = true;
    try {
      await contacts.remove([contact.id]);
      toasts.success(t("contacts.editor.deleted"));
      confirmingDelete = false;
      done();
    } catch (e) {
      toasts.error(userMessage(e));
    } finally {
      deleting = false;
    }
  }

  /** The phone's call or chat link, opened directly when there is one number and from a menu when there are more. */
  function callPhones(event: MouseEvent, list: PhoneEntry[]) {
    const dial = (phone: PhoneEntry) => () => void openCallLink(phone.tel ?? "");
    if (list.length === 1) dial(list[0])();
    else openMenu(event, list.map((phone) => ({ label: `${labelOf(phone.label)}: ${displayPhone(phone.typed, country)}`, run: dial(phone) })), t("contacts.action.call"));
  }

  function whatsappPhones(event: MouseEvent, list: PhoneEntry[]) {
    const open = (phone: PhoneEntry) => () => void openExternal(phone.whatsapp ?? "");
    if (list.length === 1) open(list[0])();
    else openMenu(event, list.map((phone) => ({ label: `${labelOf(phone.label)}: ${displayPhone(phone.typed, country)}`, run: open(phone) })), t("contacts.action.whatsapp"));
  }

  function videoMenu(event: MouseEvent) {
    const items: MenuItem[] = [];
    if (teams) {
      items.push({ label: t("contacts.card.teamsChat"), run: () => void openExternal(teams.chat) });
      items.push({ label: t("contacts.card.teamsCall"), run: () => void openExternal(teams.call) });
    }
    if (meet) items.push({ label: t("contacts.card.meet"), run: () => void openExternal(meet.href) });
    if (items.length) openMenu(event, items, t("contacts.action.video"));
  }

  function moreMenu(event: MouseEvent) {
    const items: MenuItem[] = [];
    if (contact && !contact.readOnly) items.push({ label: t("contacts.card.edit"), icon: "edit", run: editContact });
    if (!contact && primary) items.push({ label: t("contacts.card.add"), icon: "plus", run: addContact });
    if (contact) items.push({ label: t("contacts.export.vcard"), icon: "download", run: () => (confirmingExport = true) });
    if (primary) items.push({ label: t("contacts.card.searchMail"), icon: "search", run: searchMail });
    if (contact && !contact.readOnly) items.push({ label: t("contacts.editor.delete"), icon: "trash", danger: true, separator: true, run: () => (confirmingDelete = true) });
    if (items.length) openMenu(event, items, t("contacts.action.more"));
  }

  /** The person's fields that are filled, grouped. Empty groups are not shown at all. */
  const work = $derived.by(() => {
    const rows: { icon: string; label: string; value: string }[] = [];
    if (!contact) return rows;
    if (contact.org) rows.push({ icon: "building", label: t("contacts.card.org"), value: contact.org });
    if (contact.title) rows.push({ icon: "briefcase", label: t("contacts.card.title"), value: contact.title });
    if (contact.department) rows.push({ icon: "users", label: t("contacts.card.department"), value: contact.department });
    return rows;
  });

  const more = $derived.by(() => {
    const rows: { icon: string; label: string; value: string }[] = [];
    const c = contact;
    if (!c) return rows;
    for (const item of c.addresses ?? []) {
      const lines = [item.street, [item.postalCode, item.city].filter(Boolean).join(" "), item.region, item.country].filter(Boolean);
      rows.push({ icon: "pin", label: t("contacts.card.address", { label: labelOf(item.label) }), value: lines.join(", ") });
    }
    for (const item of c.websites ?? []) rows.push({ icon: "link", label: t("contacts.card.website"), value: item.value });
    for (const item of c.handles ?? []) {
      const service = SERVICE_NAMES[item.label.toLowerCase()];
      rows.push({ icon: "globe", label: service ? t("contacts.card.handle", { label: t(service as Parameters<typeof t>[0]) }) : t("contacts.card.handle", { label: item.label }), value: item.value });
    }
    for (const item of c.related ?? []) rows.push({ icon: "heart", label: t("contacts.card.related", { label: labelOf(item.label) }), value: item.name });
    return rows;
  });
</script>

<article class="detail" aria-label={name || t("contacts.card.unnamed")}>
  <header class="hero">
    <Avatar {name} email={primary?.email ?? ""} size={88} {contact} />
    <div class="who">
      <h2>{name || t("contacts.card.unnamed")}</h2>
      {#if contact?.title || contact?.org}
        <p class="role">{[contact.title, contact.org].filter(Boolean).join(" · ")}</p>
      {/if}
      {#if contact?.nickname}<p class="nick">“{contact.nickname}”</p>{/if}
    </div>
    {#if contact}
      <button class={["fav", favorite && "on"]} type="button" aria-pressed={favorite} aria-label={favorite ? t("contacts.favorite.remove") : t("contacts.favorite.add")} title={favorite ? t("contacts.favorite.remove") : t("contacts.favorite.add")} onclick={toggleFavorite}>
        <Icon name="star" size={18} filled={favorite} />
      </button>
    {/if}
  </header>

  {#if primary || contact}
    <div class="bar" role="toolbar" aria-label={t("contacts.card.actions")}>
      {#if primary}
        <button class="btn primary write" type="button" onclick={write}><Icon name="compose" size={16} /> {t("contacts.card.write")}</button>
        {#if contact && contact.emails.length > 1}
          <button class="btn primary write-more" type="button" aria-haspopup="menu" aria-label={t("contacts.card.writeTo.choose")} title={t("contacts.card.writeTo.choose")} onclick={chooseWriteAddress}><Icon name="chevronDown" size={14} /></button>
        {/if}
      {/if}
      {#if callable.length}
        <button class="round" type="button" aria-label={t("contacts.action.call")} title={t("contacts.action.call")} onclick={(e) => callPhones(e, callable)}><Icon name="phone" size={18} /></button>
      {/if}
      {#if teams || meet}
        <button class="round" type="button" aria-label={t("contacts.action.video")} title={t("contacts.action.video")} aria-haspopup="menu" onclick={videoMenu}><Icon name="video" size={18} /></button>
      {/if}
      {#if whatsappable.length}
        <button class="round" type="button" aria-label={t("contacts.action.whatsapp")} title={t("contacts.action.whatsapp")} onclick={(e) => whatsappPhones(e, whatsappable)}><Icon name="whatsapp" size={18} /></button>
      {/if}
      <button class="round" type="button" aria-label={t("contacts.action.more")} title={t("contacts.action.more")} aria-haspopup="menu" onclick={moreMenu}><Icon name="more" size={18} /></button>
    </div>
  {/if}

  {#if !contact && address}<p class="hint"><Icon name="info" size={14} /> {t("contacts.card.notInBook")}</p>{/if}

  {#if contact}
    <section class="group" aria-labelledby="g-contact">
      <h3 id="g-contact"><Icon name="card" size={14} /> {t("contacts.section.contact")}</h3>
      {#each contact.emails as email, i (i)}
        {@render field(labelOf(email.label), email.value, { copy: true, write: { name: contact.displayName, email: email.value }, principal: i === 0 && contact.emails.length > 1 })}
      {/each}
      {#each contact.phones as phone, i (i)}
        {@render field(labelOf(phone.label), displayPhone(phone.value, country), { copy: true, copyValue: phone.value, call: normalizedCall(phone.value), whatsapp: normalizedWhatsapp(phone.value) })}
      {/each}
    </section>
  {/if}

  {#if work.length}
    <section class="group" aria-labelledby="g-work">
      <h3 id="g-work"><Icon name="briefcase" size={14} /> {t("contacts.section.work")}</h3>
      {#each work as row, i (i)}{@render field(row.label, row.value, { copy: true })}{/each}
    </section>
  {/if}

  {#if contact && (birthday || contact.nickname || contact.anniversary || (contact.addresses ?? []).length)}
    <section class="group" aria-labelledby="g-personal">
      <h3 id="g-personal"><Icon name="cake" size={14} /> {t("contacts.section.personal")}</h3>
      {#if contact.nickname}{@render field(t("contacts.card.nickname"), contact.nickname, { copy: true })}{/if}
      {#if birthday}{@render field(t("contacts.card.birthday"), birthday.text, { soon: birthday.soon })}{/if}
      {#if contact.anniversary}{@render field(t("contacts.card.anniversary"), dayLabel(contact.anniversary), {})}{/if}
    </section>
  {/if}

  {#if more.length || contact?.notes}
    <section class="group" aria-labelledby="g-more">
      <h3 id="g-more"><Icon name="more" size={14} /> {t("contacts.section.more")}</h3>
      {#each more as row, i (i)}{@render field(row.label, row.value, { copy: true })}{/each}
      {#if contact?.notes}{@render field(t("contacts.card.notes"), contact.notes, { note: true })}{/if}
    </section>
  {/if}

  {#if primary}
    <section class="group recent" aria-labelledby="g-recent">
      <h3 id="g-recent"><Icon name="mail" size={14} /> {t("contacts.section.recent")}</h3>
      {#if recent === null}
        <div class="skeleton-rows" aria-hidden="true"><span></span><span></span></div>
      {:else if recent.length === 0}
        <p class="none">{t("contacts.recent.none")}</p>
      {:else}
        <ul class="mails">
          {#each recent as item, i (`${item.id}:${i}`)}
            <li><button type="button" class="mail" onclick={() => item.open()}>
              <span class="subject">{item.subject || t("message.noSubject")}</span>
              {#if item.date}<span class="date">{new Date(item.date).toLocaleDateString(currentLocale(), { day: "numeric", month: "short" })}</span>{/if}
            </button></li>
          {/each}
        </ul>
      {/if}
      {#if primary}
        <button class="link" type="button" onclick={searchMail}>{t("contacts.card.searchMail")} <Icon name="chevronRight" size={14} /></button>
      {/if}
    </section>
  {/if}

  {#if !primary && !contact}
    <p class="none">{t("contacts.card.noAddress")}</p>
  {/if}
</article>

{#snippet field(label: string, value: string, opts: { copy?: boolean; copyValue?: string; write?: Address; principal?: boolean; call?: string | null; whatsapp?: string | null; soon?: boolean; note?: boolean })}
  <div class={["field", opts.note && "note"]}>
    <span class="k">{label}{#if opts.principal} <span class="badge">{t("contacts.editor.principal")}</span>{/if}</span>
    <div class="v">
      <span class={["value", opts.soon && "soon"]}>{value}</span>
      <span class="tools">
        {#if opts.copy}<button class="tool" type="button" aria-label={`${t("contacts.copy")}: ${value}`} title={t("contacts.copy")} onclick={() => void copyText(opts.copyValue ?? value)}><Icon name="copy" size={14} /></button>{/if}
        {#if opts.write}<button class="tool" type="button" aria-label={t("contacts.card.writeTo", { address: value })} title={t("contacts.card.writeTo.this")} onclick={() => writeTo(opts.write ?? { name: null, email: value })}><Icon name="compose" size={14} /></button>{/if}
        {#if opts.call}<button class="tool" type="button" aria-label={t("contacts.action.call")} title={t("contacts.action.call")} onclick={() => void openCallLink(opts.call ?? "")}><Icon name="phone" size={14} /></button>{/if}
        {#if opts.whatsapp}<button class="tool" type="button" aria-label={t("contacts.action.whatsapp")} title={t("contacts.action.whatsapp")} onclick={() => void openExternal(opts.whatsapp ?? "")}><Icon name="whatsapp" size={14} /></button>{/if}
      </span>
    </div>
  </div>
{/snippet}

{#if menu}
  <Menu x={menu.x} y={menu.y} label={menu.label} items={menu.items} onclose={() => (menu = null)} />
{/if}

{#if confirmingExport && contact}
  <ConfirmDialog
    title={t("contacts.export.vcard")}
    message={t("contacts.export.hint")}
    confirmLabel={t("contacts.export.vcard")}
    busy={exporting}
    onconfirm={exportOne}
    oncancel={() => (confirmingExport = false)}
  />
{/if}

{#if confirmingDelete && contact}
  <ConfirmDialog
    title={t("contacts.editor.deleteTitle")}
    message={t("contacts.editor.deleteMessage", { name: contact.displayName })}
    confirmLabel={t("contacts.editor.delete")}
    danger
    busy={deleting}
    onconfirm={deleteOne}
    oncancel={() => (confirmingDelete = false)}
  />
{/if}

<style>
  .detail { display: flex; flex-direction: column; gap: var(--space-4); min-width: 0; color: var(--text-primary); }
  .hero { position: relative; display: flex; flex-direction: column; align-items: center; gap: var(--space-2); padding-top: var(--space-2); text-align: center; }
  .who { min-width: 0; max-width: 100%; }
  h2 { margin: var(--space-2) 0 0; font-size: var(--text-2xl); font-weight: 600; letter-spacing: -0.01em; overflow-wrap: anywhere; }
  .role, .nick { margin: 2px 0 0; color: var(--text-secondary); font-size: var(--text-md); }
  .nick { font-style: italic; }
  .fav { position: absolute; top: 0; right: 0; display: grid; place-items: center; width: 32px; height: 32px; border: 0; border-radius: 50%; background: transparent; color: var(--text-secondary); cursor: pointer; transition: color var(--dur-fast) var(--ease), background var(--dur-fast) var(--ease); }
  .fav:hover { background: var(--action-quiet-hover); color: var(--data-flagged); }
  .fav.on { color: var(--data-flagged); }
  .fav:focus-visible { outline: 2px solid var(--border-focus); outline-offset: 2px; }
  .bar { display: flex; align-items: center; justify-content: center; gap: var(--space-2); flex-wrap: wrap; }
  .write { height: 36px; padding: 0 var(--space-4); border-radius: var(--radius-pill); }
  .write-more { height: 36px; width: 36px; padding: 0; border-radius: var(--radius-pill); }
  .badge { margin-inline-start: 6px; padding: 1px 6px; border-radius: 999px; background: var(--selection-rest); color: var(--text-primary); font-size: var(--text-xs); font-weight: 600; text-transform: none; letter-spacing: 0; }
  .round { display: grid; place-items: center; width: 36px; height: 36px; padding: 0; border: 1px solid var(--border-default); border-radius: 50%; background: var(--surface-raised); color: var(--text-primary); cursor: pointer; transition: background var(--dur-fast) var(--ease); }
  .round:hover { background: var(--action-secondary-hover); }
  .round:focus-visible, .tool:focus-visible, .mail:focus-visible, .link:focus-visible { outline: 2px solid var(--border-focus); outline-offset: 2px; }
  .hint { display: flex; align-items: center; justify-content: center; gap: 6px; margin: 0; color: var(--text-secondary); font-size: var(--text-sm); }
  .group { display: flex; flex-direction: column; gap: 2px; padding-top: var(--space-3); border-top: 1px solid var(--border-subtle); }
  .group h3 { display: flex; align-items: center; gap: 6px; margin: 0 0 var(--space-2); font-size: var(--text-xs); font-weight: 600; letter-spacing: 0.04em; text-transform: uppercase; color: var(--text-secondary); }
  .field { display: grid; grid-template-columns: minmax(84px, 30%) minmax(0, 1fr); gap: var(--space-3); align-items: baseline; padding: 5px 0; font-size: var(--text-md); }
  .field .k { color: var(--text-secondary); font-size: var(--text-sm); }
  .field .v { display: flex; align-items: baseline; gap: var(--space-2); min-width: 0; }
  .value { min-width: 0; overflow-wrap: anywhere; color: var(--text-primary); text-decoration: none; }
  .value.soon { color: var(--data-flagged); font-weight: 600; }
  .note .value { white-space: pre-wrap; }
  .tools { display: inline-flex; gap: 2px; margin-left: auto; opacity: 0; transition: opacity var(--dur-fast) var(--ease); }
  .field:hover .tools, .field:focus-within .tools { opacity: 1; }
  .tool { display: grid; place-items: center; width: 24px; height: 24px; padding: 0; border: 0; border-radius: var(--radius-sm); background: transparent; color: var(--text-secondary); cursor: pointer; }
  .tool:hover { background: var(--action-quiet-hover); color: var(--text-primary); }
  .recent .mails { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; }
  .mail { display: flex; align-items: baseline; justify-content: space-between; gap: var(--space-3); width: 100%; padding: 7px 8px; margin: 0 -8px; border: 0; border-radius: var(--radius-sm); background: transparent; color: var(--text-primary); font: inherit; text-align: left; cursor: pointer; }
  .mail:hover { background: var(--selection-hover); }
  .subject { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .date { flex: none; color: var(--text-secondary); font-size: var(--text-sm); }
  .none { margin: 0; color: var(--text-secondary); font-size: var(--text-sm); }
  .link { display: inline-flex; align-items: center; gap: 4px; align-self: flex-start; margin-top: var(--space-2); padding: 0; border: 0; background: transparent; color: var(--text-link); font: inherit; font-size: var(--text-sm); cursor: pointer; }
  .link:hover { text-decoration: underline; }
  .skeleton-rows { display: flex; flex-direction: column; gap: var(--space-2); }
  .skeleton-rows span { display: block; height: 12px; border-radius: var(--radius-sm); background: var(--skeleton); }
  .skeleton-rows span:last-child { width: 60%; }
</style>
