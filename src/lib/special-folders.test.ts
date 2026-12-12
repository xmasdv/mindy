import { describe, expect, it, vi } from "vitest";
import { applyMapping, duplicateChoices, duplicateError, folderForRole, mappableFolders, missingRole, RolePromptCancelled, roleQuestion, withRole, withRolePrompt } from "./special-folders";
import type { Folder, FolderRole } from "./types";
import { typedError } from "./test-support";

const folder = (path: string, role: FolderRole | null = null, selectable = true): Folder => ({ path, name: path, delimiter: "/", role, selectable });

describe("missingRole", () => {
  it("reads the typed backend error and ignores everything else", () => {
    expect(missingRole(typedError("special_folder_missing", "", "trash"))).toBe("trash");
    expect(missingRole({ kind: "special_folder_missing", detail: "archive" })).toBe("archive");
    expect(missingRole(typedError("special_folder_missing", "", "inbox"))).toBeNull();
    // Text is never parsed: only the typed kind counts.
    expect(missingRole(new Error("special-folder-missing:trash"))).toBeNull();
    expect(missingRole(new Error("Mail server error: no"))).toBeNull();
    expect(missingRole(undefined)).toBeNull();
  });
});

describe("withRolePrompt", () => {
  const missing = () => typedError("special_folder_missing", "No trash folder is known", "trash");

  it("does not ask when the action works", async () => {
    const ask = vi.fn();
    expect(await withRolePrompt(async () => 7, ask)).toBe(7);
    expect(ask).not.toHaveBeenCalled();
  });

  it("asks for the missing role and retries exactly once after the user picks", async () => {
    const run = vi.fn().mockRejectedValueOnce(missing()).mockResolvedValueOnce("done");
    const ask = vi.fn().mockResolvedValue(true);
    expect(await withRolePrompt(run, ask)).toBe("done");
    expect(ask).toHaveBeenCalledOnce();
    expect(ask).toHaveBeenCalledWith("trash");
    expect(run).toHaveBeenCalledTimes(2);
  });

  it("does not perform the action when the question is cancelled", async () => {
    const run = vi.fn().mockRejectedValue(missing());
    const ask = vi.fn().mockResolvedValue(false);
    await expect(withRolePrompt(run, ask)).rejects.toBeInstanceOf(RolePromptCancelled);
    expect(run).toHaveBeenCalledTimes(1);
  });

  it("never loops: a second failure after the retry is returned as is", async () => {
    const run = vi.fn().mockRejectedValue(missing());
    const ask = vi.fn().mockResolvedValue(true);
    await expect(withRolePrompt(run, ask)).rejects.toThrow("No trash folder is known");
    expect(run).toHaveBeenCalledTimes(2);
    expect(ask).toHaveBeenCalledOnce();
  });

  it("passes other errors through without asking", async () => {
    const ask = vi.fn();
    await expect(withRolePrompt(async () => { throw new Error("offline"); }, ask)).rejects.toThrow("offline");
    expect(ask).not.toHaveBeenCalled();
  });
});

describe("mapping helpers", () => {
  const list = [folder("INBOX", "inbox"), folder("Trash", "trash"), folder("Basura"), folder("Container", null, false)];

  it("manual mapping takes the role from the detected folder", () => {
    const next = applyMapping(list, { trash: "Basura" });
    expect(next.find((f) => f.role === "trash")?.path).toBe("Basura");
    expect(next.filter((f) => f.role === "trash")).toHaveLength(1);
    expect(list[1].role).toBe("trash");
  });

  it("ignores mappings to missing, unselectable or INBOX folders", () => {
    for (const bad of ["Nope", "Container", "INBOX"]) {
      expect(applyMapping(list, { trash: bad }).find((f) => f.role === "trash")?.path).toBe("Trash");
    }
  });

  it("lists only real non-INBOX folders and edits one role at a time", () => {
    expect(mappableFolders(list).map((f) => f.path)).toEqual(["Trash", "Basura"]);
    expect(withRole({ trash: "A" }, "junk", "B")).toEqual({ trash: "A", junk: "B" });
    expect(withRole({ trash: "A", junk: "B" }, "trash", "")).toEqual({ junk: "B" });
    expect(folderForRole(list, "trash")?.path).toBe("Trash");
    expect(folderForRole(list, "sent")).toBeUndefined();
  });

  it("explains which folder is missing for which account", () => {
    expect(roleQuestion("trash", "ana@x.com")).toContain("ana@x.com");
  });
});

describe("duplicate choices", () => {
  it("finds a folder chosen for two roles and names them", () => {
    expect(duplicateChoices({ trash: "Deleted Items", drafts: "Deleted Items", sent: "Sent" })).toEqual([{ path: "Deleted Items", roles: ["trash", "drafts"] }]);
    expect(duplicateError({ trash: "Deleted Items", drafts: "Deleted Items" })).toContain("Deleted Items");
  });

  it("accepts distinct folders and automatic roles", () => {
    expect(duplicateChoices({ trash: "A", junk: "B" })).toEqual([]);
    expect(duplicateChoices({})).toEqual([]);
    expect(duplicateError({ trash: "A", junk: "B" })).toBeNull();
  });
});
