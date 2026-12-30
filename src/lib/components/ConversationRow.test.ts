// @vitest-environment happy-dom
import { cleanup, fireEvent, render, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { contacts } from "#lib/stores/contacts.svelte";
import { ref } from "#lib/test-support";
import { conversationToListRow } from "#lib/mail/conversations";
import type { ConversationRow, ListRow } from "#lib/types";
import ConversationRowComponent from "./ConversationRow.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

function makeRow(overrides: Partial<ConversationRow> = {}): ListRow {
  return conversationToListRow(
    {
      key: { kind: "server", root: "r1@example.com" },
      source: "threadrefs",
      latest: {
        uid: 42,
        from: [{ name: "Grace Hopper", email: "grace@navy.example" }],
        subject: "Compiler meeting moved",
        date: "2026-10-01T12:00:00Z",
        seen: true,
        flagged: false,
        answered: false,
        preview: "See you Thursday morning",
        senderVerified: true,
      },
      count: 3,
      unread: false,
      to: [],
      hasAttachments: false,
      members: [ref("acc", "INBOX", 42, 1), ref("acc", "INBOX", 41, 1), ref("acc", "INBOX", 40, 1)],
      complete: true,
      ...overrides,
    },
    { accountId: "acc", folder: "INBOX", uidValidity: 1 },
  );
}

const baseProps = {
  rowIndex: 1,
  compact: false,
  showRecipients: false,
  selected: false,
  cursor: false,
  open: false,
  account: null as { id: string; label: string; email: string } | null,
  onpress: () => {},
  onchoose: () => {},
  oncontext: () => {},
  ontoggleflag: () => {},
  ondelete: () => {},
};

beforeEach(() => {
  contacts.book = { contacts: [], groups: [], frequency: {} };
  contacts.loaded = true;
});

afterEach(() => {
  cleanup();
});

describe("ConversationRow", () => {
  it("renders count badge with accessible label when count > 1 and hides it for single messages", () => {
    const multi = render(ConversationRowComponent, {
      props: { ...baseProps, message: makeRow({ count: 4 }) },
    });
    const badge = multi.container.querySelector(".conv-count");
    expect(badge?.textContent).toBe("4");
    expect(badge?.getAttribute("aria-label")).toBe("4 messages");
    multi.unmount();

    const single = render(ConversationRowComponent, {
      props: { ...baseProps, message: makeRow({ count: 1 }) },
    });
    expect(single.container.querySelector(".conv-count")).toBeNull();
  });

  it("marks the row unread and includes unread screen-reader text when any member is unread", () => {
    const { container } = render(ConversationRowComponent, {
      props: { ...baseProps, message: makeRow({ unread: true }) },
    });
    const row = container.querySelector(".row");
    expect(row?.classList.contains("unread")).toBe(true);
    expect(container.querySelector(".sr-only")?.textContent).toBe("Unread conversation");
  });

  it("shows an incomplete indicator only when complete is false", () => {
    const completeView = render(ConversationRowComponent, {
      props: { ...baseProps, message: makeRow({ complete: true }) },
    });
    expect(completeView.container.querySelector(".conv-incomplete")).toBeNull();
    completeView.unmount();

    const incompleteView = render(ConversationRowComponent, {
      props: { ...baseProps, message: makeRow({ complete: false }) },
    });
    const indicator = incompleteView.container.querySelector(".conv-incomplete");
    expect(indicator).not.toBeNull();
    expect(indicator?.getAttribute("title")).toBe("Some earlier messages are not loaded");
  });

  it("shows the account chip only in unified mode (when account prop is provided)", () => {
    const folderMode = render(ConversationRowComponent, {
      props: { ...baseProps, message: makeRow(), account: null },
    });
    expect(folderMode.container.querySelector(".acct")).toBeNull();
    folderMode.unmount();

    const unifiedMode = render(ConversationRowComponent, {
      props: {
        ...baseProps,
        message: makeRow(),
        account: { id: "acc", label: "Ada", email: "ada@example.com" },
      },
    });
    const chip = unifiedMode.container.querySelector(".acct");
    expect(chip).not.toBeNull();
    expect(chip?.querySelector(".acct-text")?.textContent).toBe("Ada");
  });

  it("renders quick delete button in the action cell and calls ondelete without triggering row selection, flag, press, or window open", async () => {
    const onpress = vi.fn();
    const onchoose = vi.fn();
    const onopenwindow = vi.fn();
    const ontoggleflag = vi.fn();
    const ondelete = vi.fn();
    const { container } = render(ConversationRowComponent, {
      props: {
        ...baseProps,
        message: makeRow(),
        onpress,
        onchoose,
        onopenwindow,
        ontoggleflag,
        ondelete,
      },
    });
    const cells = within(container).getAllByRole("gridcell");
    expect(cells).toHaveLength(2);
    const deleteBtn = within(cells[1]).getByRole("button", { name: "Delete conversation" });
    expect(deleteBtn.getAttribute("title")).toBe("Delete conversation");
    expect(deleteBtn.getAttribute("tabindex")).toBe("-1");
    expect(deleteBtn.classList.contains("delete-btn")).toBe(true);

    await fireEvent.pointerDown(deleteBtn, { button: 0, isPrimary: true });
    await fireEvent.click(deleteBtn);
    await fireEvent.dblClick(deleteBtn);

    expect(ondelete).toHaveBeenCalledTimes(1);
    expect(onpress).not.toHaveBeenCalled();
    expect(onchoose).not.toHaveBeenCalled();
    expect(ontoggleflag).not.toHaveBeenCalled();
    expect(onopenwindow).not.toHaveBeenCalled();
  });

  it("renders only Star and Delete buttons (no .more-btn) and triggers oncontext on right-click", async () => {
    const onpress = vi.fn();
    const onchoose = vi.fn();
    const onopenwindow = vi.fn();
    const oncontext = vi.fn();
    const ontoggleflag = vi.fn();
    const ondelete = vi.fn();
    const { container } = render(ConversationRowComponent, {
      props: {
        ...baseProps,
        message: makeRow(),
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
    expect(within(cells[1]).getByRole("button", { name: "Delete conversation" })).toBeTruthy();

    await fireEvent.click(within(cells[1]).getByRole("button", { name: "Flag" }));
    expect(ontoggleflag).toHaveBeenCalledTimes(1);

    await fireEvent.contextMenu(row, { clientX: 50, clientY: 60 });
    expect(oncontext).toHaveBeenCalledTimes(1);
    expect(onpress).not.toHaveBeenCalled();
    expect(onchoose).not.toHaveBeenCalled();
    expect(ondelete).not.toHaveBeenCalled();
    expect(onopenwindow).not.toHaveBeenCalled();
  });

  it("displays recipients instead of (no recipients) when showRecipients is true", () => {
    const { container } = render(ConversationRowComponent, {
      props: {
        ...baseProps,
        showRecipients: true,
        message: makeRow({ to: [{ name: "Ada Lovelace", email: "ada@example.com" }] }),
      },
    });
    expect(container.querySelector(".from")?.textContent).toBe("To: Ada Lovelace");
  });
});

describe("ConversationRow row buttons", () => {
  const props = { ...baseProps, message: makeRow() };

  it("archives from the row, and offers no archive button where it makes no sense", async () => {
    const onarchive = vi.fn();
    const { getByRole, rerender, queryByRole } = render(ConversationRowComponent, { props: { ...props, onarchive } });
    await fireEvent.click(getByRole("button", { name: "Archive" }));
    expect(onarchive).toHaveBeenCalledOnce();
    await rerender({ ...props, onarchive: undefined });
    expect(queryByRole("button", { name: "Archive" })).toBeNull();
    expect(document.querySelector(".delete-btn")).toBeTruthy();
  });

  it("opens the sender's card from the name only, not from the space beside it", async () => {
    const onchoose = vi.fn();
    const openCard = vi.spyOn(contacts, "openCard").mockImplementation(() => {});
    const { container } = render(ConversationRowComponent, { props: { ...props, onchoose } });
    await fireEvent.click(container.querySelector("span.from")!);
    expect(openCard).not.toHaveBeenCalled();
    expect(onchoose).toHaveBeenCalledOnce();
    await fireEvent.click(container.querySelector(".from-btn")!);
    expect(openCard).toHaveBeenCalledOnce();
    expect(onchoose).toHaveBeenCalledOnce();
    openCard.mockRestore();
  });
});
