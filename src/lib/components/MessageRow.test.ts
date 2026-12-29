// @vitest-environment happy-dom
import { tick } from "svelte";
import { cleanup, fireEvent, render, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Contact } from "#lib/ipc-types.generated";
import { contacts } from "#lib/stores/contacts.svelte";
import { cachedRow, live } from "#lib/test-support";
import type { ListRow } from "#lib/types";
import MessageRow from "./MessageRow.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

function makeRow(overrides: Partial<ListRow> = {}): ListRow {
  return live("acc", "INBOX", 10, 1, {
    from: [{ name: null, email: "lucas@ddv.com.ar" }],
    to: [{ name: null, email: "me@example.com" }],
    subject: "Anulación de cobro duplicado",
    preview: "Buenas tardes",
    date: "2026-10-01T12:00:00Z",
    seen: true,
    ...overrides,
  });
}

function makeContact(id: string, displayName: string, email: string): Contact {
  return {
    id,
    uid: `u-${id}`,
    displayName,
    given: null,
    family: null,
    emails: [{ label: "work", value: email }],
    phones: [],
    org: null,
    title: null,
    notes: null,
    hasPhoto: false,
    groups: [],
    source: { kind: "local" },
    etag: null,
    readOnly: false,
    favorite: false,
    updated: "2026-12-16T00:00:00Z",
  };
}

beforeEach(() => {
  contacts.book = { contacts: [], groups: [], frequency: {} };
  contacts.loaded = true;
});

afterEach(() => {
  cleanup();
  contacts.book = { contacts: [], groups: [], frequency: {} };
});

describe("MessageRow contact name resolution", () => {
  it("updates sender name and avatar initials live as soon as the address is saved in contacts", async () => {
    const { container } = render(MessageRow, {
      props: {
        message: makeRow(),
        rowIndex: 1,
        compact: false,
        showRecipients: false,
        selected: false,
        cursor: false,
        open: false,
        account: null,
        onpress: () => {},
        onchoose: () => {},
        oncontext: () => {},
        ontoggleflag: () => {},
        ondelete: () => {},
      },
    });
    expect(container.querySelector(".from")?.textContent).toBe("lucas@ddv.com.ar");
    expect(container.querySelector(".avatar")?.textContent?.trim()).toBe("L");

    contacts.book = { contacts: [makeContact("l1", "Lucas San Miguel", "lucas@ddv.com.ar")], groups: [], frequency: {} };
    await tick();

    expect(container.querySelector(".from")?.textContent).toBe("Lucas San Miguel");
    expect(container.querySelector(".avatar")?.textContent?.trim()).toBe("LM");
  });

  it("prefers the saved contact name over the header name and resolves recipients in Sent", () => {
    contacts.book = { contacts: [makeContact("l1", "Lucas San Miguel", "lucas@ddv.com.ar")], groups: [], frequency: {} };
    const { container } = render(MessageRow, {
      props: {
        message: makeRow({
          from: [{ name: "Lucas Header", email: "lucas@ddv.com.ar" }],
          to: [{ name: null, email: "lucas@ddv.com.ar" }],
        }),
        rowIndex: 1,
        compact: false,
        showRecipients: true,
        selected: false,
        cursor: false,
        open: false,
        account: null,
        onpress: () => {},
        onchoose: () => {},
        oncontext: () => {},
        ontoggleflag: () => {},
        ondelete: () => {},
      },
    });
    expect(container.querySelector(".from")?.textContent).toContain("Lucas San Miguel");
    expect(container.querySelector(".avatar")?.textContent?.trim()).toBe("LM");
  });
});

