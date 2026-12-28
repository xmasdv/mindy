// Run with `npm test` (vitest). Covers the pure matcher in shortcuts.ts.
import { describe, expect, it } from "vitest";
import { blocksWebViewDefault, matchShortcut, parsePreset, PRESETS, shortcutsFor, SHORTCUTS, type KeyLike, type ShortcutContext, type ShortcutPreset } from "./shortcuts";

const idle: ShortcutContext = { typing: false, modalOpen: false };
const key = (k: string, mods: Partial<KeyLike> = {}): KeyLike => ({
  key: k,
  ctrlKey: false,
  metaKey: false,
  shiftKey: false,
  altKey: false,
  ...mods,
});

describe("matchShortcut", () => {
  it("opens the contacts window with Ctrl+K in every preset, and Ctrl+F still searches", () => {
    for (const preset of ["mindy", "outlook", "gmail"] as const) {
      expect(matchShortcut(key("k", { ctrlKey: true }), idle, preset)?.id).toBe("contacts");
      expect(matchShortcut(key("k", { ctrlKey: true }), idle, preset)?.run).toBe(true);
    }
    expect(matchShortcut(key("f", { ctrlKey: true }), idle, "mindy")?.id).toBe("search");
  });

  it("opens the command palette with Ctrl+Shift+P / Cmd+Shift+P in every preset without clashing with Ctrl+P print", () => {
    for (const preset of ["mindy", "outlook", "gmail"] as const) {
      expect(matchShortcut(key("P", { ctrlKey: true, shiftKey: true }), idle, preset)).toEqual({
        id: "commandPalette",
        preventDefault: true,
        run: true,
      });
      expect(matchShortcut(key("p", { metaKey: true, shiftKey: true }), idle, preset)).toEqual({
        id: "commandPalette",
        preventDefault: true,
        run: true,
      });
      expect(matchShortcut(key("p", { ctrlKey: true }), idle, preset)?.id).toBe("print");
    }
  });

  it("maps the ctrl shortcuts", () => {
    const ctrl = { ctrlKey: true };
    const cases: [KeyLike, string][] = [
      [key("n", ctrl), "newMessage"],
      [key("m", ctrl), "newMessage"],
      [key("r", ctrl), "reply"],
      [key("R", { ...ctrl, shiftKey: true }), "replyAll"],
      [key("l", ctrl), "forward"],
      [key("k", ctrl), "contacts"],
      [key("f", ctrl), "search"],
      [key("t", ctrl), "refresh"],
      [key("F5"), "refresh"],
      [key("\\", ctrl), "toggleSidebar"],
      [key("/", ctrl), "help"],
      [key("?", { shiftKey: true }), "help"],
    ];
    for (const [event, id] of cases) expect(matchShortcut(event, idle)?.id, `${event.key}`).toBe(id);
  });

  it("maps single keys", () => {
    expect(matchShortcut(key("m"), idle)?.id).toBe("toggleRead");
    expect(matchShortcut(key("s"), idle)?.id).toBe("toggleStar");
    expect(matchShortcut(key("Delete"), idle)?.id).toBe("delete");
    expect(matchShortcut(key("j"), idle)?.id).toBe("next");
    expect(matchShortcut(key("ArrowUp"), idle)?.id).toBe("previous");
    expect(matchShortcut(key("Enter"), idle)?.id).toBe("open");
  });

  it("always prevents the WebView default and still runs ctrl shortcuts while typing", () => {
    const typing = { typing: true, modalOpen: false };
    const m = matchShortcut(key("f", { ctrlKey: true }), typing);
    expect(m).toEqual({ id: "search", preventDefault: true, run: true });
  });

  it("does not run single keys while typing", () => {
    const typing = { typing: true, modalOpen: false };
    for (const k of ["m", "s", "j", "k", "Delete", "Enter", "/", "?"]) {
      const m = matchShortcut(key(k, k === "?" ? { shiftKey: true } : {}), typing);
      expect(m?.run, k).toBe(false);
    }
  });

  it("runs nothing while a dialog or the composer is open, but still blocks defaults", () => {
    const modal = { typing: false, modalOpen: true };
    for (const event of [key("m"), key("s"), key("Delete"), key("r", { ctrlKey: true }), key("n", { ctrlKey: true }), key("F5")]) {
      const m = matchShortcut(event, modal);
      expect(m?.run, event.key).toBe(false);
      expect(m?.preventDefault, event.key).toBe(true);
    }
  });

  it("leaves Escape and Ctrl+Enter to the dialog and composer", () => {
    expect(matchShortcut(key("Enter", { ctrlKey: true }), idle)).toMatchObject({ id: "send", run: false });
    expect(matchShortcut(key("Escape"), { typing: false, modalOpen: true })?.run).toBe(false);
    expect(matchShortcut(key("Escape"), idle)).toMatchObject({ id: "closeDialog", run: true });
  });

  it("ignores unmapped keys, Alt combos, and wrong modifiers", () => {
    expect(matchShortcut(key("x"), idle)).toBeNull();
    expect(matchShortcut(key("r"), idle)).toBeNull();
    expect(matchShortcut(key("r", { ctrlKey: true, altKey: true }), idle)).toBeNull();
    expect(matchShortcut(key("m", { shiftKey: true }), idle)).toBeNull();
    expect(matchShortcut(key("c"), idle)).toBeNull();
  });

  it("has no duplicate combos across shortcuts", () => {
    const seen = new Set<string>();
    for (const s of SHORTCUTS) {
      for (const c of s.combos) {
        const id = `${c.ctrl ? "C" : ""}${c.shift ? "S" : ""}:${c.key.toLowerCase()}`;
        expect(seen.has(id), id).toBe(false);
        seen.add(id);
      }
      expect(s.display.length).toBe(s.combos.length);
    }
  });
});

