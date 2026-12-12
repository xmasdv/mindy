import { describe, expect, it, vi } from "vitest";
import type { Folder, FolderRole } from "./types";

vi.mock("#lib/locale.svelte", () => ({
  tr: (en: string) => en,
  currentLocale: () => "en",
}));

import {
  allowsNativeContextMenu, canMoveToRoot, childPath, deletionMessage, emptyMessage,
  folderLeaf, folderMenuEntries, folderNameError, hasSubfolders, moveTargets, renamedPath,
} from "./folder-actions";
import { allowsFrameContextMenu, blocksFrameContextMenu } from "./frame-menu";

const f = (path: string, role: FolderRole | null = null, delimiter: string | null = "/"): Folder => ({ path, name: path, role, delimiter, selectable: true });
const actions = (folder: Folder, all: Folder[]) => folderMenuEntries(folder, all).map((e) => e.action);
const enabled = (folder: Folder, all: Folder[]) => Object.fromEntries(folderMenuEntries(folder, all).map((e) => [e.action, e.enabled]));

describe("folder menu items per role", () => {
  const all = [f("INBOX", "inbox"), f("Trash", "trash"), f("Junk", "junk"), f("Sent", "sent"), f("Work"), f("Work/A"), f("Other")];
  it("offers Vaciar only for Trash and Junk", () => {
    expect(actions(all[1], all)).toContain("empty");
    expect(actions(all[2], all)).toContain("empty");
    for (const i of [0, 3, 4, 5]) expect(actions(all[i], all)).not.toContain("empty");
  });
  it("keeps special folders and INBOX restricted but lets them take subfolders and be marked read", () => {
    for (const i of [0, 1, 2, 3]) {
      expect(enabled(all[i], all)).toMatchObject({ newSubfolder: true, markRead: true, rename: false, move: false, delete: false });
    }
  });
  it("enables everything for an ordinary folder", () => {
    expect(enabled(all[4], all)).toEqual({ newSubfolder: true, rename: true, move: true, markRead: true, delete: true });
  });
  it("disables move when there is nowhere to go", () => {
    const only = [f("Solo")];
    expect(enabled(only[0], only).move).toBe(false);
  });
});

describe("folder paths", () => {
  it("builds child and renamed paths with the server delimiter", () => {
    expect(childPath(f("Work"), " Plans ", "/")).toBe("Work/Plans");
    expect(childPath(f("INBOX.Work", null, "."), "Plans", ".")).toBe("INBOX.Work.Plans");
    expect(childPath(null, "Plans", "/")).toBe("Plans");
    expect(renamedPath(f("Work/A"), "B")).toBe("Work/B");
    expect(renamedPath(f("Work", null, "."), "B")).toBe("B");
    expect(folderLeaf(f("Work/A"))).toBe("A");
  });
  it("rejects bad names", () => {
    expect(folderNameError("", "/")).toBeTruthy();
    expect(folderNameError("a/b", "/")).toBeTruthy();
    expect(folderNameError("a*", "/")).toBeTruthy();
    expect(folderNameError("Ok name", "/")).toBeNull();
  });
  it("offers valid move targets only", () => {
    const all = [f("INBOX", "inbox"), f("Sent", "sent"), f("Work"), f("Work/A"), f("Work/A/B"), f("Other")];
    expect(moveTargets(all[3], all).map((x) => x.path)).toEqual(["INBOX", "Other"]);
    expect(canMoveToRoot(all[3])).toBe(true);
    expect(canMoveToRoot(all[2])).toBe(false);
    expect(moveTargets(f("X", null, null), all)).toEqual([]);
  });
  it("detects subfolders", () => {
    const all = [f("Work"), f("Work/A"), f("Workshop")];
    expect(hasSubfolders(all[0], all)).toBe(true);
    expect(hasSubfolders(all[2], all)).toBe(false);
  });
});

describe("messages", () => {
  it("states the message count and warns about subfolders", () => {
    expect(emptyMessage("a@x.test", "Trash", 3)).toContain("3 messages");
    expect(emptyMessage("a@x.test", "Trash", 1)).toContain("1 message ");
    expect(deletionMessage("a@x.test", "Work", true)).toMatch(/subfolders/);
    expect(deletionMessage("a@x.test", "Work")).not.toMatch(/subfolders/);
  });
});

describe("context menu suppression", () => {
  const el = (tag: string, editable = false) => ({
    nodeType: 1,
    isContentEditable: editable,
    closest: (sel: string) => (sel.split(",").map((x) => x.trim()).includes(tag) ? {} : null),
  });
  it("keeps the native menu in editable targets only", () => {
    expect(allowsNativeContextMenu(el("input"))).toBe(true);
    expect(allowsNativeContextMenu(el("textarea"))).toBe(true);
    expect(allowsNativeContextMenu(el("div", true))).toBe(true);
    expect(allowsNativeContextMenu({ nodeType: 3, parentElement: el("input") })).toBe(true);
    expect(allowsNativeContextMenu(el("div"))).toBe(false);
    expect(allowsNativeContextMenu(null)).toBe(false);
    expect(allowsNativeContextMenu({})).toBe(false);
  });
  it("keeps the native menu inside the message frame only with selected text", () => {
    expect(allowsFrameContextMenu("hello")).toBe(true);
    expect(allowsFrameContextMenu("  ")).toBe(false);
    // A link never gets the native menu, even with text selected (it would bypass the deceptive-link check).
    const link = { closest: (s: string) => (s.includes("a") ? {} : null) } as unknown as Element;
    const plain = { closest: () => null } as unknown as Element;
    expect(blocksFrameContextMenu(link, "hello")).toBe(true);
    expect(blocksFrameContextMenu(plain, "hello")).toBe(false);
    expect(blocksFrameContextMenu(plain, "")).toBe(true);
  });
});

describe("empty folder confirmation binding", () => {
  it("sends the confirmed UIDVALIDITY and highest UID with the empty request", async () => {
    const { api } = await import("./api");
    const { mail } = await import("./store.svelte");
    const { vi } = await import("vitest");
    const empty = vi.spyOn(api, "emptyFolder").mockResolvedValue(4);
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    await mail.emptyFolder("a", "Trash", { count: 4, uidValidity: 9, maxUid: 120 });
    expect(empty).toHaveBeenCalledExactlyOnceWith({ accountId: "a", folder: "Trash", uidValidity: 9 }, 120);
  });
});
