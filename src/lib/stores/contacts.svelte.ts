// The address book in memory. Loaded once (and after every change), kept in memory only: never in
// localStorage or prefs. The backend answers without photo bytes; a photo is fetched on demand and cached here.
import { SvelteMap } from "svelte/reactivity";
import { api } from "../api";
import { errorDetail, userMessage } from "../errors";
import type { AddressBook, Contact, ContactSettings, Group, PhotoInput, VcardVersion } from "../ipc-types.generated";

/** Why the book could not be read. `detail` "unreadable" means the sealed file is there but cannot be opened. */
export interface BookFailure {
  detail: string | undefined;
  message: string;
}

const EMPTY_BOOK: AddressBook = { contacts: [], groups: [], frequency: {} };

export class ContactsStore {
  book = $state<AddressBook>(EMPTY_BOOK);
  settings = $state<ContactSettings>({ addOnReply: false, countRecipients: true });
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

  #photos = new SvelteMap<string, Promise<string | null>>();
  #reading: Promise<void> | null = null;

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
    return saved;
  }

  async remove(ids: string[]): Promise<void> {
    await api.deleteContacts(ids);
    for (const id of ids) this.#photos.delete(id);
    await this.load();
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
}

export const contacts = new ContactsStore();