describe("shortcut presets", () => {
  const ctrl = { ctrlKey: true };
  const typing = { typing: true, modalOpen: false };
  const modal = { typing: false, modalOpen: true };
  const id = (preset: ShortcutPreset, event: KeyLike, ctx = idle) => matchShortcut(event, ctx, preset)?.id ?? null;

  it("parses stored values and falls back to Mindy", () => {
    expect(parsePreset("outlook")).toBe("outlook");
    expect(parsePreset("gmail")).toBe("gmail");
    expect(parsePreset("mindy")).toBe("mindy");
    for (const bad of [null, undefined, "", "vim", 3]) expect(parsePreset(bad)).toBe("mindy");
  });

  it("uses the Mindy map by default", () => {
    expect(matchShortcut(key("m"), idle)?.id).toBe("toggleRead");
    expect(shortcutsFor("mindy")).toBe(SHORTCUTS);
  });

  it("maps the Outlook preset", () => {
    const cases: [KeyLike, string][] = [
      [key("r", ctrl), "reply"],
      [key("R", { ...ctrl, shiftKey: true }), "replyAll"],
      [key("f", ctrl), "forward"],
      [key("q", ctrl), "markRead"],
      [key("u", ctrl), "markUnread"],
      [key("Delete"), "delete"],
      [key("Backspace"), "archive"],
      [key("V", { ...ctrl, shiftKey: true }), "move"],
      [key("e", ctrl), "search"],
      [key("n", ctrl), "newMessage"],
      [key("Enter", ctrl), "send"],
      [key("ArrowDown"), "next"],
    ];
    for (const [event, expected] of cases) expect(id("outlook", event), event.key).toBe(expected);
    // Mindy-only keys are free in this preset.
    expect(id("outlook", key("m"))).toBeNull();
    expect(id("outlook", key("l", ctrl))).toBeNull();
  });

  it("maps the Gmail preset", () => {
    const cases: [KeyLike, string][] = [
      [key("c"), "newMessage"],
      [key("r"), "reply"],
      [key("a"), "replyAll"],
      [key("f"), "forward"],
      [key("e"), "archive"],
      [key("#", { shiftKey: true }), "delete"],
      [key("#"), "delete"],
      [key("j"), "next"],
      [key("k"), "previous"],
      [key("o"), "open"],
      [key("Enter"), "open"],
      [key("s"), "toggleStar"],
      [key("I", { shiftKey: true }), "markRead"],
      [key("U", { shiftKey: true }), "markUnread"],
      [key("/"), "search"],
      [key("x"), "toggleSelect"],
      [key("?", { shiftKey: true }), "help"],
    ];
    for (const [event, expected] of cases) expect(id("gmail", event), event.key).toBe(expected);
    expect(id("gmail", key("i"))).toBeNull();
    expect(id("gmail", key("m"))).toBeNull();
    expect(id("gmail", key("r", ctrl))).toBeNull();
  });

  it("never runs single-key shortcuts while typing, in any preset", () => {
    const singles: Record<ShortcutPreset, KeyLike[]> = {
      mindy: [key("m"), key("s"), key("j"), key("Delete"), key("/")],
      outlook: [key("Delete"), key("Backspace"), key("Insert"), key("Enter")],
      gmail: [key("c"), key("r"), key("a"), key("f"), key("e"), key("#"), key("j"), key("k"), key("o"), key("s"), key("x"), key("/"), key("I", { shiftKey: true }), key("U", { shiftKey: true })],
    };
    for (const preset of PRESETS) {
      for (const event of singles[preset]) {
        const m = matchShortcut(event, typing, preset);
        expect(m, `${preset} ${event.key}`).not.toBeNull();
        expect(m?.run, `${preset} ${event.key}`).toBe(false);
        expect(matchShortcut(event, modal, preset)?.run, `modal ${preset} ${event.key}`).toBe(false);
      }
    }
  });

  it("runs single-key shortcuts when idle", () => {
    expect(matchShortcut(key("c"), idle, "gmail")?.run).toBe(true);
    expect(matchShortcut(key("Backspace"), idle, "outlook")?.run).toBe(true);
  });

  it("still runs Ctrl shortcuts while typing in the Outlook preset", () => {
    expect(matchShortcut(key("e", ctrl), typing, "outlook")).toEqual({ id: "search", preventDefault: true, run: true });
  });

  it("has no duplicate combos in any preset and one display per combo", () => {
    for (const preset of PRESETS) {
      const seen = new Set<string>();
      for (const s of shortcutsFor(preset)) {
        expect(s.display.length, s.id).toBe(s.combos.length);
        for (const combo of s.combos) {
          const k = `${combo.ctrl ? "C" : ""}${combo.shift ? "S" : ""}:${combo.key.toLowerCase()}`;
          expect(seen.has(k), `${preset} ${k}`).toBe(false);
          seen.add(k);
        }
      }
    }
  });

  it("runs Ctrl+N / Ctrl+M newMessage when only a composer is open, but not when another dialog is open or for unmodified Gmail c", () => {
    const composerOnly = { typing: true, modalOpen: true, composerOnly: true };
    const otherDialog = { typing: true, modalOpen: true, composerOnly: false };

    expect(matchShortcut(key("n", ctrl), composerOnly, "mindy")?.run).toBe(true);
    expect(matchShortcut(key("m", ctrl), composerOnly, "mindy")?.run).toBe(true);
    expect(matchShortcut(key("n", ctrl), composerOnly, "outlook")?.run).toBe(true);
    expect(matchShortcut(key("c"), composerOnly, "gmail")?.run).toBe(false);

    expect(matchShortcut(key("n", ctrl), otherDialog, "mindy")?.run).toBe(false);
    expect(matchShortcut(key("m", ctrl), otherDialog, "mindy")?.run).toBe(false);
  });

  it("keeps WebView defaults blocked for unmapped reserved keys", () => {
    expect(matchShortcut(key("r", ctrl), idle, "gmail")).toBeNull();
    expect(blocksWebViewDefault(key("r", ctrl))).toBe(true);
    expect(blocksWebViewDefault(key("R", { ...ctrl, shiftKey: true }))).toBe(true);
    expect(blocksWebViewDefault(key("f", { metaKey: true }))).toBe(true);
    expect(blocksWebViewDefault(key("F5"))).toBe(true);
    expect(blocksWebViewDefault(key("r"))).toBe(false);
    expect(blocksWebViewDefault(key("c", ctrl))).toBe(false);
    expect(blocksWebViewDefault(key("r", { ...ctrl, altKey: true }))).toBe(false);
  });

  it("maps Ctrl+Z and Cmd+Z to undoMove in every preset and never steals editor undo while typing or in dialogs", () => {
    for (const preset of PRESETS) {
      expect(matchShortcut(key("z", ctrl), idle, preset)).toEqual({ id: "undoMove", preventDefault: true, run: true });
      expect(matchShortcut(key("z", { metaKey: true }), idle, preset)).toEqual({ id: "undoMove", preventDefault: true, run: true });
      expect(matchShortcut(key("z", ctrl), typing, preset)).toEqual({ id: "undoMove", preventDefault: false, run: false });
      expect(matchShortcut(key("z", ctrl), modal, preset)).toEqual({ id: "undoMove", preventDefault: false, run: false });
    }
  });
});

