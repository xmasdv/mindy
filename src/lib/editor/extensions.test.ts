// @vitest-environment happy-dom
import { Editor } from "@tiptap/core";
import StarterKit from "@tiptap/starter-kit";
import { describe, expect, it } from "vitest";
import { QuotedOriginal, SignatureBlock, composeHtml, hasQuotedOriginal, removeQuotedOriginal } from "./extensions";

function createEditor(content: string): Editor {
  return new Editor({
    element: document.createElement("div"),
    content,
    extensions: [StarterKit, SignatureBlock, QuotedOriginal],
  });
}

describe("quotedOriginal helpers", () => {
  it("detects and removes quotedOriginal, leaving no data-mindy-quote, and supports undo", () => {
    const ed = createEditor(composeHtml({ id: "s1", name: "Sig", html: "<p>Best</p>" }, "<p>Original text</p>"));
    expect(hasQuotedOriginal(ed)).toBe(true);
    expect(ed.getHTML()).toContain("data-mindy-quote");

    expect(removeQuotedOriginal(ed)).toBe(true);
    expect(hasQuotedOriginal(ed)).toBe(false);
    expect(ed.getHTML()).not.toContain("data-mindy-quote");
    expect(ed.getHTML()).toContain("Best");

    expect(ed.commands.undo()).toBe(true);
    expect(hasQuotedOriginal(ed)).toBe(true);
    expect(ed.getHTML()).toContain("data-mindy-quote");
    ed.destroy();
  });

  it("returns false when no quotedOriginal exists", () => {
    const ed = createEditor("<p>Hello</p>");
    expect(hasQuotedOriginal(ed)).toBe(false);
    expect(removeQuotedOriginal(ed)).toBe(false);
    ed.destroy();
  });
});
