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
  accountId, folder: "INBOX", uidValidity: 5, uid, rowId, subject: `M${rowId}`, from: [], to: [], date: null,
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
    expect(crossMoveSummary(tallyResults([result(1, "copiedOnly", "no UIDPLUS")]), "X")).toEqual({
      en: "1 copied only, the originals were kept (no UIDPLUS)",
      es: "1 solo copiados, se conservaron los originales (no UIDPLUS)",
      kind: "info",
    });
  });

  it("attributes each reason to its own outcome group", () => {
    const mixed = tallyResults([result(1, "moved"), result(2, "copiedOnly", "kept: no UIDPLUS"), result(3, "failed", "too big"), result(4, "failed", "other")]);
    expect(mixed.reasons).toEqual({ copiedOnly: "kept: no UIDPLUS", failed: "too big" });
    const s = crossMoveSummary(mixed, "X");
    expect(s.kind).toBe("error");
    expect(s.en).toBe("1 message moved to X; 1 copied only, the originals were kept (kept: no UIDPLUS); 2 failed (too big)");
    expect(s.es).toContain("2 fallaron (too big)");
    // A failure reason never leaks onto a copied-only group.
    const copiedFirst = tallyResults([result(1, "failed", "refused"), result(2, "copiedOnly")]);
    expect(crossMoveSummary(copiedFirst, "X").en).toBe("1 copied only, the originals were kept; 1 failed (refused)");
  });

  it("reports an expunge refused or unconfirmed removal as an error, never as moved or kept", () => {
    const marked = crossMoveSummary(tallyResults([result(1, "markedDeleted", "internal reason")]), "X");
    expect(marked.kind).toBe("error");
    expect(marked.en).toBe("1 copied, but the server did not remove the original (it is marked deleted)");
    expect(marked.es).toBe("1 copiados, pero el servidor no eliminó el original (quedó marcado como eliminado)");
    const unknown = crossMoveSummary(tallyResults([result(1, "removalUnconfirmed")]), "X");
    expect(unknown.kind).toBe("error");
    expect(unknown.en).toBe("1 copied, but removing the original could not be confirmed (check the source folder)");
    expect(unknown.es).toBe("1 copiados, pero no se pudo confirmar que el original se eliminó (revisa la carpeta de origen)");
    expect(unknown.en).not.toContain("kept");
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
    expect(same).toHaveBeenCalledExactlyOnceWith("a", "INBOX", [1], "Target", 5);
    expect(across).toHaveBeenCalledExactlyOnceWith("b", "INBOX", [1], 5, "a", "Target");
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
    expect(toasts.error).toHaveBeenCalledWith("1 message moved to Dest (b@x); 1 copied only, the originals were kept (kept); 1 failed (refused)");
  });

  it("reports a transport failure as a failed message and keeps it", async () => {
    vi.spyOn(api, "moveAcrossAccounts").mockRejectedValue("offline");
    mail.selectedRows = [102];
    await mail.moveSelected("a", "Target");
    expect(mail.messages).toHaveLength(3);
    expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining("1 failed (offline)"));
  });

  it("keeps the row of a message whose removal was refused or unconfirmed", async () => {
    vi.spyOn(api, "moveAcrossAccounts").mockImplementation(async (_a, _f, uids) => [result(uids[0], uids[0] === 1 ? "markedDeleted" : "removalUnconfirmed", "x")]);
    mail.messages = [row("a", 1, 101), row("a", 2, 102)];
    mail.selectedRows = [101, 102];
    await mail.moveSelected("b", "Dest");
    expect(mail.messages.map((m) => m.rowId)).toEqual([101, 102]);
    expect(mail.selectedRows).toEqual([101, 102]);
    expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining("1 copied, but the server did not remove the original"));
  });

  it("passes the listed generation of each source folder", async () => {
    const across = vi.spyOn(api, "moveAcrossAccounts").mockImplementation(async (_a, _f, uids) => [result(uids[0], "moved")]);
    mail.messages = [{ ...row("a", 1, 101), uidValidity: 11 }, { ...row("b", 1, 102), uidValidity: 22 }];
    mail.selectedRows = [101, 102];
    mail.folders = { ...mail.folders, c: [folder("Dest")] };
    mail.accounts = [...mail.accounts, { id: "c", email: "c@x" }] as typeof mail.accounts;
    await mail.moveSelected("c", "Dest");
    expect(across.mock.calls.map((c) => [c[0], c[3]])).toEqual([["a", 11], ["b", 22]]);
  });

  it("does not move rows that carry no generation, and asks for a refresh", async () => {
    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([]);
    mail.messages = [{ ...row("a", 1, 101), uidValidity: undefined }];
    mail.selectedRows = [101];
    await mail.moveSelected("b", "Dest");
    expect(across).not.toHaveBeenCalled();
    expect(mail.messages).toHaveLength(1);
    expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining("Refresh it and try again"));
  });

  it("shows a stale-generation refusal from the server and keeps the message", async () => {
    vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([result(1, "failed", "The folder changed on the server since the list was loaded. Refresh the list and try again.")]);
    mail.selectedRows = [101];
    await mail.moveSelected("b", "Dest");
    expect(mail.messages.map((m) => m.rowId)).toContain(101);
    expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining("Refresh the list"));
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
    expect(across).toHaveBeenCalledExactlyOnceWith("a", "INBOX", [1], 5, "b", "Dest");
    expect(toasts.success).toHaveBeenCalledWith("1 message moved to Dest (b@x)");
  });
});
