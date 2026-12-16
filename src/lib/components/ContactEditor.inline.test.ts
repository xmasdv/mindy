// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { tick } from "svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "#lib/api";
import type { Contact } from "#lib/ipc-types.generated";
import { contacts } from "#lib/stores/contacts.svelte";
import ContactEditor from "./ContactEditor.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const ana: Contact = {
  id: "a1", uid: "u-a1", displayName: "Ana García", given: null, family: null, emails: [{ label: "work", value: "ana@acme.example" }],
  phones: [], org: "ACME", title: null, notes: null, hasPhoto: false, groups: [], source: { kind: "local" }, etag: null, readOnly: false, favorite: false, updated: "2026-12-01T00:00:00Z",
};

beforeEach(() => {
  contacts.book = { contacts: [ana], groups: [], frequency: {} };
  contacts.loaded = true;
  vi.spyOn(api, "loadAddressBook").mockResolvedValue({ contacts: [ana], groups: [], frequency: {} });
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  contacts.book = { contacts: [], groups: [], frequency: {} };
});

describe("ContactEditor inline (edit in place)", () => {
  it("renders in the pane with no dialog, grouped under Contact, Work, Personal and More", () => {
    const { container } = render(ContactEditor, { props: { inline: true, contactId: "a1", onclose: () => {} } });
    expect(container.querySelector("form.editor.inline")).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
    // Personal appears once it has a field (the editor shows optional fields only when filled or added).
    for (const group of ["Contact", "Work", "More"]) {
      expect(screen.getByRole("heading", { name: new RegExp(group) })).toBeTruthy();
    }
  });

  it("saves the edited name and reports it", async () => {
    const save = vi.spyOn(api, "saveContact").mockImplementation(async (contact) => contact);
    const saved = vi.fn();
    const onclose = vi.fn();
    render(ContactEditor, { props: { inline: true, contactId: "a1", onclose, onsaved: saved } });
    const name = screen.getByRole("textbox", { name: "Name" }) as HTMLInputElement;
    await fireEvent.input(name, { target: { value: "Ana G. García" } });
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(save).toHaveBeenCalledOnce());
    expect(save.mock.calls[0][0].displayName).toBe("Ana G. García");
    await waitFor(() => expect(saved).toHaveBeenCalledOnce());
    expect(onclose).toHaveBeenCalled();
  });

  it("cancel on an unchanged form closes without asking or writing", async () => {
    const save = vi.spyOn(api, "saveContact");
    const onclose = vi.fn();
    render(ContactEditor, { props: { inline: true, contactId: "a1", onclose } });
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onclose).toHaveBeenCalledOnce();
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(save).not.toHaveBeenCalled();
  });

  it("refuses to save a contact with neither a name nor an address", async () => {
    const save = vi.spyOn(api, "saveContact");
    render(ContactEditor, { props: { inline: true, contactId: null, onclose: () => {} } });
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(screen.getByText("Enter a name or an email address.")).toBeTruthy();
    expect(save).not.toHaveBeenCalled();
  });

  it("puts Delete in the More menu, behind a confirmation", async () => {
    render(ContactEditor, { props: { inline: true, contactId: "a1", onclose: () => {} } });
    await fireEvent.click(screen.getByRole("button", { name: "More actions" }));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Delete contact" }));
    expect(screen.getByRole("alertdialog")).toBeTruthy();
  });
});

