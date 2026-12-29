// Run with `npm test` (vitest). Covers the width-based overflow of the reader toolbars.
import { describe, expect, it } from "vitest";
import { fitToolbar, menuItemsFor, MORE_BUTTON_WIDTH, SEPARATOR_WIDTH, type ToolbarAction } from "./toolbar-overflow";

const action = (id: string, extra: Partial<ToolbarAction> = {}): ToolbarAction => ({ id, label: id, icon: "x", run: () => {}, ...extra });
const divider = (id: string): ToolbarAction => ({ id, label: "", icon: "", separator: true });

// Four 40px actions in priority order (first = most important).
const row = [action("reply"), action("replyAll"), action("forward"), action("print")];
const widths = { reply: 40, replyAll: 40, forward: 40, print: 40 };
const ids = (list: ToolbarAction[]) => list.map((a) => a.id);

describe("fitToolbar", () => {
  it("shows everything and no overflow menu when the bar is unmeasured or wide enough", () => {
    expect(ids(fitToolbar(row, widths, Infinity).visible)).toEqual(["reply", "replyAll", "forward", "print"]);
    expect(fitToolbar(row, widths, Infinity).folded).toEqual([]);
    expect(fitToolbar(row, widths, 160).folded).toEqual([]);
  });

  it("folds the lowest-priority actions first, one by one as the width shrinks", () => {
    // Budget 160 fits all four. 120 leaves room for "···" (39) plus three actions (120 needs 159 total).
    expect(ids(fitToolbar(row, widths, 130).visible)).toEqual(["reply", "replyAll"]);
    expect(ids(fitToolbar(row, widths, 130).folded)).toEqual(["forward", "print"]);
    expect(ids(fitToolbar(row, widths, 90).visible)).toEqual(["reply"]);
    expect(ids(fitToolbar(row, widths, 90).folded)).toEqual(["replyAll", "forward", "print"]);
  });

  it("always folds menuOnly actions, after the ones that did not fit", () => {
    const list = [action("reply"), action("mark", { menuOnly: true }), action("archive"), action("print", { menuOnly: true, startsGroup: true })];
    const wide = fitToolbar(list, widths, Infinity);
    expect(ids(wide.visible)).toEqual(["reply", "archive"]);
    expect(ids(wide.folded)).toEqual(["mark", "print"]);
    expect(ids(fitToolbar(list, { ...widths, archive: 40 }, 85).folded)).toEqual(["archive", "mark", "print"]);
    expect(menuItemsFor(wide.folded).map((i) => !!i.separator)).toEqual([false, true]);
  });

  it("reserves the overflow button's width only when something folds", () => {
    const exact = 40 * 4;
    expect(fitToolbar(row, widths, exact).folded).toEqual([]);
    expect(ids(fitToolbar(row, widths, exact - 1).folded)).toEqual(["print"]);
    expect(MORE_BUTTON_WIDTH).toBeGreaterThan(0);
  });

  it("never shows a later action while an earlier, higher-priority one is folded", () => {
    // A narrow item after a wide one must not jump ahead of it (strict priority prefix).
    const mixed = [action("reply"), action("wide"), action("narrow")];
    const result = fitToolbar(mixed, { reply: 40, wide: 100, narrow: 10 }, 120);
    expect(ids(result.visible)).toEqual(["reply"]);
    expect(ids(result.folded)).toEqual(["wide", "narrow"]);
  });

  it("uses a default width for actions that were never measured", () => {
    const result = fitToolbar(row, {}, 100);
    expect(result.folded.length).toBeGreaterThan(0);
    expect(ids(result.visible)).toEqual(ids(row.slice(0, result.visible.length)));
  });

  it("drops a separator that no visible action follows, and keeps one that does", () => {
    const grouped = [action("reply"), divider("d1"), action("archive"), action("move"), divider("d2"), action("print")];
    const w = { reply: 40, archive: 40, move: 40, print: 40 };
    // Room for reply and the first action of the second group, not the rest.
    const trimmed = fitToolbar(grouped, w, 40 + SEPARATOR_WIDTH + 40 + MORE_BUTTON_WIDTH);
    expect(ids(trimmed.visible)).toEqual(["reply", "d1", "archive"]);
    expect(ids(trimmed.folded)).toEqual(["move", "print"]);
    // Only the separator before the fold survives when nothing after it fits.
    const none = fitToolbar(grouped, w, 40 + SEPARATOR_WIDTH + MORE_BUTTON_WIDTH);
    expect(ids(none.visible)).toEqual(["reply"]);
  });
});

describe("menuItemsFor", () => {
  it("maps folded actions to menu entries with their menu labels, run and submenu", () => {
    const run = () => {};
    const sub = [{ label: "Inbox", run }];
    const items = menuItemsFor([
      action("print", { label: "Print / Save PDF", icon: "printer", disabled: true, run }),
      action("move", { label: "Move", menuLabel: "Move to folder", icon: "move", submenu: sub }),
    ]);
    expect(items).toEqual([
      { label: "Print / Save PDF", icon: "printer", disabled: true, danger: undefined, run },
      { label: "Move to folder", icon: "move", disabled: undefined, submenu: sub },
    ]);
  });
});
