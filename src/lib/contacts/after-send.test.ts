import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "#lib/api";
import type { AddressBook, ContactSettings } from "#lib/ipc-types.generated";
import { toasts } from "#lib/toast.svelte";
import { contacts } from "#lib/stores/contacts.svelte";
import { addOffer } from "./add-offer.svelte";
import { afterAcceptedSend } from "./after-send";

const BOOK: AddressBook = {
  contacts: [
    {
      id: "c1", uid: "u1", displayName: "Ana", given: null, family: null, emails: [{ label: "work", value: "ana@example.com" }],
      phones: [], org: null, title: null, notes: null, hasPhoto: false, groups: [], source: { kind: "local" }, etag: null,
      readOnly: false, favorite: false, updated: "2026-12-01T00:00:00Z",
    },
  ],
  groups: [],
  frequency: {},
};

function settings(addOnReply: boolean): ContactSettings {
  return { addOnReply, countRecipients: true, defaultCountry: "AR" };
}

describe("afterAcceptedSend", () => {
  // Fresh spies per test; the setting is on unless a test says otherwise.
  function setup(addOnReply = true) {
    const recordSent = vi.spyOn(api, "recordSent").mockResolvedValue(null);
    vi.spyOn(api, "loadAddressBook").mockResolvedValue(BOOK);
    vi.spyOn(api, "getContactSettings").mockResolvedValue(settings(addOnReply));
    const offer = vi.spyOn(toasts, "offer").mockImplementation(() => 0);
    const openEditor = vi.spyOn(contacts, "openEditor").mockImplementation(() => undefined);
    return { recordSent, offer, openEditor };
  }

  beforeEach(() => {
    addOffer.close();
  });

  afterEach(() => {
    vi.restoreAllMocks();
    addOffer.close();
  });

  it("counts every To, Cc and Bcc address once", async () => {
    const { recordSent } = setup();
    await afterAcceptedSend({ to: ["ana@example.com", "Bo <bo@example.com>"], cc: ["BO@example.com"], bcc: ["cy@example.com"], reply: false });
    expect(recordSent).toHaveBeenCalledWith(["ana@example.com", "bo@example.com", "cy@example.com"]);
  });

  it("sends nothing to count when there is no recipient", async () => {
    const { recordSent } = setup();
    await afterAcceptedSend({ to: [], cc: [], bcc: [], reply: false });
    expect(recordSent).not.toHaveBeenCalled();
  });

  it("a failed count is not a failed send: nothing is thrown", async () => {
    const { recordSent } = setup();
    recordSent.mockRejectedValueOnce(new Error("locked"));
    await expect(afterAcceptedSend({ to: ["bo@example.com"], cc: [], bcc: [], reply: false })).resolves.toBeUndefined();
  });

  it("a reply to one unknown person offers that person, and the action opens the editor prefilled", async () => {
    const { offer, openEditor } = setup();
    await afterAcceptedSend({ to: ["Ana <ana@example.com>", "Bo Ruiz <bo@example.com>"], cc: [], bcc: [], reply: true });
    expect(offer).toHaveBeenCalledTimes(1);
    const [message, action] = offer.mock.calls[0] as unknown as [string, { label: string; run: () => void }];
    expect(message).toContain("Bo Ruiz");
    expect(action.label.length).toBeGreaterThan(0);
    action.run();
    expect(openEditor).toHaveBeenCalledWith(null, { name: "Bo Ruiz", email: "bo@example.com" });
  });

  it("several unknown people open the list dialog instead", async () => {
    const { offer } = setup();
    await afterAcceptedSend({ to: ["bo@example.com", "cy@example.com"], cc: ["dan@example.com"], bcc: [], reply: true });
    expect(offer).toHaveBeenCalledTimes(1);
    const [message, action] = offer.mock.calls[0] as unknown as [string, { run: () => void }];
    expect(message).toContain("3");
    action.run();
    expect(addOffer.list?.map((a) => a.email)).toEqual(["bo@example.com", "cy@example.com", "dan@example.com"]);
  });

  it("offers nothing when the setting is off, even for a reply", async () => {
    const { offer } = setup(false);
    await afterAcceptedSend({ to: ["bo@example.com"], cc: [], bcc: [], reply: true });
    expect(offer).not.toHaveBeenCalled();
  });

  it("a send that is not a reply never offers, even with the setting on", async () => {
    const { offer } = setup();
    await afterAcceptedSend({ to: ["bo@example.com"], cc: [], bcc: [], reply: false });
    expect(offer).not.toHaveBeenCalled();
  });

  it("never offers the sending account's own address, which a reply-all can copy back", async () => {
    const { offer } = setup();
    await afterAcceptedSend({ to: ["bo@example.com"], cc: ["Me <me@example.com>"], bcc: [], reply: true, own: ["ME@example.com"] });
    const [message] = offer.mock.calls[0] as unknown as [string];
    expect(message).toContain("bo@example.com");
    expect(message).not.toContain("me@example.com");
  });

  it("offers nothing when every recipient is already in the book", async () => {
    const { offer } = setup();
    await afterAcceptedSend({ to: ["ANA@example.com"], cc: [], bcc: [], reply: true });
    expect(offer).not.toHaveBeenCalled();
  });
});
