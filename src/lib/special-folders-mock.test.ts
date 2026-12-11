import { describe, expect, it } from "vitest";
import { mockInvoke } from "./mock";
import type { Folder, SpecialFoldersInfo } from "./types";

const folders = (accountId: string) => mockInvoke("list_folders", { accountId }) as Promise<Folder[]>;

describe("browser preview special folders", () => {
  it("refuses to delete when the account has no known Trash, and deletes once one is mapped", async () => {
    const before = await mockInvoke("list_messages", { accountId: "demo-2", folder: "INBOX", page: 0, pageSize: 5 }) as { total: number; messages: { uid: number }[] };
    const uid = before.messages[0].uid;
    const target = { messages: [{ accountId: "demo-2", folder: "INBOX", uidValidity: 1, uid }], allowPermanent: false };
    await expect(mockInvoke("delete_messages", target)).rejects.toMatchObject({ kind: "special_folder_missing", detail: "trash" });
    const unchanged = await mockInvoke("list_messages", { accountId: "demo-2", folder: "INBOX", page: 0, pageSize: 5 }) as { total: number };
    expect(unchanged.total).toBe(before.total);

    const info = await mockInvoke("get_special_folders", { accountId: "demo-2" }) as SpecialFoldersInfo;
    expect(info.detected.trash).toBeUndefined();
    await mockInvoke("set_special_folders", { accountId: "demo-2", mapping: { trash: "Basura" } });
    expect((await folders("demo-2")).find((f) => f.role === "trash")?.path).toBe("Basura");
    await mockInvoke("delete_messages", target);
    const after = await mockInvoke("list_messages", { accountId: "demo-2", folder: "INBOX", page: 0, pageSize: 5 }) as { total: number };
    expect(after.total).toBe(before.total - 1);

    await mockInvoke("set_special_folders", { accountId: "demo-2", mapping: {} });
    expect((await folders("demo-2")).some((f) => f.role === "trash")).toBe(false);
  });

  it("rejects a mapping to a folder the account does not have and keeps the previous one", async () => {
    await mockInvoke("set_special_folders", { accountId: "demo-1", mapping: { junk: "Receipts" } });
    await expect(mockInvoke("set_special_folders", { accountId: "demo-1", mapping: { junk: "Nope" } })).rejects.toMatchObject({ kind: "invalid", detail: "special_folder_unknown" });
    expect(((await mockInvoke("get_special_folders", { accountId: "demo-1" })) as SpecialFoldersInfo).mapping).toEqual({ junk: "Receipts" });
    await mockInvoke("set_special_folders", { accountId: "demo-1", mapping: {} });
  });

  it("supports the folder-management commands", async () => {
    await mockInvoke("create_folder", { accountId: "demo-1", name: "Temp" });
    await mockInvoke("move_folder", { accountId: "demo-1", folder: "Temp", parent: "Projects" });
    expect((await folders("demo-1")).some((f) => f.path === "Projects/Temp")).toBe(true);
    expect(await mockInvoke("mark_folder_read", { folder: { accountId: "demo-1", folder: "Projects/Temp", uidValidity: 1 } })).toBeTypeOf("number");
    const snap = await mockInvoke("folder_snapshot", { accountId: "demo-1", folder: "Junk" }) as { count: number; uidValidity: number; maxUid: number };
    const junk = { accountId: "demo-1", folder: "Junk", uidValidity: snap.uidValidity };
    await expect(mockInvoke("empty_folder", { folder: { accountId: "demo-1", folder: "Projects/Temp", uidValidity: snap.uidValidity }, maxUid: snap.maxUid })).rejects.toMatchObject({ kind: "invalid", message: expect.stringMatching(/Only Trash and Junk/) });
    // The confirmation is bound to the mailbox generation: a missing or different one is refused and nothing is removed.
    await expect(mockInvoke("empty_folder", { folder: { accountId: "demo-1", folder: "Junk" }, maxUid: snap.maxUid })).rejects.toMatchObject({ kind: "invalid" });
    await expect(mockInvoke("empty_folder", { folder: { ...junk, uidValidity: snap.uidValidity + 1 }, maxUid: snap.maxUid })).rejects.toMatchObject({ kind: "stale_folder" });
    expect(((await mockInvoke("folder_snapshot", { accountId: "demo-1", folder: "Junk" })) as { count: number }).count).toBe(snap.count);
    // Only the confirmed UIDs go: nothing at or below maxUid 0 exists, so nothing is deleted.
    expect(await mockInvoke("empty_folder", { folder: junk, maxUid: 0 })).toBe(0);
    expect(((await mockInvoke("folder_snapshot", { accountId: "demo-1", folder: "Junk" })) as { count: number }).count).toBe(snap.count);
    expect(await mockInvoke("empty_folder", { folder: junk, maxUid: snap.maxUid })).toBe(snap.count);
    await mockInvoke("delete_folder", { accountId: "demo-1", folder: "Projects/Temp" });
    expect((await folders("demo-1")).some((f) => f.path === "Projects/Temp")).toBe(false);
  });
});
