// @vitest-environment happy-dom
import { Editor } from "@tiptap/core";
import StarterKit from "@tiptap/starter-kit";
import { describe, expect, it } from "vitest";
import { QuotedOriginal, SignatureBlock, composeHtml, hasQuotedOriginal, inlineImageBytes, removeQuotedOriginal, sanitizePastedHtml } from "./extensions";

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

describe("sanitizePastedHtml", () => {
  it("keeps base64 png/jpeg/gif/webp data URIs and width/height, and drops svg, non-base64, blob, file, and https", () => {
    const html = [
      '<p><img src="data:image/png;base64,AAAA" width="120" height="40" alt="p"></p>',
      '<p><img src="data:image/jpeg;base64,/9j/4AAQ" width="80" height="60"></p>',
      '<p><img src="data:image/gif;base64,R0lGODlh"></p>',
      '<p><img src="data:image/webp;base64,UklGRg=="></p>',
      '<p><img src="data:image/svg+xml;base64,PHN2Zz4="></p>',
      '<p><img src="data:image/png,notbase64"></p>',
      '<p><img src="blob:https://example.com/123"></p>',
      '<p><img src="file:///tmp/a.png"></p>',
      '<p><img src="https://example.com/tracker.png"></p>',
    ].join("");
    const clean = sanitizePastedHtml(html);
    expect(clean).toContain('src="data:image/png;base64,AAAA"');
    expect(clean).toContain('width="120"');
    expect(clean).toContain('height="40"');
    expect(clean).toContain('src="data:image/jpeg;base64,/9j/4AAQ"');
    expect(clean).toContain('src="data:image/gif;base64,R0lGODlh"');
    expect(clean).toContain('src="data:image/webp;base64,UklGRg=="');
    expect(clean).not.toContain("svg+xml");
    expect(clean).not.toContain("notbase64");
    expect(clean).not.toContain("blob:");
    expect(clean).not.toContain("file:");
    expect(clean).not.toContain("https://example.com/tracker.png");
  });

  it("canonicalizes case and whitespace in data image URIs, drops malformed base64, and normalizes dimensions", () => {
    const html = [
      '<p><img src="  DATA:IMAGE/PNG;BASE64,AAAA  "></p>',
      '<p><img src="data:image/jpeg;BASE64,AQIDBA=="></p>',
      '<p><img src="data:image/png;base64,AAAAA"></p>',
      '<p><img src="data:image/png;base64,A=AA"></p>',
      '<p><img src="data:image/png;base64,===="></p>',
      '<p><img src="DATA:IMAGE/SVG+XML;BASE64,PHN2Zz4="></p>',
      '<p><img src="data:image/png;base64,AA\nAA" width="100%" height="auto"></p>',
      '<p><img src="data:image/png;base64,AAAA" width="1200" height="600"></p>',
    ].join("");
    const clean = sanitizePastedHtml(html);
    expect(clean).toContain('src="data:image/png;base64,AAAA"');
    expect(clean).toContain('src="data:image/jpeg;base64,AQIDBA=="');
    expect(clean).not.toContain("AAAAA");
    expect(clean).not.toContain("A=AA");
    expect(clean).not.toContain("====");
    expect(clean).not.toContain("svg+xml");
    expect(clean).not.toContain('width="100%"');
    expect(clean).not.toContain('height="auto"');
    expect(clean).toContain('width="600"');
    expect(clean).toContain('height="300"');
    expect(inlineImageBytes(clean)).toBe(7);
  });

  it("drops base64 payloads with non-zero trailing padding bits", () => {
    const html = '<p>Hi</p><img src="data:image/png;base64,AB=="><img src="data:image/png;base64,AAB=">';
    const clean = sanitizePastedHtml(html);
    expect(clean).toBe("<p>Hi</p>");
    expect(inlineImageBytes(clean)).toBe(0);
    expect(inlineImageBytes(html)).toBe(0);
  });
});

describe("inlineImageBytes", () => {
  it("counts decoded bytes of distinct base64 data images in HTML", () => {
    // "AAAA" -> 3 bytes, "AQIDBA==" -> 4 bytes
    const html = '<p><img src="data:image/png;base64,AAAA"><img src="data:image/png;base64,AAAA"><img src="data:image/jpeg;base64,AQIDBA=="></p>';
    expect(inlineImageBytes(html)).toBe(7);
    expect(inlineImageBytes("<p>No images</p>")).toBe(0);
  });

  it("counts case-insensitive and whitespace-padded data image URIs", () => {
    const html = '<p><img src="  DATA:IMAGE/PNG;BASE64,AA\nAA  "><img src="data:image/jpeg;BASE64,AQIDBA=="></p>';
    expect(inlineImageBytes(html)).toBe(7);
  });

  it("ignores non-sendable image types such as svg+xml", () => {
    expect(inlineImageBytes('<img src="data:image/svg+xml;base64,AAAA">')).toBe(0);
  });
});
