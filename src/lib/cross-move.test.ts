import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { crossMoveProgress, crossMoveSummary, isCrossAccount, moveGroups, tallyResults } from "./move-targets";
import type { Folder, FolderRole, MoveResult } from "./types";
import type { ErrorReason } from "./errors";
import { select, keysOf, live, ref, resetStore, typedError } from "./test-support";

const locale = vi.hoisted(() => ({ value: "en" as "en" | "es-419" }));
vi.mock("#lib/locale.svelte", () => ({
  tr: (en: string, es: string) => (locale.value === "en" ? en : es),
  currentLocale: () => locale.value,
}));

const folder = (path: string, selectable = true, role: FolderRole | null = null): Folder => ({ path, name: path, delimiter: "/", role, selectable });
const row = (accountId: string, uid: number, validity: number | null = 5) => live(accountId, "INBOX", uid, validity);
const result = (uid: number, status: MoveResult["status"], reason?: ErrorReason): MoveResult => ({ uid, status, ...(reason ? { reason } : {}) });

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
    expect(crossMoveSummary(tallyResults([result(1, "copiedOnly", { kind: "refused", detail: "needs_uidplus" })]), "X")).toEqual({
      en: "1 copied only, the originals were kept (This server doesn't support UIDPLUS, which Mindy needs to do this safely.)",
      es: "1 solo copiados, se conservaron los originales (This server doesn't support UIDPLUS, which Mindy needs to do this safely.)",
      kind: "info",
    });
  });

  it("attributes each reason to its own outcome group", () => {
    const mixed = tallyResults([result(1, "moved"), result(2, "copiedOnly", { kind: "refused" }), result(3, "failed", { kind: "too_large" }), result(4, "failed", { kind: "timeout" })]);
    expect(mixed.reasons).toEqual({ copiedOnly: "The server refused the request.", failed: "This is too large to open." });
    const s = crossMoveSummary(mixed, "X");
    expect(s.kind).toBe("error");
    expect(s.en).toBe("1 message moved to X; 1 copied only, the originals were kept (The server refused the request.); 2 failed (This is too large to open.)");
    expect(s.es).toContain("2 fallaron (This is too large to open.)");
    // A failure reason never leaks onto a copied-only group.
    const copiedFirst = tallyResults([result(1, "failed", { kind: "refused" }), result(2, "copiedOnly")]);
    expect(crossMoveSummary(copiedFirst, "X").en).toBe("1 copied only, the originals were kept; 1 failed (The server refused the request.)");
  });

  it("reports an expunge refused or unconfirmed removal as an error, never as moved or kept", () => {
    const marked = crossMoveSummary(tallyResults([result(1, "markedDeleted", { kind: "unknown", detail: "internal" })]), "X");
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
  let k: string[] = [];
  const seed = (rows = [row("a", 1), row("b", 1), row("a", 2)]) => {
    mail.list.messages = rows;
    mail.list.total = rows.length;
    k = keysOf(rows);
  };
  beforeEach(() => {
    vi.restoreAllMocks();
    resetStore(mail);
    locale.value = "en";
    mail.list.unified = true;
    mail.list.current = null;
    mail.accounts.items = [{ id: "a", email: "a@x" }, { id: "b", email: "b@x" }] as typeof mail.accounts.items;
    seed();
    mail.accounts.folders = { a: [folder("Target")], b: [folder("Dest"), folder("Locked", false)] };
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    vi.spyOn(toasts, "error").mockImplementation(() => 0);
    vi.spyOn(toasts, "success").mockImplementation(() => 0);
    vi.spyOn(toasts, "info").mockImplementation(() => 0);
  });

  it("uses the server MOVE for the same account and the cross-account path otherwise", async () => {
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([result(1, "moved")]);
    select(mail, [k[0], k[1]]);
    await mail.moveSelected("a", "Target");
    expect(same).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 1, 5)], "Target");
    expect(across).toHaveBeenCalledExactlyOnceWith([ref("b", "INBOX", 1, 5)], "a", "Target");
    expect(keysOf(mail.list.messages)).toEqual([k[2]]);
  });

  it("moves each message across accounts one at a time and summarises", async () => {
    seed([row("a", 1), row("a", 2), row("a", 3)]);
    const across = vi.spyOn(api, "moveAcrossAccounts").mockImplementation(async (refs) =>
      refs[0].uid === 1 ? [result(1, "moved")] : refs[0].uid === 2 ? [result(2, "copiedOnly", { kind: "refused" })] : [result(3, "failed", { kind: "timeout" })]);
    select(mail, [...k]);
    await mail.moveSelected("b", "Dest");
    expect(across.mock.calls.map((c) => c[0].map((r) => r.uid))).toEqual([[1], [2], [3]]);
    // Only the moved message leaves the list; copied-only and failed stay.
    expect(keysOf(mail.list.messages)).toEqual([k[1], k[2]]);
    expect([...mail.selection.selected]).toEqual([k[1], k[2]]);
    expect(toasts.error).toHaveBeenCalledWith("1 message moved to Dest (b@x); 1 copied only, the originals were kept (The server refused the request.); 1 failed (The server took too long to answer. Try again.)");
  });

  it("reports a transport failure as a failed message and keeps it", async () => {
    vi.spyOn(api, "moveAcrossAccounts").mockRejectedValue(typedError("network", "offline"));
    select(mail, [k[1]]);
    await mail.moveSelected("a", "Target");
    expect(mail.list.messages).toHaveLength(3);
    expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining("1 failed (Could not reach the server. Check your connection.)"));
  });

  it("keeps the row of a message whose removal was refused or unconfirmed", async () => {
    vi.spyOn(api, "moveAcrossAccounts").mockImplementation(async (refs) => [result(refs[0].uid, refs[0].uid === 1 ? "markedDeleted" : "removalUnconfirmed", { kind: "unknown" })]);
    seed([row("a", 1), row("a", 2)]);
    select(mail, [...k]);
    await mail.moveSelected("b", "Dest");
    expect(keysOf(mail.list.messages)).toEqual(k);
    expect([...mail.selection.selected]).toEqual(k);
    expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining("1 copied, but the server did not remove the original"));
  });

  it("passes the listed generation of each source folder", async () => {
    const across = vi.spyOn(api, "moveAcrossAccounts").mockImplementation(async (refs) => [result(refs[0].uid, "moved")]);
    seed([row("a", 1, 11), row("b", 1, 22)]);
    select(mail, [...k]);
    mail.accounts.folders = { ...mail.accounts.folders, c: [folder("Dest")] };
    mail.accounts.items = [...mail.accounts.items, { id: "c", email: "c@x" }] as typeof mail.accounts.items;
    await mail.moveSelected("c", "Dest");
    expect(across.mock.calls.map((c) => [c[0][0].accountId, c[0][0].uidValidity])).toEqual([["a", 11], ["b", 22]]);
  });

  it("does not move rows that carry no generation, and asks for a refresh", async () => {
    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([]);
    vi.spyOn(mail, "loadList").mockResolvedValue();
    seed([row("a", 1, null)]);
    select(mail, [k[0]]);
    await mail.moveSelected("b", "Dest");
    expect(across).not.toHaveBeenCalled();
    expect(mail.list.messages).toHaveLength(1);
    expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining("nothing was changed"));
  });

  it("shows a stale-generation refusal from the server and keeps the message", async () => {
    vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([result(1, "failed", { kind: "stale_folder" })]);
    select(mail, [k[0]]);
    await mail.moveSelected("b", "Dest");
    expect(keysOf(mail.list.messages)).toContain(k[0]);
    expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining("Refresh the list"));
  });

  it("refuses a destination that is not selectable", async () => {
    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([]);
    select(mail, [k[0]]);
    await mail.moveSelected("b", "Locked");
    expect(across).not.toHaveBeenCalled();
    expect(toasts.error).toHaveBeenCalled();
  });

  it("a single-message move to another account goes through the cross path", async () => {
    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([result(1, "moved")]);
    await mail.moveSelected("b", "Dest", [k[0]]);
    expect(across).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 1, 5)], "b", "Dest");
    expect(toasts.success).toHaveBeenCalledWith("1 message moved to Dest (b@x)");
  });
});
