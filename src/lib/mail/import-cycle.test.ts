// Structural guard: the reader and the mail actions must not import each other (a cycle between them
// was removed in #121; the reader's state lives in its store, and the flag primitive is called on the store).
import { describe, expect, it } from "vitest";

const modules = import.meta.glob("/src/lib/mail/*.ts", { query: "?raw", import: "default", eager: true }) as Record<string, string>;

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
});
