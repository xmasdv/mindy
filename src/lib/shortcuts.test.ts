// Run with `npm test` (vitest). Covers the pure matcher in shortcuts.ts.
import { describe, expect, it } from "vitest";
import { matchShortcut, SHORTCUTS, type KeyLike, type ShortcutContext } from "./shortcuts";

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
  it("maps the Thunderbird ctrl shortcuts", () => {
    const ctrl = { ctrlKey: true };
    const cases: [KeyLike, string][] = [
      [key("n", ctrl), "newMessage"],
      [key("m", ctrl), "newMessage"],
      [key("r", ctrl), "reply"],
      [key("R", { ...ctrl, shiftKey: true }), "replyAll"],
      [key("l", ctrl), "forward"],
      [key("k", ctrl), "search"],
      [key("f", ctrl), "search"],
      [key("t", ctrl), "refresh"],
      [key("F5"), "refresh"],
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
