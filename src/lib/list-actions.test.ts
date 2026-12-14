import { describe, expect, it } from "vitest";
import { actionRows, DEFAULT_READING, keyboardRows, filterMessages, listKeyAction, matchesQuickFilter, parseReading, type FilterableMessage } from "./list-actions";

const msg = (row: number, p: Partial<FilterableMessage> = {}): FilterableMessage & { row: number } => ({ row, seen: true, flagged: false, ...p });
const list = [msg(1, { seen: false }), msg(2, { flagged: true }), msg(3, { hasAttachments: true }), msg(4)];
const ids = (l: { row: number }[]) => l.map((m) => m.row);

describe("matchesQuickFilter", () => {
  it("matches all, unread, flagged, and attachments", () => {
    expect(matchesQuickFilter(msg(4), "all")).toBe(true);
    expect(matchesQuickFilter(msg(1, { seen: false }), "unread")).toBe(true);
    expect(matchesQuickFilter(msg(4), "unread")).toBe(false);
    expect(matchesQuickFilter(msg(2, { flagged: true }), "flagged")).toBe(true);
    expect(matchesQuickFilter(msg(4), "flagged")).toBe(false);
    expect(matchesQuickFilter(msg(3, { hasAttachments: true }), "attachments")).toBe(true);
    expect(matchesQuickFilter(msg(4), "attachments")).toBe(false);
  });
});

describe("filterMessages", () => {
  it("returns everything for 'all'", () => expect(ids(filterMessages(list, "all"))).toEqual([1, 2, 3, 4]));
  it("filters unread, flagged and attachments", () => {
    expect(ids(filterMessages(list, "unread"))).toEqual([1]);
    expect(ids(filterMessages(list, "flagged"))).toEqual([2]);
    expect(ids(filterMessages(list, "attachments"))).toEqual([3]);
  });
  it("keeps only the explicitly kept row when it no longer matches", () => {
    expect(ids(filterMessages(list, "unread", (m) => m.row === 4))).toEqual([1, 4]);
    expect(ids(filterMessages(list, "unread", () => false))).toEqual([1]);
  });
  it("does not mutate the input", () => {
    filterMessages(list, "flagged");
    expect(list).toHaveLength(4);
  });
});

describe("actionRows", () => {
  it("uses the selection when the clicked row is part of it", () => expect(actionRows("2", new Set(["1", "2", "3"]))).toEqual(["1", "2", "3"]));
  it("uses only the clicked row otherwise", () => expect(actionRows("9", new Set(["1", "2"]))).toEqual(["9"]));
  it("uses the clicked row with no selection", () => expect(actionRows("9", new Set())).toEqual(["9"]));
});

describe("keyboardRows", () => {
  it("acts on the whole selection, even with no cursor or open message", () => expect(keyboardRows(null, new Set(["1", "2", "3"]))).toEqual(["1", "2", "3"]));
  it("acts on the selection even when the cursor is on another row", () => expect(keyboardRows("9", new Set(["1", "2"]))).toEqual(["1", "2"]));
  it("acts on the cursor row with no selection", () => expect(keyboardRows("9", new Set())).toEqual(["9"]));
  it("acts on nothing with no selection and no cursor", () => expect(keyboardRows(null, new Set())).toEqual([]));
});

describe("parseReading", () => {
  it("defaults on missing or invalid data", () => {
    expect(parseReading(null)).toEqual(DEFAULT_READING);
    expect(parseReading("{nope")).toEqual(DEFAULT_READING);
    expect(parseReading(JSON.stringify({ mode: "weird", seconds: "x" }))).toEqual(DEFAULT_READING);
  });
  it("accepts valid values and clamps seconds", () => {
    expect(parseReading(JSON.stringify({ mode: "delay", seconds: 5 }))).toEqual({ mode: "delay", seconds: 5 });
    expect(parseReading(JSON.stringify({ mode: "manual", seconds: 9999 }))).toEqual({ mode: "manual", seconds: 60 });
    expect(parseReading(JSON.stringify({ mode: "delay", seconds: 0 }))).toEqual({ mode: "delay", seconds: 1 });
  });
  it("has 2 seconds as the default delay", () => expect(DEFAULT_READING.seconds).toBe(2));
});

describe("listKeyAction", () => {
  const ev = (key: string, o: object = {}) => ({ key, ctrlKey: false, metaKey: false, shiftKey: false, altKey: false, ...o });
  it("maps Ctrl/Cmd+A to select all", () => {
    expect(listKeyAction(ev("a", { ctrlKey: true }), false, 0)).toBe("selectAll");
    expect(listKeyAction(ev("A", { metaKey: true }), false, 0)).toBe("selectAll");
  });
  it("maps Escape to clear only when something is selected", () => {
    expect(listKeyAction(ev("Escape"), false, 2)).toBe("clearSelection");
    expect(listKeyAction(ev("Escape"), false, 0)).toBeNull();
  });
  it("never acts while typing", () => {
    expect(listKeyAction(ev("a", { ctrlKey: true }), true, 3)).toBeNull();
    expect(listKeyAction(ev("Escape"), true, 3)).toBeNull();
  });
  it("ignores other combos", () => {
    expect(listKeyAction(ev("a"), false, 1)).toBeNull();
    expect(listKeyAction(ev("a", { ctrlKey: true, shiftKey: true }), false, 1)).toBeNull();
    expect(listKeyAction(ev("a", { ctrlKey: true, altKey: true }), false, 1)).toBeNull();
  });
});