describe("MessageRow quick delete button", () => {
  it("renders delete button inside the action cell with proper aria-label, title and tabindex=-1", () => {
    const { container } = render(MessageRow, {
      props: {
        message: makeRow(),
        rowIndex: 1,
        compact: false,
        showRecipients: false,
        selected: false,
        cursor: false,
        open: false,
        account: null,
        onpress: () => {},
        onchoose: () => {},
        oncontext: () => {},
        ontoggleflag: () => {},
        ondelete: () => {},
      },
    });
    const cells = within(container).getAllByRole("gridcell");
    expect(cells).toHaveLength(2);
    const deleteBtn = within(cells[1]).getByRole("button", { name: "Delete message" });
    expect(deleteBtn.getAttribute("title")).toBe("Delete message");
    expect(deleteBtn.getAttribute("tabindex")).toBe("-1");
    expect(deleteBtn.classList.contains("delete-btn")).toBe(true);
  });

  it("clicking and pressing delete calls ondelete without triggering onchoose, ontoggleflag, onpress, or onopenwindow", async () => {
    const onpress = vi.fn();
    const onchoose = vi.fn();
    const onopenwindow = vi.fn();
    const ontoggleflag = vi.fn();
    const ondelete = vi.fn();
    const { container } = render(MessageRow, {
      props: {
        message: makeRow(),
        rowIndex: 1,
        compact: false,
        showRecipients: false,
        selected: false,
        cursor: false,
        open: false,
        account: null,
        onpress,
        onchoose,
        onopenwindow,
        oncontext: () => {},
        ontoggleflag,
        ondelete,
      },
    });
    const deleteBtn = within(container).getByRole("button", { name: "Delete message" });
    await fireEvent.pointerDown(deleteBtn, { button: 0, isPrimary: true });
    await fireEvent.click(deleteBtn);
    await fireEvent.dblClick(deleteBtn);

    expect(ondelete).toHaveBeenCalledTimes(1);
    expect(onpress).not.toHaveBeenCalled();
    expect(onchoose).not.toHaveBeenCalled();
    expect(ontoggleflag).not.toHaveBeenCalled();
    expect(onopenwindow).not.toHaveBeenCalled();
  });

  it("hides the delete button for unbound display-only rows without a generation, and keeps it for cached index rows with uidValidity", () => {
    const unbound = render(MessageRow, {
      props: {
        message: live("acc", "INBOX", 10, null, { subject: "Unbound" }),
        rowIndex: 1,
        compact: false,
        showRecipients: false,
        selected: false,
        cursor: false,
        open: false,
        account: null,
        onpress: () => {},
        onchoose: () => {},
        oncontext: () => {},
        ontoggleflag: () => {},
        ondelete: () => {},
      },
    });
    expect(within(unbound.container).queryByRole("button", { name: "Delete message" })).toBeNull();
    unbound.unmount();

    const cached = render(MessageRow, {
      props: {
        message: cachedRow("acc", "INBOX", 10, 1, { subject: "Cached" }),
        rowIndex: 1,
        compact: false,
        showRecipients: false,
        selected: false,
        cursor: false,
        open: false,
        account: null,
        onpress: () => {},
        onchoose: () => {},
        oncontext: () => {},
        ontoggleflag: () => {},
        ondelete: () => {},
      },
    });
    expect(within(cached.container).getByRole("button", { name: "Delete message" })).toBeTruthy();
  });
});

describe("MessageRow action cell and context menu", () => {
  it("renders only Star and Delete buttons (no .more-btn) and triggers oncontext on right-click", async () => {
    const onpress = vi.fn();
    const onchoose = vi.fn();
    const onopenwindow = vi.fn();
    const oncontext = vi.fn();
    const ontoggleflag = vi.fn();
    const ondelete = vi.fn();
    const { container } = render(MessageRow, {
      props: {
        message: makeRow(),
        rowIndex: 1,
        compact: false,
        showRecipients: false,
        selected: false,
        cursor: false,
        open: false,
        account: null,
        onpress,
        onchoose,
        onopenwindow,
        oncontext,
        ontoggleflag,
        ondelete,
      },
    });
    const row = within(container).getByRole("row");
    const cells = within(container).getAllByRole("gridcell");
    expect(cells).toHaveLength(2);
    expect(container.querySelector(".more-btn")).toBeNull();

    const actionButtons = within(cells[1]).getAllByRole("button");
    expect(actionButtons).toHaveLength(2);
    expect(within(cells[1]).getByRole("button", { name: "Flag" })).toBeTruthy();
    expect(within(cells[1]).getByRole("button", { name: "Delete message" })).toBeTruthy();

    await fireEvent.click(within(cells[1]).getByRole("button", { name: "Flag" }));
    expect(ontoggleflag).toHaveBeenCalledTimes(1);

    await fireEvent.contextMenu(row, { clientX: 50, clientY: 60 });
    expect(oncontext).toHaveBeenCalledTimes(1);
    expect(onpress).not.toHaveBeenCalled();
    expect(onchoose).not.toHaveBeenCalled();
    expect(ondelete).not.toHaveBeenCalled();
    expect(onopenwindow).not.toHaveBeenCalled();
  });
});

