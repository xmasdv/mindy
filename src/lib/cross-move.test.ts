import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { crossMoveProgress, crossMoveSummary, isCrossAccount, moveGroups, tallyResults } from "./move-targets";
import type { Folder, MessageSummary, MoveResult } from "./types";

const locale = vi.hoisted(() => ({ value: "en" as "en" | "es-419" }));
vi.mock("#lib/locale.svelte", () => ({
  tr: (en: string, es: string) => (locale.value === "en" ? en : es),
  currentLocale: () => locale.value,
}));

const folder = (path: string, selectable = true, role: string | null = null): Folder => ({ path, name: path, delimiter: "/", role, selectable });
const row = (accountId: string, uid: number, rowId: number): MessageSummary => ({
  accountId, folder: "INBOX", uid, rowId, subject: `M${rowId}`, from: [], to: [], date: null,
  seen: false, flagged: false, answered: false, size: 0,
});
const result = (uid: number, status: MoveResult["status"], reason: string | null = null): MoveResult => ({ uid, status, reason });

describe("cross-account move helpers", () => {
  it("routes by account", () => {
    expect(isCrossAccount("a", "a")).toBe(false);
    expect(isCrossAccount("a", "b")).toBe(true);
  });

  it("lists selectable folders of every account grouped by account and hides the current folder", () => {
    const groups = moveGroups(
      [{ id: "a", email: "a@x" }, { id: "b", email: "b@x" }, { id: "c", email: "c@x" }],
      { a: [folder("INBOX", true, "inbox"), folder("Hidden", false)], b: [folder("Work/Sub")] },
      { accountId: "a", folder: "INBOX" },
    );
    expect(groups).toEqual([{ accountId: "b", account: "b@x", targets: [{ accountId: "b", path: "Work/Sub", label: "Work / Sub", icon: "folder" }] }]);
  });

  it("summarises outcomes in both languages", () => {
    const all = tallyResults([result(1, "moved"), result(2, "moved")]);
    expect(crossMoveSummary(all, "Inbox (b@x)")).toEqual({ en: "2 messages moved to Inbox (b@x)", es: "2 mensajes movidos a Inbox (b@x)", kind: "success" });
    const mixed = tallyResults([result(1, "moved"), result(2, "copiedOnly", "copied but original kept because the server lacks UIDPLUS"), result(3, "failed", "too big")]);
    expect(mixed).toEqual({ moved: 1, copiedOnly: 1, failed: 1, reason: "copied but original kept because the server lacks UIDPLUS" });
    const s = crossMoveSummary(mixed, "X");
    expect(s.kind).toBe("error");
    expect(s.en).toBe("1 message moved to X; 1 copied only (the originals were kept); 1 failed: copied but original kept because the server lacks UIDPLUS");
    expect(s.es).toContain("1 mensaje movido a X; 1 solo copiados");
    expect(crossMoveSummary(tallyResults([result(1, "copiedOnly", "r")]), "X").kind).toBe("info");
    expect(crossMoveProgress(2, 5)).toEqual({ en: "Moving message 2 of 5…", es: "Moviendo mensaje 2 de 5…" });
  });
});

describe("store routing of moves", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    locale.value = "en";
    mail.unified = true;
    mail.current = null;
    mail.accounts = [{ id: "a", email: "a@x" }, { id: "b", email: "b@x" }] as typeof mail.accounts;
    mail.messages = [row("a", 1, 101), row("b", 1, 102), row("a", 2, 103)];
    mail.total = 3;
    mail.selectedRows = [];
    mail.folders = { a: [folder("Target")], b: [folder("Dest"), folder("Locked", false)] };
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    vi.spyOn(toasts, "error").mockImplementation(() => 0);
    vi.spyOn(toasts, "success").mockImplementation(() => 0);
    vi.spyOn(toasts, "info").mockImplementation(() => 0);
  });

  it("uses the server MOVE for the same account and the cross-account path otherwise", async () => {
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([result(1, "moved")]);
    mail.selectedRows = [101, 102];
    await mail.moveSelected("a", "Target");
    expect(same).toHaveBeenCalledExactlyOnceWith("a", "INBOX", [1], "Target");
    expect(across).toHaveBeenCalledExactlyOnceWith("b", "INBOX", [1], "a", "Target");
    expect(mail.messages.map((m) => m.rowId)).toEqual([103]);
  });

  it("moves each message across accounts one at a time and summarises", async () => {
    mail.messages = [row("a", 1, 101), row("a", 2, 102), row("a", 3, 103)];
    const across = vi.spyOn(api, "moveAcrossAccounts").mockImplementation(async (_a, _f, uids) =>
      uids[0] === 1 ? [result(1, "moved")] : uids[0] === 2 ? [result(2, "copiedOnly", "kept")] : [result(3, "failed", "refused")]);
    mail.selectedRows = [101, 102, 103];
    await mail.moveSelected("b", "Dest");
    expect(across.mock.calls.map((c) => c[2])).toEqual([[1], [2], [3]]);
    // Only the moved message leaves the list; copied-only and failed stay.
    expect(mail.messages.map((m) => m.rowId)).toEqual([102, 103]);
    expect(mail.selectedRows).toEqual([102, 103]);
    expect(toasts.error).toHaveBeenCalledWith("1 message moved to Dest (b@x); 1 copied only (the originals were kept); 1 failed: kept");
  });

  it("reports a transport failure as a failed message and keeps it", async () => {
    vi.spyOn(api, "moveAcrossAccounts").mockRejectedValue("offline");
    mail.selectedRows = [102];
    await mail.moveSelected("a", "Target");
    expect(mail.messages).toHaveLength(3);
    expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining("1 failed: offline"));
  });

  it("refuses a destination that is not selectable", async () => {
    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([]);
    mail.selectedRows = [101];
    await mail.moveSelected("b", "Locked");
    expect(across).not.toHaveBeenCalled();
    expect(toasts.error).toHaveBeenCalled();
  });

  it("a single-message move to another account goes through the cross path", async () => {
    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([result(1, "moved")]);
    await mail.moveMessage(101, "Dest", "b");
    expect(across).toHaveBeenCalledExactlyOnceWith("a", "INBOX", [1], "b", "Dest");
    expect(toasts.success).toHaveBeenCalledWith("1 message moved to Dest (b@x)");
  });
});
