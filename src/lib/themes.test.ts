import { describe, expect, it } from "vitest";
import { DARK_MESSAGES_KEY, THEMES, THEME_KEY, getTheme, loadDarkMessages, loadThemePref, parseDarkMessages, parseTheme, resolveTheme, saveDarkMessages, saveThemePref, themeFollowsSystem } from "./themes";

const mem = (init?: string) => {
  const m = new Map<string, string>(init ? [[THEME_KEY, init]] : []);
  return { m, getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v) };
};

describe("theme registry", () => {
  it("has unique ids, valid schemes, localized labels, Brisa and Aire as light, and Cristal following system", () => {
    expect(new Set(THEMES.map((t) => t.id)).size).toBe(THEMES.length);
    for (const t of THEMES) {
      expect(["light", "dark", "system"]).toContain(t.scheme);
      expect(t.label.en && t.label.es).toBeTruthy();
    }
    expect(getTheme("brisa")?.scheme).toBe("light");
    expect(getTheme("aire")).toEqual({ id: "aire", label: { en: "Aire", es: "Aire" }, scheme: "light" });
    expect(getTheme("cristal")).toEqual({ id: "cristal", label: { en: "Cristal", es: "Cristal" }, scheme: "system" });
  });
});

describe("parse / resolve", () => {
  it("accepts every registered id and system", () => {
    for (const t of THEMES) expect(parseTheme(t.id)).toBe(t.id);
    expect(parseTheme("system")).toBe("system");
  });
  it("falls back to system for unknown values", () => {
    for (const v of ["neon", "", null, undefined, 3, {}, "constructor"]) expect(parseTheme(v)).toBe("system");
  });
  it("system and Cristal follow Windows between light and dark", () => {
    expect(resolveTheme("system", false)).toEqual({ scheme: "light", palette: "light" });
    expect(resolveTheme("system", true)).toEqual({ scheme: "dark", palette: "dark" });
    expect(resolveTheme("cristal", false)).toEqual({ scheme: "light", palette: "cristal" });
    expect(resolveTheme("cristal", true)).toEqual({ scheme: "dark", palette: "cristal" });
    expect(themeFollowsSystem("system")).toBe(true);
    expect(themeFollowsSystem("cristal")).toBe(true);
    expect(themeFollowsSystem("light")).toBe(false);
    expect(themeFollowsSystem("dark")).toBe(false);
    expect(themeFollowsSystem("brisa")).toBe(false);
    expect(themeFollowsSystem("aire")).toBe(false);
  });
  it("explicit themes ignore the system", () => {
    expect(resolveTheme("brisa", true)).toEqual({ scheme: "light", palette: "brisa" });
    expect(resolveTheme("aire", true)).toEqual({ scheme: "light", palette: "aire" });
    expect(resolveTheme("aire", false)).toEqual({ scheme: "light", palette: "aire" });
    expect(resolveTheme("dark", false).scheme).toBe("dark");
  });
});

describe("persistence", () => {
  it("round-trips a choice", () => {
    const s = mem();
    saveThemePref(s, "brisa");
    expect(s.m.get(THEME_KEY)).toBe("brisa");
    expect(loadThemePref(s)).toBe("brisa");
    saveThemePref(s, "aire");
    expect(s.m.get(THEME_KEY)).toBe("aire");
    expect(loadThemePref(s)).toBe("aire");
    saveThemePref(s, "cristal");
    expect(s.m.get(THEME_KEY)).toBe("cristal");
    expect(loadThemePref(s)).toBe("cristal");
  });
  it("unknown saved value loads as system", () => {
    expect(loadThemePref(mem("removed-theme"))).toBe("system");
    expect(loadThemePref(mem())).toBe("system");
  });
  it("survives unavailable storage", () => {
    const bad = { getItem: () => { throw new Error("x"); }, setItem: () => { throw new Error("x"); } };
    expect(loadThemePref(bad)).toBe("system");
    expect(() => saveThemePref(bad, "dark")).not.toThrow();
    expect(loadThemePref(null)).toBe("system");
  });
});

describe("dark messages preference", () => {
  it("defaults to true for missing or non-false values", () => {
    expect(parseDarkMessages(null)).toBe(true);
    expect(parseDarkMessages(undefined)).toBe(true);
    expect(parseDarkMessages("true")).toBe(true);
    expect(parseDarkMessages("garbage")).toBe(true);
    expect(parseDarkMessages("false")).toBe(false);
  });

  it("round-trips through storage and survives unavailable storage", () => {
    const s = mem();
    expect(loadDarkMessages(s)).toBe(true);
    saveDarkMessages(s, false);
    expect(s.m.get(DARK_MESSAGES_KEY)).toBe("false");
    expect(loadDarkMessages(s)).toBe(false);
    saveDarkMessages(s, true);
    expect(loadDarkMessages(s)).toBe(true);

    const bad = { getItem: () => { throw new Error("x"); }, setItem: () => { throw new Error("x"); } };
    expect(loadDarkMessages(bad)).toBe(true);
    expect(() => saveDarkMessages(bad, false)).not.toThrow();
    expect(loadDarkMessages(null)).toBe(true);
  });
});
