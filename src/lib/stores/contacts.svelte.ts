// The address book in memory. Loaded once (and after every change), kept in memory only: never in
// localStorage or prefs. The backend answers without photo bytes; a photo is fetched on demand and cached here.
import { SvelteMap, SvelteSet } from "svelte/reactivity";
import { api } from "../api";
import { t } from "../i18n";
import { errorDetail, userMessage } from "../errors";
import { toasts } from "../toast.svelte";
import type { AddressBook, Contact, ContactSettings, Group, PhotoInput, VcardVersion } from "../ipc-types.generated";
import type { Address } from "../types";
import { DEFAULT_PHONE_COUNTRY } from "../contacts/phone";
import { contactNameKeys, normalizedPersonNameVariants } from "../contacts/rank";
import { notifyContactsChanged, onContactsChanged } from "../contacts/window-bridge";

/** Why the book could not be read. `detail` "unreadable" means the sealed file is there but cannot be opened. */
export interface BookFailure {
  detail: string | undefined;
  message: string;
}

const EMPTY_BOOK: AddressBook = { contacts: [], groups: [], frequency: {} };

/** The floating card: the person, the element it is anchored to, and whether a key opened it (then focus moves in). */
export interface CardState {
  address: Address;
  anchor: HTMLElement | null;
  keyboard: boolean;
}

/** The editor: an existing contact by id, or a new one (null) prefilled from an address. */
export interface EditorState {
  id: string | null;
  prefill: Address | null;
}

export class ContactsStore {
  book = $state.raw<AddressBook>(EMPTY_BOOK);
  settings = $state<ContactSettings>({ addOnReply: false, countRecipients: true, defaultCountry: DEFAULT_PHONE_COUNTRY });
  /** The floating card of one person, anchored next to what was clicked (null when closed). */
  card = $state<CardState | null>(null);
  /** The editor, open over the window (null when closed). */
  editor = $state<EditorState | null>(null);
  loaded = $state(false);
  failure = $state<BookFailure | null>(null);

  /** Lowercase address to the first contact that has it. */
  readonly byEmail = $derived.by(() => {
    const map = new SvelteMap<string, Contact>();
    for (const contact of this.book.contacts) {
      for (const entry of contact.emails) {
        const key = entry.value.trim().toLowerCase();
        if (!map.has(key)) map.set(key, contact);
      }
    }
    return map;
  });

  /** Normalized full name to contacts that share it, so name-match lookups stay O(1) on large books. */
  readonly byName = $derived.by(() => {
    const map = new SvelteMap<string, Contact[]>();
    for (const contact of this.book.contacts) {
      for (const key of contactNameKeys(contact)) {
        const list = map.get(key);
        if (list) list.push(contact);
        else map.set(key, [contact]);
      }
    }
    return map;
  });

