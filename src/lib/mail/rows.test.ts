import { describe, expect, it } from "vitest";
import { groupRefs, ingest, isActionable, keyOfRef, reconcile, rowKey } from "./rows";
import { cachedRow, live, raw, ref, unifiedRaw } from "../test-support";

describe("row identity", () => {
  it("a row's id is the interned key of its ref: the same message is always the same id", () => {
    const a = live("a", "INBOX", 1, 5);
    expect(a.ref).toEqual(ref("a", "INBOX", 1, 5));
    expect(rowKey(a)).toBe(keyOfRef(ref("a", "INBOX", 1, 5)));
    expect(rowKey(live("a", "INBOX", 1, 5, { seen: true }))).toBe(rowKey(a));
    expect(rowKey(live("a", "INBOX", 1, 6))).not.toBe(rowKey(a)); // other generation
    expect(rowKey(live("a", "Other", 1, 5))).not.toBe(rowKey(a)); // other folder
    expect(rowKey(live("b", "INBOX", 1, 5))).not.toBe(rowKey(a)); // other account
  });

  it("unified rows carry their own location; folder lists take it from the list context", () => {
    const [u] = ingest([unifiedRaw("b", "Work", 9, 3)]);
    expect(u.ref).toEqual(ref("b", "Work", 9, 3));
    const [f] = ingest([raw(9)], { accountId: "b", folder: "Work", uidValidity: 3 });
    expect(f.ref).toEqual(u.ref);
    expect(rowKey(f)).toBe(rowKey(u));
  });

  it("a row without a generation has no ref and is display-only", () => {
    const [m] = ingest([raw(4)], { accountId: "a", folder: "INBOX", uidValidity: null });
    expect(m.ref).toBeUndefined();
    expect(isActionable(m)).toBe(false);
    expect(isActionable(cachedRow("a", "INBOX", 4, 5))).toBe(false); // header index
    expect(isActionable(live("a", "INBOX", 4, 5))).toBe(true);
  });

  it("two display-only rows of different messages never share an id", () => {
    const rows = ingest([raw(1), raw(2)], { accountId: "a", folder: "INBOX" });
    expect(new Set(rows.map(rowKey)).size).toBe(2);
  });
});

describe("reconcile(prev, next)", () => {
  it("keeps exactly the rows whose ref is in both lists", () => {
    const prev = [live("a", "INBOX", 1, 5), live("a", "INBOX", 2, 5), live("a", "INBOX", 3, 5)];
    const next = [live("a", "INBOX", 3, 5, { seen: true }), live("a", "INBOX", 2, 6), live("a", "INBOX", 9, 5)];
    expect([...reconcile(prev, next)]).toEqual([rowKey(prev[2])]);
  });

  it("display-only rows never survive", () => {
    const a = ingest([raw(1)], { accountId: "a", folder: "INBOX" });
    expect(reconcile(a, a).size).toBe(0);
  });

  it("an empty list keeps nothing", () => {
    expect(reconcile([live("a", "INBOX", 1, 5)], []).size).toBe(0);
  });
});

describe("groupRefs", () => {
  it("groups by folder generation and keeps ids and refs aligned", () => {
    const rows = [live("a", "INBOX", 1, 5), live("b", "INBOX", 1, 5), live("a", "INBOX", 2, 5), live("a", "INBOX", 3, 6)];
    const groups = groupRefs(rows.map((m) => ({ key: rowKey(m), ref: m.ref! })));
    expect(groups.map((g) => g.refs.map((r) => [r.accountId, r.uidValidity, r.uid]))).toEqual([
      [["a", 5, 1], ["a", 5, 2]],
      [["b", 5, 1]],
      [["a", 6, 3]],
    ]);
    expect(groups[0].keys).toEqual([rowKey(rows[0]), rowKey(rows[2])]);
  });
});
