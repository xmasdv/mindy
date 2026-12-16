import { describe, expect, it } from "vitest";
import { byNewest, folderRows, groupRefs, hasGeneration, indexRows, isActionable, reconcile, unifiedRows } from "./rows";
import { refKey } from "../types";
import { cachedRow, live, raw, ref, unifiedRaw } from "../test-support";

describe("row identity", () => {
  it("a live row's id is the key of its ref: the same message is always the same id, nothing is interned", () => {
    const a = live("a", "INBOX", 1, 5);
    expect(a.state === "live" && a.ref).toEqual(ref("a", "INBOX", 1, 5));
    expect(a.id).toBe(refKey(ref("a", "INBOX", 1, 5)));
    expect(live("a", "INBOX", 1, 5, { seen: true }).id).toBe(a.id);
    expect(live("a", "INBOX", 1, 6).id).not.toBe(a.id); // other generation
    expect(live("a", "Other", 1, 5).id).not.toBe(a.id); // other folder
    expect(live("b", "INBOX", 1, 5).id).not.toBe(a.id); // other account
  });

  it("a row keeps no flattened copy of its identity: only the ref (live) or a display location", () => {
    const [u] = unifiedRows([unifiedRaw("b", "Work", 9, 3)]);
    expect(u.state).toBe("live");
    expect(u).not.toHaveProperty("uid");
    expect(u).not.toHaveProperty("accountId");
    expect(u).not.toHaveProperty("uidValidity");
  });

  it("unified rows carry their own location; folder lists take it from the list context", () => {
    const [u] = unifiedRows([unifiedRaw("b", "Work", 9, 3)]);
    const [f] = folderRows([raw(9)], { accountId: "b", folder: "Work", uidValidity: 3 });
    expect(u.state === "live" && u.ref).toEqual(ref("b", "Work", 9, 3));
    expect(f.id).toBe(u.id);
  });

  it("a row without a generation is a display row with no ref", () => {
    const [m] = folderRows([raw(4)], { accountId: "a", folder: "INBOX", uidValidity: null });
    expect(m).toMatchObject({ state: "display", source: "unbound", accountId: "a", folder: "INBOX", uid: 4 });
    expect(m).not.toHaveProperty("ref");
    expect(isActionable(m)).toBe(false);
    expect(isActionable(cachedRow("a", "INBOX", 4, 5))).toBe(false); // header index
    expect(isActionable(live("a", "INBOX", 4, 5))).toBe(true);
  });

  it("an index row has the id of the live row of the same message, so the server list replaces it in place", () => {
    const [i] = indexRows({ uidValidity: 5, messages: [{ uid: 4, subject: "s", from: [], date: null, seen: true, flagged: false, answered: false, hasAttachments: false, senderVerified: true }] }, "a", "INBOX");
    expect(i).toMatchObject({ state: "display", source: "index", to: [], size: 0, senderVerified: true });
    expect(i.id).toBe(live("a", "INBOX", 4, 5).id);
  });

  it("two display-only rows of different messages never share an id", () => {
    const rows = folderRows([raw(1), raw(2)], { accountId: "a", folder: "INBOX", uidValidity: null });
    expect(new Set(rows.map((m) => m.id)).size).toBe(2);
  });
});

describe("reconcile(prev, next)", () => {
  it("keeps exactly the rows whose identity is in both lists", () => {
    const prev = [live("a", "INBOX", 1, 5), live("a", "INBOX", 2, 5), live("a", "INBOX", 3, 5)];
    const next = [live("a", "INBOX", 3, 5, { seen: true }), live("a", "INBOX", 2, 6), live("a", "INBOX", 9, 5)];
    expect([...reconcile(prev, next)]).toEqual([prev[2].id]);
  });

  it("a header-index row survives into the live row of the same message", () => {
    expect([...reconcile([cachedRow("a", "INBOX", 1, 5)], [live("a", "INBOX", 1, 5)])]).toEqual([live("a", "INBOX", 1, 5).id]);
  });

  it("rows without a known generation never survive", () => {
    const a = folderRows([raw(1)], { accountId: "a", folder: "INBOX", uidValidity: null });
    expect(hasGeneration(a[0])).toBe(false);
    expect(reconcile(a, a).size).toBe(0);
  });

  it("an empty list keeps nothing", () => {
    expect(reconcile([live("a", "INBOX", 1, 5)], []).size).toBe(0);
  });
});

describe("groupRefs", () => {
  it("groups by folder generation and keeps ids and refs aligned", () => {
    const rows = [live("a", "INBOX", 1, 5), live("b", "INBOX", 1, 5), live("a", "INBOX", 2, 5), live("a", "INBOX", 3, 6)];
    const groups = groupRefs(rows.map((m) => ({ key: m.id, ref: (m as { ref: ReturnType<typeof ref> }).ref })));
    expect(groups.map((g) => g.refs.map((r) => [r.accountId, r.uidValidity, r.uid]))).toEqual([
      [["a", 5, 1], ["a", 5, 2]],
      [["b", 5, 1]],
      [["a", 6, 3]],
    ]);
    expect(groups[0].keys).toEqual([rows[0].id, rows[2].id]);
  });
});

describe("byNewest", () => {
  it("sorts dated messages newest first, undated messages last, then tie-breaks by uid desc and accountId asc", () => {
    const datedOld = live("b", "INBOX", 10, 1, { date: "2025-01-01T10:00:00Z" });
    const datedNew = live("a", "INBOX", 5, 1, { date: "2025-01-02T10:00:00Z" });
    const undatedHighUid = live("a", "INBOX", 999, 1, { date: null });
    const undatedLowUidB = live("b", "INBOX", 10, 1, { date: null });
    const undatedLowUidA = live("a", "INBOX", 10, 1, { date: null });
    const sameDateSameUidZ = live("z", "INBOX", 50, 1, { date: "2025-01-01T12:00:00Z" });
    const sameDateSameUidA = live("a", "INBOX", 50, 1, { date: "2025-01-01T12:00:00Z" });

    const sorted = [
      undatedHighUid,
      undatedLowUidB,
      datedOld,
      sameDateSameUidZ,
      undatedLowUidA,
      datedNew,
      sameDateSameUidA,
    ].sort(byNewest);

    expect(sorted).toEqual([
      datedNew,
      sameDateSameUidA,
      sameDateSameUidZ,
      datedOld,
      undatedHighUid,
      undatedLowUidA,
      undatedLowUidB,
    ]);
  });
});
