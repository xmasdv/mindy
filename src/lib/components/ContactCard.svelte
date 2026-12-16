<script lang="ts">
  import { tick } from "svelte";
  import { t } from "#lib/i18n";
  import { mail } from "#lib/store.svelte";
  import { contacts } from "#lib/stores/contacts.svelte";
  import { formatAddress } from "#lib/format";
  import { cardActions, teamsLinks, MEET_NEW, type CardAction, type PhoneEntry } from "#lib/contacts/actions";
  import { displayPhone } from "#lib/contacts/phone";
  import { dismissOnOutside, placeInViewport } from "#lib/popup";
  import { openCallLink, openExternal } from "#lib/api";
  import { sendWhenContactsReady } from "#lib/contacts/window-bridge";
  import { toasts } from "#lib/toast.svelte";
  import type { CardState } from "#lib/stores/contacts.svelte";
  import Avatar from "./Avatar.svelte";
  import Icon from "./Icon.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";

  // The floating card: a small popover anchored to the name that was clicked (an arrow points at it). No
  // backdrop: the window stays usable. It closes on Escape, on a press outside, or when an action leaves it.
  // Opened with the keyboard it takes focus so it can be reached; opened with the mouse it does not.
  interface Props {
    card: CardState;
    onclose: () => void;
  }
  let { card, onclose }: Props = $props();

  const WIDTH = 300;
  const GAP = 8;
  const uid = $props.id();

  const address = $derived(card.address);
  const contact = $derived(contacts.contactFor(address.email) ?? null);
  const nameMatches = $derived(contact ? [] : contacts.contactsByName(address.name));
  const editableMatches = $derived(nameMatches.filter((c) => !c.readOnly));
  const name = $derived(contact?.displayName || address.name || address.email);
  const country = $derived(contacts.settings.defaultCountry);
  const actions = $derived(cardActions({ address, contact, country }));
  const callable = $derived(actions.find((a): a is Extract<CardAction, { kind: "call" }> => a.kind === "call")?.phones ?? []);
  const whatsappable = $derived(actions.find((a): a is Extract<CardAction, { kind: "whatsapp" }> => a.kind === "whatsapp")?.phones ?? []);
  const teams = $derived(teamsLinks(address.email));
  /** The composer open in the main window, if any: the card can then add this address to its To field. */
  const composing = $derived(mail.composer.inlineOpen);

  let el = $state<HTMLElement>();
  let pos = $state({ left: 0, top: 0, arrow: WIDTH / 2, below: true });
  let menu = $state<{ x: number; y: number; items: MenuItem[]; label: string } | null>(null);

  /** Places the card under the anchor (or above it when there is no room), clamped to the window. */
  function place() {
    if (!el) return;
    const w = el.offsetWidth || WIDTH;
    const h = el.offsetHeight || 220;
    const view = { width: window.innerWidth, height: window.innerHeight };
    const rect = card.anchor?.getBoundingClientRect();
    if (!rect || (rect.width === 0 && rect.height === 0)) {
      pos = { left: Math.round((view.width - w) / 2), top: Math.round((view.height - h) / 3), arrow: w / 2, below: true };
      return;
    }
    const below = rect.bottom + GAP + h <= view.height - 8;
    const top = below ? rect.bottom + GAP : Math.max(8, rect.top - GAP - h);
    const anchorX = rect.left + rect.width / 2;
    const { left } = placeInViewport(anchorX - w / 2, 0, w, h, view);
    pos = { left, top: Math.round(top), arrow: Math.min(Math.max(anchorX - left, 18), w - 18), below };
  }

  $effect(() => {
    void card;
    let release: (() => void) | undefined;
    void tick().then(() => {
      place();
      if (el) release = dismissOnOutside(el, onclose, card.anchor);
      if (card.keyboard) el?.querySelector<HTMLElement>("button")?.focus();
    });
    return () => release?.();
  });

  function onwindowkeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && !menu) {
      event.preventDefault();
      onclose();
    }
  }

  function done() {
    onclose();
  }

  /** A new message to the person in a standalone compose window. Not offered while an inline reply is open. */
  function write() {
    mail.composeTo(address);
    done();
  }

  function addToMessage() {
    if (mail.composer.addRecipient(formatAddress(address))) toasts.success(t("contacts.card.added"));
    done();
  }

  function openMenu(event: MouseEvent, items: MenuItem[], label: string) {
    menu = { x: event.clientX, y: event.clientY, items, label };
  }

  function dial(list: PhoneEntry[], event: MouseEvent) {
    if (list.length === 1) void openCallLink(list[0].tel ?? "");
    else openMenu(event, list.map((p) => ({ label: `${p.label}: ${displayPhone(p.typed, country)}`, run: () => void openCallLink(p.tel ?? "") })), t("contacts.action.call"));
  }

  function chat(list: PhoneEntry[], event: MouseEvent) {
    if (list.length === 1) void openExternal(list[0].whatsapp ?? "");
    else openMenu(event, list.map((p) => ({ label: `${p.label}: ${displayPhone(p.typed, country)}`, run: () => void openExternal(p.whatsapp ?? "") })), t("contacts.action.whatsapp"));
  }

  function video(event: MouseEvent) {
    openMenu(
      event,
      [
        { label: t("contacts.card.teamsChat"), run: () => void openExternal(teams.chat) },
        { label: t("contacts.card.teamsCall"), run: () => void openExternal(teams.call) },
        { label: t("contacts.card.meet"), run: () => void openExternal(MEET_NEW) },
      ],
      t("contacts.action.video"),
    );
  }

  function addContact() {
    contacts.openEditor(null, address);
  }

  function addToExisting(contactId: string) {
    contacts.openEditor(contactId, address);
  }

  function pickExistingMatch(event: MouseEvent) {
    openMenu(
      event,
      editableMatches.map((match) => {
        const primary = match.emails[0]?.value;
        return {
          label: primary ? `${match.displayName} (${primary})` : match.displayName,
          run: () => addToExisting(match.id),
        };
      }),
      t("contacts.card.addToExistingPick"),
    );
  }

  /** Opens the contacts window on this person (or on the address, when it is not in the book). */
  async function fullRecord() {
    done();
    await contacts.openWindow();
    // Held until the window announces that it is listening (at once when it is already open).
    sendWhenContactsReady({ kind: "show", address });
  }

  const role = $derived([contact?.title, contact?.org].filter(Boolean).join(" · "));