describe("MessageRow unverified sender list marker", () => {
  const baseProps = {
    rowIndex: 1,
    compact: false,
    showRecipients: false,
    selected: false,
    cursor: false,
    open: false,
    account: null,
    onpress: () => {},
    onchoose: () => {},
    oncontext: () => {},
    ontoggleflag: () => {},
    ondelete: () => {},
  };

  it("shows the marker only for unverified or spoofed messages in Inbox when the setting is on", () => {
    const unverified = render(MessageRow, {
      props: {
        ...baseProps,
        message: makeRow({ senderState: { kind: "unverified", fromDomain: "ddv.com.ar" } }),
        folderRole: "inbox",
        showUnverifiedMarker: true,
      },
    });
    const dot = unverified.container.querySelector(".auth-marker");
    expect(dot).not.toBeNull();
    expect(dot?.getAttribute("aria-label")).toBe("Unverified sender");
    unverified.unmount();

    const spoofed = render(MessageRow, {
      props: {
        ...baseProps,
        message: makeRow({ senderState: { kind: "spoofed", shown: "bank@bank.com", actual: "evil@x.com" } }),
        folderRole: "inbox",
        showUnverifiedMarker: true,
      },
    });
    expect(spoofed.container.querySelector(".auth-marker")).not.toBeNull();
    spoofed.unmount();
  });

  it("hides the marker when the setting is off, outside Inbox, or for unknown/verified/via states", () => {
    const off = render(MessageRow, {
      props: {
        ...baseProps,
        message: makeRow({ senderState: { kind: "unverified", fromDomain: "ddv.com.ar" } }),
        folderRole: "inbox",
        showUnverifiedMarker: false,
      },
    });
    expect(off.container.querySelector(".auth-marker")).toBeNull();
    off.unmount();

    const junk = render(MessageRow, {
      props: {
        ...baseProps,
        message: makeRow({ senderState: { kind: "unverified", fromDomain: "ddv.com.ar" } }),
        folderRole: "junk",
        showUnverifiedMarker: true,
      },
    });
    expect(junk.container.querySelector(".auth-marker")).toBeNull();
    junk.unmount();

    for (const senderState of [
      { kind: "unknown" } as const,
      { kind: "verified", domain: "ddv.com.ar" } as const,
      { kind: "via", fromDomain: "ddv.com.ar", viaDomain: "sendgrid.net" } as const,
    ]) {
      const view = render(MessageRow, {
        props: {
          ...baseProps,
          message: makeRow({ senderState }),
          folderRole: "inbox",
          showUnverifiedMarker: true,
        },
      });
      expect(view.container.querySelector(".auth-marker")).toBeNull();
      view.unmount();
    }
  });
});

describe("MessageRow row buttons", () => {
  const props = {
    message: makeRow(), rowIndex: 1, compact: false, showRecipients: false, selected: false, cursor: false, open: false, account: null,
    onpress: () => {}, onchoose: () => {}, oncontext: () => {}, ontoggleflag: () => {}, ondelete: () => {},
  };

  it("archives from the row, and offers no archive button where it makes no sense", async () => {
    const onarchive = vi.fn();
    const { getByRole, rerender, queryByRole } = render(MessageRow, { props: { ...props, onarchive } });
    await fireEvent.click(getByRole("button", { name: "Archive" }));
    expect(onarchive).toHaveBeenCalledOnce();
    await rerender({ ...props, onarchive: undefined });
    expect(queryByRole("button", { name: "Archive" })).toBeNull();
    expect(document.querySelector(".delete-btn")).toBeTruthy();
  });

  it("opens the sender's card from the name only, not from the space beside it", async () => {
    const onchoose = vi.fn();
    const openCard = vi.spyOn(contacts, "openCard").mockImplementation(() => {});
    const { container } = render(MessageRow, { props: { ...props, onchoose } });
    await fireEvent.click(container.querySelector("span.from")!);
    expect(openCard).not.toHaveBeenCalled();
    expect(onchoose).toHaveBeenCalledOnce();
    await fireEvent.click(container.querySelector(".from-btn")!);
    expect(openCard).toHaveBeenCalledOnce();
    expect(onchoose).toHaveBeenCalledOnce();
    openCard.mockRestore();
  });
});
