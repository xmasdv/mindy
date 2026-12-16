import { describe, expect, it } from "vitest";
import type { ImportPreview, PreviewRow } from "#lib/ipc-types.generated";
import { actionFor, chipCounts, decisionsFor, filterRows, placeKey, problemKey, statusKey, willWriteTotal } from "./import";

function row(index: number, status: PreviewRow["status"], extra: Partial<PreviewRow> = {}): PreviewRow {
  return { index, line: index + 2, status, problem: null, name: `Persona ${index}`, email: `p${index}@example.com`, matches: null, ...extra };
}

const ROWS: PreviewRow[] = [
  row(0, "new"),
  row(1, "duplicate", { matches: "Ana García" }),
  row(2, "new", { problem: "invalid_value", email: null }),
  row(3, "duplicate", { matches: "Sofía Ortiz" }),
  row(4, "dropped", { problem: "no_name", name: "", email: null }),
];

const PREVIEW: Pick<ImportPreview, "total" | "newCount" | "duplicateCount" | "problemCount"> = {
  total: 5,
  newCount: 2,
  duplicateCount: 2,
  problemCount: 2,
};

describe("filterRows", () => {
  it("shows every row, or only the rows of one status or problem", () => {
    expect(filterRows(ROWS, "all")).toHaveLength(5);
    expect(filterRows(ROWS, "new").map((r) => r.index)).toEqual([0, 2]);
    expect(filterRows(ROWS, "duplicate").map((r) => r.index)).toEqual([1, 3]);
    expect(filterRows(ROWS, "problem").map((r) => r.index)).toEqual([2, 4]);
  });

  it("keeps file order", () => {
    expect(filterRows(ROWS, "problem").map((r) => r.line)).toEqual([4, 6]);
  });
});

describe("chipCounts", () => {
  it("uses the backend totals, so a truncated list still shows exact counts", () => {
    expect(chipCounts({ ...PREVIEW, total: 25_000, newCount: 20_000, duplicateCount: 4_000, problemCount: 1_000 })).toEqual({
      all: 25_000,
      new: 20_000,
      duplicate: 4_000,
      problem: 1_000,
    });
  });
});

describe("the default choice and the per-row overrides", () => {
  it("a duplicate takes its own choice, else the default", () => {
    expect(actionFor(ROWS[1], "merge", {})).toBe("merge");
    expect(actionFor(ROWS[1], "merge", { 1: "skip" })).toBe("skip");
  });

  it("merge and keep-both write, skip writes nothing; a dropped row never writes", () => {
    expect(willWriteTotal(PREVIEW, ROWS, "merge", {})).toBe(4);
    expect(willWriteTotal(PREVIEW, ROWS, "skip", {})).toBe(2);
    expect(willWriteTotal(PREVIEW, ROWS, "keep_both", {})).toBe(4);
  });

  it("a per-row choice changes only that row's contribution", () => {
    expect(willWriteTotal(PREVIEW, ROWS, "merge", { 1: "skip" })).toBe(3);
    expect(willWriteTotal(PREVIEW, ROWS, "skip", { 3: "keep_both" })).toBe(3);
    expect(willWriteTotal(PREVIEW, ROWS, "merge", { 1: "merge" })).toBe(4);
  });

  it("counts a truncated list through the backend totals plus the changed rows", () => {
    const big = { newCount: 1_500, duplicateCount: 800 };
    expect(willWriteTotal(big, ROWS.slice(0, 2), "merge", {})).toBe(2_300);
    expect(willWriteTotal(big, ROWS.slice(0, 2), "merge", { 1: "skip" })).toBe(2_299);
  });

  it("sends only the changed rows, in row order", () => {
    expect(decisionsFor({ 3: "skip", 1: "keep_both" })).toEqual([
      { index: 1, action: "keep_both" },
      { index: 3, action: "skip" },
    ]);
    expect(decisionsFor({})).toEqual([]);
  });
});

describe("messages", () => {
  it("names the place of a row as a card for vCard and a line for CSV", () => {
    expect(placeKey("vcard")).toBe("contacts.import.rowCard");
    expect(placeKey("google")).toBe("contacts.import.rowLine");
    expect(placeKey("outlook")).toBe("contacts.import.rowLine");
  });

  it("has a message for every status and every problem", () => {
    expect(statusKey("dropped")).toBe("contacts.import.status.dropped");
    expect(problemKey("no_name")).toBe("contacts.import.problem.no_name");
    expect(problemKey("photo_too_large")).toBe("contacts.import.problem.photo_too_large");
    expect(problemKey("bad_birthday")).toBe("contacts.import.problem.bad_birthday");
  });
});
