import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";

// Synthetic calls only; no IMAP connection or credentials.
describe("folder management", () => {
  beforeEach(() => vi.restoreAllMocks());

  it("creates, renames and deletes on the requested account and refreshes only that account after success", async () => {
    const create = vi.spyOn(api, "createFolder").mockResolvedValue(null);
    const rename = vi.spyOn(api, "renameFolder").mockResolvedValue(null);
    const remove = vi.spyOn(api, "deleteFolder").mockResolvedValue(null);
    const refresh = vi.spyOn(api, "listFolders").mockResolvedValue([]);
    vi.spyOn(api, "folderStatus").mockResolvedValue([]);
    await mail.createFolder("a", "Work");
    await mail.renameFolder("a", "Work", "Projects");
    await mail.deleteFolder("a", "Projects");
    expect(create).toHaveBeenCalledExactlyOnceWith("a", "Work");
    expect(rename).toHaveBeenCalledExactlyOnceWith("a", "Work", "Projects");
    expect(remove).toHaveBeenCalledExactlyOnceWith("a", "Projects");
    expect(refresh.mock.calls).toEqual([["a"], ["a"], ["a"]]);
  });

  it("does not refresh or retry a mutation whose outcome is uncertain", async () => {
    const remove = vi.spyOn(api, "deleteFolder").mockRejectedValue(new Error("connection lost"));
    const refresh = vi.spyOn(api, "listFolders").mockResolvedValue([]);
    await expect(mail.deleteFolder("a", "Work")).rejects.toThrow("connection lost");
    expect(remove).toHaveBeenCalledTimes(1);
    expect(refresh).not.toHaveBeenCalled();
  });
});
