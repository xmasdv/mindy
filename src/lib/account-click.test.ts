import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { resetStore } from "./test-support";
import type { Folder } from "./types";

const folders: Folder[] = [
  { path: "Archive", name: "Archive", delimiter: "/", role: "archive", selectable: true },
  { path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true },
] as Folder[];

describe("clicking an account in the sidebar", () => {
  beforeEach(() => {
    resetStore(mail);
    vi.restoreAllMocks();
    vi.spyOn(api, "listFolders").mockResolvedValue(folders);
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
  });

  it("a collapsed account expands and shows its Inbox in one click", async () => {
    const select = vi.spyOn(mail, "selectFolder").mockResolvedValue();
    await mail.clickAccount("a");
    expect(mail.expanded.a).toBe(true);
    expect(select).toHaveBeenCalledExactlyOnceWith("a", "INBOX");
  });

  it("an expanded account collapses and keeps the folder that is shown", async () => {
    mail.expanded.a = true;
    const select = vi.spyOn(mail, "selectFolder").mockResolvedValue();
    await mail.clickAccount("a");
    expect(mail.expanded.a).toBe(false);
    expect(select).not.toHaveBeenCalled();
  });
});