describe("Ctrl+P prints the open message", () => {
  it("is bound to Ctrl+P and Cmd+P in every preset and listed in the help", () => {
    for (const preset of PRESETS) {
      expect(matchShortcut(key("p", { ctrlKey: true }), idle, preset)?.id, preset).toBe("print");
      expect(matchShortcut(key("p", { metaKey: true }), idle, preset)?.run, preset).toBe(true);
      expect(shortcutsFor(preset).find((s) => s.id === "print")?.display, preset).toEqual(["Ctrl+P"]);
    }
  });

  it("does not print while typing or while a dialog or the composer is open, and still blocks the WebView's print", () => {
    expect(matchShortcut(key("p", { ctrlKey: true }), { typing: true, modalOpen: false })).toEqual({ id: "print", preventDefault: true, run: false });
    expect(matchShortcut(key("p", { ctrlKey: true }), { typing: false, modalOpen: true })).toEqual({ id: "print", preventDefault: true, run: false });
    expect(matchShortcut(key("p", { ctrlKey: true }), { typing: true, modalOpen: true, composerOnly: true })?.run).toBe(false);
  });

  it("runs from the reader when idle", () => {
    expect(matchShortcut(key("p", { ctrlKey: true }), idle)).toEqual({ id: "print", preventDefault: true, run: true });
  });

  it("does not take Ctrl+Shift+P", () => {
    expect(matchShortcut(key("p", { ctrlKey: true, shiftKey: true }), idle)?.id).toBe("commandPalette");
  });
});
