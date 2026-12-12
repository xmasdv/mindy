import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { canManageFolder, deletionMessage, deleteIfConfirmed } from "./folder-actions";
import type { Folder, FolderRole } from "./types";

const locale = vi.hoisted(() => ({ value: "en" as "en" | "es-419" }));
vi.mock("#lib/locale.svelte", () => ({
  tr: (en: string, es: string) => locale.value === "en" ? en : es,
  currentLocale: () => locale.value,
}));

const folder = (path: string, role: FolderRole | null = null): Folder => ({ path, name: path, role, delimiter: "/", selectable: true });

describe("folder controls", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    locale.value = "en";
    mail.list.current = { accountId: "a", folder: "Work/Child" };
    mail.list.unified = false;
    mail.accounts.folders = { a: [folder("Work"), folder("Work/Child")] };
  });
  it("only offers management for ordinary folders without protected descendants", () => {
    expect(canManageFolder(folder("Work"), [folder("Work")])).toBe(true);
    expect(canManageFolder(folder("inbox"), [folder("inbox")])).toBe(false);
    expect(canManageFolder(folder("Sent", "sent"), [folder("Sent", "sent")])).toBe(false);
    expect(canManageFolder(folder("Work"), [folder("Work"), folder("Work/Sent", "sent")])).toBe(false);
  });
  it("names account and folder, warns of contents, and cancellation invokes nothing", async () => {
    const remove = vi.fn().mockResolvedValue(undefined);
    expect(deletionMessage("ana@example.test", "Work")).toContain("ana@example.test");
    expect(deletionMessage("ana@example.test", "Work")).toContain("Work");
    expect(deletionMessage("ana@example.test", "Work")).toMatch(/contents/i);
    await deleteIfConfirmed(false, "a", "Work", remove);
    expect(remove).not.toHaveBeenCalled();
    await deleteIfConfirmed(true, "a", "Work", remove);
    expect(remove).toHaveBeenCalledExactlyOnceWith("a", "Work");
  });
  it("localizes the deletion warning without changing account or folder", () => {
    locale.value = "es-419";
    expect(deletionMessage("ana@example.test", "Work/Child")).toBe("¿Eliminar la carpeta “Work/Child” de ana@example.test? Su contenido podría eliminarse permanentemente del servidor. Esta acción no se puede deshacer.");
  });
  it("clears the affected current subtree only after successful rename or delete", async () => {
    vi.spyOn(mail, "loadFolders").mockResolvedValue([]);
    const rename = vi.spyOn(api, "renameFolder").mockResolvedValue(null);
    const del = vi.spyOn(api, "deleteFolder").mockResolvedValue(null);
    await mail.renameFolder("a", "Work", "Projects");
    expect(rename).toHaveBeenCalledExactlyOnceWith("a", "Work", "Projects");
    expect(mail.list.current).toBeNull();
    mail.list.current = { accountId: "b", folder: "Work" };
    await mail.deleteFolder("a", "Work");
    expect(del).toHaveBeenCalledExactlyOnceWith("a", "Work");
    expect(mail.list.current).toEqual({ accountId: "b", folder: "Work" });
    mail.list.current = { accountId: "a", folder: "Work" };
    del.mockRejectedValueOnce(new Error("offline"));
    await expect(mail.deleteFolder("a", "Work")).rejects.toThrow("offline");
    expect(mail.list.current).toEqual({ accountId: "a", folder: "Work" });
    await mail.deleteFolder("a", "Work");
    expect(mail.list.current).toBeNull();
  });
});
