// @vitest-environment happy-dom
import { cleanup, render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "#lib/api";
import { mail } from "#lib/store.svelte";
import { detailOf, ref, resetStore } from "#lib/test-support";
import { refKey, type Account, type Folder } from "#lib/types";
import ConversationReader from "./ConversationReader.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const anchorRef = ref("acc", "INBOX", 30, 1);
const olderInboxRef = ref("acc", "INBOX", 20, 1);
const olderSentRef = ref("acc", "Sent", 10, 1);

const anchorDetail = detailOf(anchorRef, {
  subject: "Quarterly plan",
  from: [{ name: "Grace Hopper", email: "grace@navy.example" }],
  to: [{ name: "Ada Lovelace", email: "ada@example.com" }],
  date: "2026-10-03T10:00:00Z",
  html: "",
  text: "Latest reply body",
});

const olderInboxDetail = detailOf(olderInboxRef, {
  subject: "Quarterly plan",
  from: [{ name: "Alan Turing", email: "alan@bletchley.example" }],
  to: [{ name: "Ada Lovelace", email: "ada@example.com" }],
  date: "2026-10-01T09:00:00Z",
  html: "",
  text: "Original message body fetched on demand",
});

beforeEach(() => {
  resetStore(mail);
  mail.accounts.items = [{ id: "acc", email: "ada@example.com", displayName: "Ada" } as Account];
  mail.accounts.folders = {
    acc: [
      { path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true },
      { path: "Sent", name: "Sent", delimiter: "/", role: "sent", selectable: true },
    ] satisfies Folder[],
  };
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("ConversationReader", () => {
  it("renders the newest anchor expanded with zero duplicate fetch and keeps older members collapsed with zero prefetch", () => {
    const getMessage = vi.spyOn(api, "getMessage");

    const { container } = render(ConversationReader, {
      props: {
        members: [anchorRef, olderSentRef, olderInboxRef],
        anchorRef,
        anchorDetail,
        folderName: "Inbox",
        complete: false,
      },
    });

    expect(getMessage).not.toHaveBeenCalled();
    expect(screen.getByRole("heading", { name: "Quarterly plan" })).toBeTruthy();
    expect(container.querySelector(".pill")?.textContent).toBe("3 messages");
    expect(container.querySelector(".scope")?.textContent).toBe("Applies to 2 messages in Inbox");
    expect(container.querySelector(".incomplete")?.textContent).toContain("Some earlier messages are not loaded");
    expect(container.querySelector(".anchor .plain")?.textContent).toBe("Latest reply body");

    const toggles = container.querySelectorAll<HTMLButtonElement>(".member-toggle");
    expect(toggles).toHaveLength(2);
    expect(toggles[0].getAttribute("aria-expanded")).toBe("false");
    expect(toggles[1].getAttribute("aria-expanded")).toBe("false");
    // Sent member displays its folder badge
    expect(toggles[0].querySelector(".badge")?.textContent).toBe("Sent");
    expect(toggles[1].querySelector(".badge")).toBeNull();
  });

  it("fetches a collapsed member on demand via api.getMessage when clicked, caches it, and avoids refetching on re-expand", async () => {
    const user = userEvent.setup();
    const getMessage = vi.spyOn(api, "getMessage").mockResolvedValue(olderInboxDetail);

    const { container } = render(ConversationReader, {
      props: {
        members: [anchorRef, olderInboxRef],
        anchorRef,
        anchorDetail,
        folderName: "Inbox",
      },
    });

    expect(getMessage).not.toHaveBeenCalled();
    const toggle = container.querySelector<HTMLButtonElement>(".member-toggle")!;
    await user.click(toggle);

    expect(getMessage).toHaveBeenCalledTimes(1);
    expect(getMessage).toHaveBeenCalledWith(olderInboxRef, false);
    expect(toggle.getAttribute("aria-expanded")).toBe("true");
    expect(mail.reader.detailCache.get(refKey(olderInboxRef))).toEqual(olderInboxDetail);
    expect(container.querySelector(".member-body .plain")?.textContent).toBe("Original message body fetched on demand");

    // Collapse and expand again -> served from cache without calling getMessage again.
    await user.click(toggle);
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    await user.click(toggle);
    expect(toggle.getAttribute("aria-expanded")).toBe("true");
    expect(getMessage).toHaveBeenCalledTimes(1);
  });

  it("shows the tracker note on the anchor and expanded members when trackers were blocked", async () => {
    const user = userEvent.setup();
    const trackedAnchor = detailOf(anchorRef, {
      ...anchorDetail,
      remoteImages: "blocked",
      trackersBlocked: 2,
    });
    const trackedOlder = detailOf(olderInboxRef, {
      ...olderInboxDetail,
      remoteImages: "shown",
      trackersBlocked: 1,
    });
    vi.spyOn(api, "getMessage").mockResolvedValue(trackedOlder);

    const { container } = render(ConversationReader, {
      props: {
        members: [anchorRef, olderInboxRef],
        anchorRef,
        anchorDetail: trackedAnchor,
        folderName: "Inbox",
      },
    });

    expect(container.querySelector(".anchor .tracker-note")?.textContent?.trim()).toBe(
      "Mindy blocked 2 trackers in this message.",
    );

    const toggle = container.querySelector<HTMLButtonElement>(".member-toggle")!;
    await user.click(toggle);
    expect(container.querySelector(".member-body .tracker-note")?.textContent?.trim()).toBe(
      "Showing images. 1 tracker stays blocked.",
    );
  });
});
