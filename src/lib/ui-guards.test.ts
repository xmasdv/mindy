// Structural guards over every Svelte/CSS source: theme tokens, colour literals and untranslated strings.
import { parse } from "svelte/compiler";
import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const sources = import.meta.glob("/src/**/*.svelte", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
// Vitest does not return CSS through ?raw, so the stylesheet is read from disk.
const appCss = readFileSync(fileURLToPath(new URL("../app.css", import.meta.url)), "utf8");
const files = Object.entries(sources);
// Every non-test TypeScript module too (colour literals and lint directives hide there as well).
const tsSources = import.meta.glob(["/src/**/*.ts", "!/src/**/*.test.ts"], { query: "?raw", import: "default", eager: true }) as Record<string, string>;

/** Custom properties declared by the global stylesheet (all themes). */
const globalTokens = new Set([...appCss.matchAll(/(--[a-z0-9-]+)\s*:/g)].map((m) => m[1]));

/** Colour literals that cannot follow the theme, each with the reason. */
const COLOUR_ALLOWLIST: Record<string, string> = {
  "/src/lib/components/MessageFrame.svelte": "CSS injected into the sandboxed mail iframe, which has no access to the app tokens",
  "/src/lib/components/Logo.svelte": "brand artwork",
  "/src/lib/components/ProviderIcon.svelte": "third-party brand artwork",
  "/src/lib/components/AddAccountDialog.svelte": "Google brand mark (SVG paths)",
};
/** Colour literals in TypeScript modules, each with the reason it cannot be a token. */
const TS_COLOUR_ALLOWLIST: Record<string, string> = {
  "/src/lib/avatar.ts": "a fixed palette of identity colours: a sender's colour must not change with the theme",
  "/src/lib/providers.ts": "generated brand hue per provider, not a theme colour",
  "/src/lib/mock.ts": "sample message HTML of the browser preview (mail content, not interface)",
  "/src/lib/message-actions.ts": "the print document is its own page: it has no access to the app tokens",
  "/src/lib/dark-mail.ts": "dark-mode email colour adaptation for the sandboxed mail iframe, which has no access to app tokens",
  "/src/lib/dark-mail.fixtures.ts": "sanitized test corpus email HTML fixtures (mail content, not interface)",
};
const COLOUR = /#[0-9a-fA-F]{3,8}\b|\b(?:rgba?|hsla?(?!\(\{)|hwb|lab|lch|oklab|oklch)\(/;

const lines = (text: string) => text.split(/\r?\n/);

describe("theme tokens", () => {
  it("defines app.css tokens for light, dark, Brisa, Aire and Cristal", () => {
    expect(appCss).toContain(':root[data-theme="dark"]');
    expect(appCss).toContain('[data-palette="brisa"]');
    expect(appCss).toContain('[data-palette="aire"]');
    expect(appCss).toContain('[data-palette="cristal"][data-theme="light"]');
    expect(appCss).toContain('[data-palette="cristal"][data-theme="dark"]');
    expect(globalTokens.has("--surface-base")).toBe(true);
  });

  it("every var(--x) used by a component resolves to app.css or to a property the same file sets", () => {
    const bad: string[] = [];
    for (const [path, text] of files) {
      const local = new Set([...text.matchAll(/(?:^|[\s;{"'(])(--[a-z0-9-]+)\s*:/g)].map((m) => m[1]).concat([...text.matchAll(/style:(--[a-z0-9-]+)/g)].map((m) => m[1])));
      lines(text).forEach((line, i) => {
        for (const m of line.matchAll(/var\((--[a-z0-9-]+)(?![a-z0-9-])/g)) {
          const name = m[1];
          if (name.endsWith("-")) continue; // dynamic suffix, e.g. --folder-icon-{role}
          if (!globalTokens.has(name) && !local.has(name)) bad.push(`${path}:${i + 1} ${name}`);
        }
        // A dynamic suffix must still resolve to real tokens.
        for (const m of line.matchAll(/var\((--[a-z0-9-]+-)\{/g)) {
          if (![...globalTokens].some((t) => t.startsWith(m[1]))) bad.push(`${path}:${i + 1} ${m[1]}*`);
        }
      });
    }
    expect(bad).toEqual([]);
  });

  it("no component hard-codes a colour (outside the explicit allowlist)", () => {
    const bad: string[] = [];
    for (const [path, text] of files) {
      if (path in COLOUR_ALLOWLIST) continue;
      lines(text).forEach((line, i) => {
        if (/mask-image/.test(line)) return; // alpha masks, not colours
        if (COLOUR.test(line)) bad.push(`${path}:${i + 1} ${line.trim().slice(0, 100)}`);
      });
    }
    expect(bad).toEqual([]);
  });

  it("no TypeScript module hard-codes a colour either (themes read tokens; swatches are scoped to a theme element)", () => {
    const bad: string[] = [];
    for (const [path, text] of Object.entries(tsSources)) {
      if (path in TS_COLOUR_ALLOWLIST) continue;
      lines(text).forEach((line, i) => {
        if (/^\s*(\/\/|\*|\/\*)/.test(line)) return; // comments
        if (COLOUR.test(line)) bad.push(`${path}:${i + 1} ${line.trim().slice(0, 100)}`);
      });
    }
    expect(bad).toEqual([]);
  });

  it("the allowlists only list files that exist", () => {
    for (const path of Object.keys(COLOUR_ALLOWLIST)) expect(sources[path]).toBeTypeOf("string");
    for (const path of Object.keys(TS_COLOUR_ALLOWLIST)) expect(tsSources[path]).toBeTypeOf("string");
  });
});

// ---- i18n ----------------------------------------------------------------------------------------------------
const TEXT_ATTRS = new Set(["aria-label", "title", "placeholder", "alt", "label", "aria-description"]);
/** Product/protocol names and format examples that read the same in every language. */
const INVARIANT = new Set(["Mindy", "MIT", "IMAP", "SMTP", "Cc", "Bcc", "Aa", "Ada Lovelace"]);
const EXAMPLE = /@|example\.|^https?:\/\//;
const hasLetters = (s: string) => /\p{L}{2,}/u.test(s) && !INVARIANT.has(s.trim()) && !EXAMPLE.test(s);

interface Node { type: string; [key: string]: unknown }

function literalStrings(path: string, text: string): string[] {
  const found: string[] = [];
  const ast = parse(text, { modern: true }) as unknown as { fragment: Node };
  const at = (n: Node) => text.slice(0, n.start as number).split("\n").length;
  const walk = (node: unknown, inScript: boolean) => {
    if (!node || typeof node !== "object") return;
    if (Array.isArray(node)) return node.forEach((n) => walk(n, inScript));
    const n = node as Node;
    if (n.type === "Text" && !inScript) {
      const data = String(n.data).trim();
      if (hasLetters(data)) found.push(`${path}:${at(n)} text "${data.slice(0, 60)}"`);
    }
    if (n.type === "Attribute" && TEXT_ATTRS.has(String(n.name)) && Array.isArray(n.value)) {
      for (const part of n.value as Node[]) {
        if (part.type === "Text" && hasLetters(String(part.data).trim())) found.push(`${path}:${at(part)} ${n.name}="${String(part.data).slice(0, 60)}"`);
      }
    }
    const skip = n.type === "RegularElement" && (n.name === "style" || n.name === "script" || n.name === "svg" || n.name === "code" || n.name === "kbd");
    for (const [key, child] of Object.entries(n)) {
      if (key === "type" || key === "start" || key === "end") continue;
      if (skip && key === "fragment") continue;
      // Attribute text is inspected above (by name); only descend into its expressions.
      if ((n.type === "Attribute" || n.type === "StyleDirective") && key === "value") {
        walk((Array.isArray(child) ? child : [child]).filter((c) => (c as Node).type !== "Text"), inScript);
        continue;
      }
      walk(child, inScript);
    }
  };
  walk(ast.fragment, false);
  return found;
}

describe("i18n", () => {
  it("no component renders a literal user-visible string outside the keyed catalogue", () => {
    const bad = files.filter(([p]) => p.endsWith(".svelte")).flatMap(([path, text]) => literalStrings(path, text));
    expect(bad).toEqual([]);
  });

  it("toast messages are always translated", () => {
    const all = import.meta.glob(["/src/lib/**/*.ts", "/src/lib/**/*.svelte", "/src/routes/**/*.svelte", "!/src/**/*.test.ts"], { query: "?raw", import: "default", eager: true }) as Record<string, string>;
    const bad: string[] = [];
    for (const [path, text] of Object.entries(all)) {
      lines(text).forEach((line, i) => {
        if (/\btoasts\.(?:info|error|success|warn\w*)\(\s*["'`]|\btoasts\.show\(\s*["'][a-z]+["'],\s*["'`]/.test(line)) bad.push(`${path}:${i + 1} ${line.trim().slice(0, 100)}`);
      });
    }
    expect(bad).toEqual([]);
  });
});

describe("suppressions", () => {
  it("every svelte-ignore and eslint-disable carries a one-line reason after `--`", () => {
    const bad: string[] = [];
    for (const [path, text] of [...Object.entries(sources), ...Object.entries(tsSources)]) {
      lines(text).forEach((line, i) => {
        if (/svelte-ignore\s|eslint-disable/.test(line) && !/(?:svelte-ignore|eslint-disable[\w-]*)\s[^\n]*\s--\s+\S/.test(line)) bad.push(`${path}:${i + 1} ${line.trim().slice(0, 100)}`);
      });
    }
    expect(bad).toEqual([]);
  });

  it("no TypeScript or Svelte source disables type checking with @ts-ignore or @ts-nocheck", () => {
    const bad = [...Object.entries(sources), ...Object.entries(tsSources)].filter(([, text]) => /@ts-(ignore|nocheck)/.test(text)).map(([path]) => path);
    expect(bad).toEqual([]);
  });

  it("no component uses HTML5 drag-and-drop (it does not reach the desktop webview): drags are pointer-based", () => {
    const bad = files.filter(([, text]) => /\bdraggable=\{|\bdraggable="true"|\bondragover=|\bondrop=/.test(text)).map(([path]) => path);
    expect(bad).toEqual([]);
  });

  it("a list row never holds a button inside an option (stars are their own grid cell)", () => {
    const bad = files.filter(([, text]) => /role="option"[\s\S]{0,1500}?<button/.test(text) && !/ThemedSelect|Menu/.test(text)).map(([path]) => path);
    expect(bad).toEqual([]);
  });
});

describe("native controls", () => {
  it("never uses a native <select> (ThemedSelect is the one dropdown)", () => {
    const bad = files.filter(([, text]) => /<select[\s>]/.test(text)).map(([path]) => path);
    expect(bad).toEqual([]);
  });

  it("never uses blocking browser dialogs (window.confirm/alert/prompt)", () => {
    const bad = files.filter(([, text]) => /(?<![\w.])(?:window\.)?(?:confirm|alert|prompt)\(/.test(text)).map(([path]) => path);
    expect(bad).toEqual([]);
  });
});

// ---- dialogs -------------------------------------------------------------------------------------------------
describe("dialog naming", () => {
  /** Every <Modal> in a file, with the names of its attributes and the static text of `labelledby`. */
  function modals(text: string) {
    const found: { line: number; attrs: Map<string, string> }[] = [];
    const ast = parse(text, { modern: true }) as unknown as { fragment: Node };
    const walk = (node: unknown) => {
      if (!node || typeof node !== "object") return;
      if (Array.isArray(node)) return node.forEach(walk);
      const n = node as Node;
      if (n.type === "Component" && n.name === "Modal") {
        const attrs = new Map<string, string>();
        for (const a of n.attributes as Node[]) {
          if (a.type !== "Attribute") continue;
          const value = Array.isArray(a.value) ? (a.value as Node[]).map((v) => (v.type === "Text" ? String(v.data) : v.type === "ExpressionTag" ? "{expr}" : "")).join("") : "";
          attrs.set(String(a.name), value);
        }
        found.push({ line: text.slice(0, n.start as number).split("\n").length, attrs });
      }
      for (const [key, child] of Object.entries(n)) if (key !== "type" && key !== "start" && key !== "end") walk(child);
    };
    walk(ast.fragment);
    return found;
  }

  it("a Modal is named by its visible title (labelledby pointing at an id in the same file), never by aria-label", () => {
    const bad: string[] = [];
    let count = 0;
    for (const [path, text] of files) {
      if (path.endsWith("/Modal.svelte")) continue;
      for (const modal of modals(text)) {
        count++;
        const where = `${path}:${modal.line}`;
        const target = modal.attrs.get("labelledby");
        if (modal.attrs.has("label")) bad.push(`${where} uses label= (every dialog here has a visible title: use labelledby)`);
        if (!target) bad.push(`${where} has no labelledby`);
        else if (!text.includes(`id="${target.replace("{expr}", "{uid}")}"`)) bad.push(`${where} labelledby "${target}" does not match an element id in the file (use {uid}-… from $props.id())`);
      }
    }
    expect(count).toBeGreaterThan(8);
    expect(bad).toEqual([]);
  });

  it("only the Modal primitive renders a <dialog>, and a role=dialog elsewhere must be named", () => {
    const bad = files.filter(([path, text]) => !path.endsWith("/Modal.svelte") && /<dialog[\s>]/.test(text)).map(([path]) => path);
    expect(bad).toEqual([]);
    for (const [path, text] of files) {
      for (const m of text.matchAll(/<(?:div|section)[^>]*role="(?:alert)?dialog"[^>]*>/g)) {
        expect(m[0], path).toMatch(/aria-label(?:ledby)?=/);
      }
    }
  });
});
