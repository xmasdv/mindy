// Structural guard for the mail modules. Each receives only its narrow context (see the `*Context`
// interfaces) and never the whole store, so none of them imports the composition root; and the reader
// and the mail actions must not import each other (a cycle between them was removed in #121).
import { describe, expect, it } from "vitest";

const modules = import.meta.glob(["/src/lib/mail/*.ts", "/src/lib/stores/*.ts"], { query: "?raw", import: "default", eager: true }) as Record<string, string>;

/** Module specifiers a file imports, type-only imports included. */
const importsOf = (text: string) => [...text.matchAll(/^\s*import\b[^;]*?\bfrom\s+"([^"]+)"/gm)].map((m) => m[1]);

describe("mail module imports", () => {
  it("reader.ts and actions.ts do not import each other", () => {
    const reader = modules["/src/lib/mail/reader.ts"];
    const actions = modules["/src/lib/mail/actions.ts"];
    expect(reader).toBeDefined();
    expect(actions).toBeDefined();
    expect(importsOf(reader)).not.toContain("./actions");
    expect(importsOf(actions)).not.toContain("./reader");
  });

  it("no src/lib/mail or src/lib/stores module imports the store (type-only imports included)", () => {
    const paths = Object.keys(modules);
    expect(paths.length).toBeGreaterThan(0);
    // The glob reaches the `.svelte.ts` store files too, not only the plain `.ts` ones.
    expect(paths).toContain("/src/lib/stores/ui.svelte.ts");
    expect(paths.some((p) => p.startsWith("/src/lib/stores/"))).toBe(true);
    for (const path of paths) {
      expect(importsOf(modules[path]), path).not.toContain("../store.svelte");
    }
  });
});