describe("ContactEditor unsaved changes", () => {
  const dialog = () => screen.getByRole("alertdialog", { name: "Save changes?" });

  it("asks before leaving a changed form, and Discard leaves without writing", async () => {
    const save = vi.spyOn(api, "saveContact");
    const onclose = vi.fn();
    render(ContactEditor, { props: { inline: true, contactId: "a1", onclose } });
    await fireEvent.input(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Changed" } });
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(dialog()).toBeTruthy();
    expect(onclose).not.toHaveBeenCalled();
    await fireEvent.click(within(dialog()).getByRole("button", { name: "Discard" }));
    expect(onclose).toHaveBeenCalledOnce();
    expect(save).not.toHaveBeenCalled();
  });

  it("Cancel in the dialog keeps the edits in the form", async () => {
    const onclose = vi.fn();
    render(ContactEditor, { props: { inline: true, contactId: "a1", onclose } });
    const name = screen.getByRole("textbox", { name: "Name" }) as HTMLInputElement;
    await fireEvent.input(name, { target: { value: "Changed" } });
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await fireEvent.click(within(dialog()).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(onclose).not.toHaveBeenCalled();
    expect(name.value).toBe("Changed");
  });

  it("Save in the dialog writes the contact, then leaves", async () => {
    const save = vi.spyOn(api, "saveContact").mockImplementation(async (contact) => contact);
    const onclose = vi.fn();
    render(ContactEditor, { props: { inline: true, contactId: "a1", onclose } });
    await fireEvent.input(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Ana G." } });
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await fireEvent.click(within(dialog()).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(onclose).toHaveBeenCalledOnce());
    expect(save.mock.calls[0][0].displayName).toBe("Ana G.");
  });

  it("Escape asks too", async () => {
    const onclose = vi.fn();
    const { container } = render(ContactEditor, { props: { inline: true, contactId: "a1", onclose } });
    await fireEvent.input(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Changed" } });
    await fireEvent.keyDown(container.querySelector("form") as HTMLFormElement, { key: "Escape" });
    expect(onclose).not.toHaveBeenCalled();
    expect(screen.queryByRole("alertdialog")).toBeTruthy();
  });

  it("a clean form lets an outside leave through at once", () => {
    const leave = vi.fn();
    render(ContactEditor, { props: { inline: true, contactId: "a1", onclose: () => {} } });
    contacts.requestLeave(leave);
    expect(leave).toHaveBeenCalledOnce();
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("a leave requested from outside (another contact, New, closing the window) asks while the form is changed", async () => {
    const onclose = vi.fn();
    const leave = vi.fn();
    render(ContactEditor, { props: { inline: true, contactId: "a1", onclose } });
    await tick();
    await fireEvent.input(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Changed" } });
    contacts.requestLeave(leave);
    await tick();
    expect(leave).not.toHaveBeenCalled();
    await fireEvent.click(within(dialog()).getByRole("button", { name: "Discard" }));
    expect(leave).toHaveBeenCalledOnce();
  });

  it("the guard goes away with the editor", async () => {
    const leave = vi.fn();
    const { unmount } = render(ContactEditor, { props: { inline: true, contactId: "a1", onclose: () => {} } });
    await tick();
    await fireEvent.input(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Changed" } });
    unmount();
    contacts.requestLeave(leave);
    expect(leave).toHaveBeenCalledOnce();
  });

  it("keeps the favourite when the form is saved", async () => {
    const save = vi.spyOn(api, "saveContact").mockImplementation(async (contact) => contact);
    contacts.book = { contacts: [{ ...ana, favorite: true }], groups: [], frequency: {} };
    render(ContactEditor, { props: { inline: true, contactId: "a1", onclose: () => {} } });
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(save).toHaveBeenCalledOnce());
    expect(save.mock.calls[0][0].favorite).toBe(true);
  });

  it("writes the phone type the user picked", async () => {
    const save = vi.spyOn(api, "saveContact").mockImplementation(async (contact) => contact);
    contacts.book = { contacts: [{ ...ana, phones: [{ label: "mobile", value: "+54 11 4444-0199" }] }], groups: [], frequency: {} };
    render(ContactEditor, { props: { inline: true, contactId: "a1", onclose: () => {} } });
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Phone type 1" }));
    expect(screen.getAllByRole("option").map((o) => o.textContent?.trim())).toEqual(["Mobile", "Work", "Home", "Other"]);
    await user.click(screen.getByRole("option", { name: "Home" }));
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(save).toHaveBeenCalledOnce());
    expect(save.mock.calls[0][0].phones).toEqual([{ label: "home", value: "+54 11 4444-0199" }]);
  });

  it("appends a prefilled email when editing an existing contact and avoids duplicating an existing one", async () => {
    const save = vi.spyOn(api, "saveContact").mockImplementation(async (contact) => contact);
    render(ContactEditor, {
      props: {
        inline: true,
        contactId: "a1",
        prefill: { name: "Ana García", email: "ana.nueva@acme.example" },
        onclose: () => {},
      },
    });
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(save).toHaveBeenCalledOnce());
    expect(save.mock.calls[0][0].emails).toEqual([
      { label: "work", value: "ana@acme.example" },
      { label: "work", value: "ana.nueva@acme.example" },
    ]);
  });
});