  /** Favourite contact ids, indexed once per book change so row checks stay O(1). */
  readonly #favoriteIds = $derived.by(() => {
    const ids = new SvelteSet<string>();
    for (const contact of this.book.contacts) {
      if (contact.favorite) ids.add(contact.id);
    }
    return ids;
  });

  /** Favourite contacts, by Mindy id: read from the book's `favorite` field, so both windows agree after a reload. */
  readonly favorites = $derived([...this.#favoriteIds]);

  #photos = new SvelteMap<string, Promise<string | null>>();
  #reading: Promise<void> | null = null;
  #leaveGuard: ((leave: () => void) => void) | null = null;

  /** Loads the book unless it is loaded or loading. */
  ensureLoaded(): Promise<void> {
    if (this.loaded) return Promise.resolve();
    return this.load();
  }

  /** Reads the book again. Failures are kept in `failure`, not thrown, so the view can explain them. */
  load(): Promise<void> {
    if (!this.#reading) this.#reading = this.#read().finally(() => (this.#reading = null));
    return this.#reading;
  }

  async #read(): Promise<void> {
    try {
      this.book = await api.loadAddressBook();
      this.failure = null;
    } catch (e) {
      this.failure = { detail: errorDetail(e), message: userMessage(e) };
    } finally {
      this.loaded = true;
    }
  }

  async loadSettings(): Promise<void> {
    this.settings = await api.getContactSettings();
  }

  async save(contact: Contact, photo: PhotoInput | null): Promise<Contact> {
    const saved = await api.saveContact(contact, photo);
    this.#photos.delete(saved.id);
    await this.load();
    notifyContactsChanged();
    return saved;
  }

  async remove(ids: string[]): Promise<void> {
    await api.deleteContacts(ids);
    for (const id of ids) this.#photos.delete(id);
    await this.load();
    notifyContactsChanged();
  }

  /**
   * Reloads the book whenever this window gains focus or another window edits the book, so edits and
   * favourites show live across windows. Returns a function that stops listening.
   */
  watchFocus(): () => void {
    if (typeof window === "undefined") return () => {};
    const onfocus = () => void this.load();
    window.addEventListener("focus", onfocus);
    const stopChanged = onContactsChanged(() => void this.load());
    return () => {
      window.removeEventListener("focus", onfocus);
      stopChanged();
    };
  }

  /** The editor registers how it leaves its form: it asks about unsaved changes first (null when none is open). */
  setLeaveGuard(guard: ((leave: () => void) => void) | null): void {
    this.#leaveGuard = guard;
  }

  /** Runs `leave` now, or once the open editor has settled its unsaved changes (Save, Discard, or nothing to ask). */
  requestLeave(leave: () => void): void {
    if (this.#leaveGuard) this.#leaveGuard(leave);
    else leave();
  }

  async saveGroup(group: Group): Promise<Group> {
    const saved = await api.saveGroup(group);
    await this.load();
    return saved;
  }

  async deleteGroup(id: string): Promise<void> {
    await api.deleteGroup(id);
    await this.load();
  }

  /**
   * The floating card for an address, anchored to `anchor`. Opening the card of the same person again closes it;
   * another person's card replaces it.
   */
  openCard(address: Address, anchor: HTMLElement | null = null, keyboard = false): void {
    if (this.card && this.card.address.email.toLowerCase() === address.email.toLowerCase()) {
      this.card = null;
      return;
    }
    this.card = { address: { name: address.name, email: address.email }, anchor, keyboard };
  }

  isFavorite(id: string): boolean {
    return this.#favoriteIds.has(id);
  }

  /**
   * Stars or unstars a contact. Saved through the book (the favourite is a field of the contact), so the other
   * window sees it on its next reload. A failure is shown, not thrown.
   */
  async toggleFavorite(id: string): Promise<void> {
    const contact = this.book.contacts.find((c) => c.id === id);
    if (!contact) return;
    try {
      await this.save({ ...contact, favorite: !contact.favorite }, null);
    } catch (e) {
      toasts.error(t("contacts.favorite.failed", { reason: userMessage(e) }));
    }
  }

  /** Opens the contacts window, or focuses it when it is open. A failure is shown, not thrown. */
  async openWindow(): Promise<void> {
    try {
      await api.openContactsWindow();
    } catch (e) {
      toasts.error(t("contacts.window.failed", { reason: userMessage(e) }));
    }
  }

  closeCard(): void {
    this.card = null;
  }

  openEditor(id: string | null, prefill: Address | null = null): void {
    this.card = null;
    this.editor = { id, prefill };
  }

  closeEditor(): void {
    this.editor = null;
  }

  async setSettings(settings: ContactSettings): Promise<void> {
    await api.setContactSettings(settings);
    this.settings = settings;
    await this.load();
  }

  /** Deletes the whole book and its key. Settings are kept by the backend. */
  async erase(): Promise<void> {
    await api.eraseContacts();
    this.#photos.clear();
    await this.load();
    notifyContactsChanged();
  }

  exportVcf(ids: string[] | null, version: VcardVersion) {
    return api.exportContacts(ids, version);
  }

  /** The photo as a data: URI, fetched once per contact. Resolves to null when there is none or it cannot be read. */
  photoFor(id: string): Promise<string | null> {
    let photo = this.#photos.get(id);
    if (!photo) {
      photo = api.getContactPhoto(id).catch(() => null);
      this.#photos.set(id, photo);
    }
    return photo;
  }

  photoForEmail(email: string): Promise<string | null> {
    const contact = this.byEmail.get(email.trim().toLowerCase());
    return contact?.hasPhoto ? this.photoFor(contact.id) : Promise.resolve(null);
  }

  /** Contacts whose address is the given one, if the book has it. */
  contactFor(email: string): Contact | undefined {
    return this.byEmail.get(email.trim().toLowerCase());
  }

  /** Replaces an address's display name with the saved contact's name when the email is in the book. */
  resolveAddress(address: Address): Address {
    const saved = this.contactFor(address.email)?.displayName.trim();
    return saved ? { name: saved, email: address.email } : address;
  }

  /** Resolves every address in a list against the address book. */
  resolveAddresses(list: readonly Address[]): Address[] {
    return list.map((entry) => this.resolveAddress(entry));
  }

  /** Existing contacts matching a sender's normalized full name when their email is not yet in the book. */
  contactsByName(name: string | null | undefined): Contact[] {
    const variants = normalizedPersonNameVariants(name);
    if (!variants.length) return [];
    const seen = new SvelteSet<string>();
    const matches: Contact[] = [];
    for (const variant of variants) {
      for (const contact of this.byName.get(variant) ?? []) {
        if (!seen.has(contact.id)) {
          seen.add(contact.id);
          matches.push(contact);
        }
      }
    }
    return matches;
  }
}

export const contacts = new ContactsStore();