</script>

<svelte:window onkeydown={onwindowkeydown} />

<div bind:this={el} class={["card", pos.below ? "below" : "above"]} role="dialog" aria-labelledby="{uid}-name" style:left="{pos.left}px" style:top="{pos.top}px" style:--arrow="{pos.arrow}px">
  <span class="arrow" aria-hidden="true"></span>
  <header>
    <Avatar {name} email={address.email} size={44} {contact} />
    <div class="who">
      <h2 id="{uid}-name">{name}</h2>
      {#if role}<p class="role">{role}</p>{/if}
      <p class="mail">{address.email}</p>
    </div>
  </header>

  <div class="actions" role="toolbar" aria-label={t("contacts.card.actions")}>
    {#if !composing}
      <button class="round primary" type="button" aria-label={t("contacts.card.write")} title={t("contacts.card.write")} onclick={write}><Icon name="compose" size={17} /></button>
    {/if}
    {#if callable.length}
      <button class="round" type="button" aria-label={t("contacts.action.call")} title={t("contacts.action.call")} onclick={(e) => dial(callable, e)}><Icon name="phone" size={17} /></button>
    {/if}
    <button class="round" type="button" aria-label={t("contacts.action.video")} title={t("contacts.action.video")} aria-haspopup="menu" onclick={video}><Icon name="video" size={17} /></button>
    {#if whatsappable.length}
      <button class="round" type="button" aria-label={t("contacts.action.whatsapp")} title={t("contacts.action.whatsapp")} onclick={(e) => chat(whatsappable, e)}><Icon name="whatsapp" size={17} /></button>
    {/if}
  </div>

  {#if !contact && nameMatches.length === 1}
    <p class="hint">{t("contacts.card.nameMatchOne", { name: nameMatches[0].displayName })}</p>
  {:else if !contact && nameMatches.length > 1}
    <p class="hint">{t("contacts.card.nameMatchMany", { n: nameMatches.length, name: address.name || nameMatches[0].displayName })}</p>
  {:else if !contact}
    <p class="hint">{t("contacts.card.notInBook")}</p>
  {/if}

  <footer>
    {#if composing}
      <button class="link" type="button" onclick={addToMessage}><Icon name="plus" size={13} /> {t("contacts.card.addToMessage")}</button>
    {/if}
    {#if contact}
      <button class="link end" type="button" onclick={fullRecord}>{t("contacts.card.openRecord")} <Icon name="chevronRight" size={13} /></button>
    {:else if editableMatches.length === 1}
      <button class="link" type="button" onclick={() => addToExisting(editableMatches[0].id)}><Icon name="plus" size={13} /> {t("contacts.card.addToExisting", { name: editableMatches[0].displayName })}</button>
      <button class="link end" type="button" onclick={addContact}>{t("contacts.card.newContact")}</button>
    {:else if editableMatches.length > 1}
      <button class="link" type="button" aria-haspopup="menu" onclick={pickExistingMatch}><Icon name="plus" size={13} /> {t("contacts.card.addToExistingPick")}</button>
      <button class="link end" type="button" onclick={addContact}>{t("contacts.card.newContact")}</button>
    {:else}
      <button class="link" type="button" onclick={addContact}><Icon name="plus" size={13} /> {t("contacts.card.add")}</button>
    {/if}
  </footer>
</div>

{#if menu}
  <Menu x={menu.x} y={menu.y} label={menu.label} items={menu.items} onclose={() => (menu = null)} />
{/if}

<style>
  .card {
    position: fixed;
    z-index: 60;
    width: 300px;
    box-sizing: border-box;
    padding: var(--space-4);
    border: 1px solid var(--border-default);
    border-radius: var(--radius-lg);
    background: var(--surface-overlay);
    color: var(--text-primary);
    box-shadow: var(--overlay-shadow);
    animation: card-in var(--dur-fast) var(--ease);
  }
  /* The arrow is a rotated square on the edge that faces the anchor. */
  .arrow {
    position: absolute;
    left: calc(var(--arrow) - 6px);
    width: 12px;
    height: 12px;
    background: var(--surface-overlay);
    border: 1px solid var(--border-default);
    transform: rotate(45deg);
  }
  .below .arrow { top: -7px; border-right: 0; border-bottom: 0; }
  .above .arrow { bottom: -7px; border-left: 0; border-top: 0; }
  header { display: flex; align-items: center; gap: var(--space-3); }
  .who { min-width: 0; }
  h2 { margin: 0; font-size: var(--text-lg); font-weight: 600; overflow-wrap: anywhere; }
  .role, .mail, .hint { margin: 2px 0 0; font-size: var(--text-sm); color: var(--text-secondary); overflow-wrap: anywhere; }
  .actions { display: flex; align-items: center; gap: var(--space-2); margin-top: var(--space-3); }
  .round { display: grid; place-items: center; width: 34px; height: 34px; padding: 0; border: 1px solid var(--border-default); border-radius: 50%; background: var(--surface-raised); color: var(--text-primary); cursor: pointer; transition: background var(--dur-fast) var(--ease); }
  .round:hover { background: var(--action-secondary-hover); }
  .round.primary { background: var(--action-primary); border-color: var(--action-primary); color: var(--action-primary-text); }
  .round.primary:hover { background: var(--action-primary-hover); }
  .round:focus-visible, .link:focus-visible { outline: 2px solid var(--border-focus); outline-offset: 2px; }
  .hint { margin-top: var(--space-2); }
  footer { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-2) var(--space-3); margin-top: var(--space-3); padding-top: var(--space-3); border-top: 1px solid var(--border-subtle); }
  .link { display: inline-flex; align-items: center; gap: 4px; padding: 0; border: 0; background: transparent; color: var(--text-link); font: inherit; font-size: var(--text-sm); cursor: pointer; }
  .link:hover { text-decoration: underline; }
  .end { margin-left: auto; }
  @keyframes card-in {
    from { opacity: 0; transform: translateY(-2px); }
    to { opacity: 1; transform: none; }
  }
  @media (prefers-reduced-motion: reduce) { .card { animation: none; } }
</style>
