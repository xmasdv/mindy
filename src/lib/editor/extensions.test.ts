// @vitest-environment happy-dom
import { Editor } from "@tiptap/core";
import StarterKit from "@tiptap/starter-kit";
import { describe, expect, it, vi } from "vitest";
import { QuotedOriginal, RawSignatureBlock, SignatureBlock, applySignature, blankClickSelection, composeHtml, hasQuotedOriginal, inlineImageBytes, injectRawSignatures, removeQuotedOriginal, sanitizePastedHtml, wrapEditorGetHTML } from "./extensions";
import type { Signature } from "#lib/types";

function createEditor(content: string, signatures: Signature[] = []): Editor {
  const byId = new Map(signatures.map((s) => [s.id, s.html]));
  const resolve = (id: string) => byId.get(id) ?? null;
  return wrapEditorGetHTML(
    new Editor({
      element: document.createElement("div"),
      content,
      extensions: [
        StarterKit,
        RawSignatureBlock.configure({ resolve }),
        SignatureBlock,
        QuotedOriginal,
      ],
    }),
    resolve,
  );
}

describe("blankClickSelection", () => {
  const sig = '<div data-mindy-signature="s1"><p>Ada</p></div>';

  it("goes to the end of the author's text when the message ends with the signature", () => {
    for (const tail of ["", "<p></p>"]) {
      const ed = createEditor(`<p>Hello</p>${sig}${tail}`);
      expect(blankClickSelection(ed.state.doc)?.head).toBe(6);
      ed.destroy();
    }
  });

  it("looks past the quoted original only while it is hidden", () => {
    const ed = createEditor(`<p>Hello</p>${sig}<div data-mindy-quote=""><p>Old</p></div>`);
    expect(blankClickSelection(ed.state.doc)).toBeNull();
    expect(blankClickSelection(ed.state.doc, true)?.head).toBe(6);
    ed.destroy();
  });

  it("leaves the click alone without a signature at the end, or without text before it", () => {
    for (const html of ["<p>Hello</p>", `${sig}<p>After</p>`, sig]) {
      const ed = createEditor(html);
      expect(blankClickSelection(ed.state.doc)).toBeNull();
      ed.destroy();
    }
  });
});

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

describe("RawSignatureBlock", () => {
  const tableHtml = '<table cellpadding="4" style="color: rgb(10, 20, 30); border-collapse: collapse"><tbody><tr><td><strong>Ana</strong></td><td>CTO</td></tr><tr><td>Acme<br>Corp</td><td></td></tr></tbody></table>';
  const rawSig: Signature = { id: "raw1", name: "Table sig", html: tableHtml };
  const ordinarySig: Signature = { id: "ord1", name: "Simple sig", html: "<p>Best,<br>Ana</p>" };

  it("preserves table markup, cellpadding, and inline styles in getHTML() and yields readable plain text in getText()", () => {
    const ed = createEditor(composeHtml(rawSig, "<p>Quote</p>"), [rawSig]);
    const html = ed.getHTML();
    expect(html).toContain("<table");
    expect(html).toContain('cellpadding="4"');
    expect(html).toContain("color: rgb(10, 20, 30)");
    expect(html).toContain("border-collapse: collapse");

    const text = ed.getText();
    expect(text).toContain("Ana CTO");
    expect(text).toContain("Acme\nCorp");

    const domSig = ed.view.dom.querySelector('[data-mindy-signature="raw1"]');
    expect(domSig?.getAttribute("contenteditable")).toBe("false");
    ed.destroy();
  });

  it("switches ordinary -> raw -> none -> raw -> ordinary without leaving two signatures", () => {
    const sigs = [ordinarySig, rawSig];
    const ed = createEditor(composeHtml(ordinarySig, "<p>Quote</p>"), sigs);
    const countSigs = () => (ed.getHTML().match(/data-mindy-signature=/g) ?? []).length;

    expect(countSigs()).toBe(1);
    expect(ed.getHTML()).toContain("Best,");

    applySignature(ed, rawSig);
    expect(countSigs()).toBe(1);
    expect(ed.getHTML()).toContain("<table");
    expect(ed.getHTML()).not.toContain("Best,");
    expect(ed.getHTML()).toContain("data-mindy-quote");

    applySignature(ed, null);
    expect(countSigs()).toBe(0);
    expect(ed.getHTML()).not.toContain("<table");
    expect(ed.getHTML()).toContain("data-mindy-quote");

    applySignature(ed, rawSig);
    expect(countSigs()).toBe(1);
    expect(ed.getHTML()).toContain("<table");
    expect(ed.getHTML()).toContain("data-mindy-quote");

    applySignature(ed, ordinarySig);
    expect(countSigs()).toBe(1);
    expect(ed.getHTML()).toContain("Best,");
    expect(ed.getHTML()).not.toContain("<table");
    ed.destroy();
  });

  it("never injects untrusted inner markup from the parsed document for known or unknown ids", () => {
    const hostileKnown = '<div data-mindy-signature="raw1"><table><tbody><tr><td><img src="x" onerror="alert(1)"><img src="https://tracker.example/p.png">Evil</td></tr></tbody></table></div>';
    const edKnown = createEditor(hostileKnown, [rawSig]);
    expect(edKnown.view.dom.innerHTML).not.toContain("onerror");
    expect(edKnown.view.dom.innerHTML).not.toContain("tracker.example");
    expect(edKnown.view.dom.innerHTML).not.toContain("Evil");
    expect(edKnown.getHTML()).not.toContain("onerror");
    expect(edKnown.getHTML()).not.toContain("tracker.example");
    expect(edKnown.getHTML()).not.toContain("Evil");
    expect(edKnown.getHTML()).toContain("Ana");
    edKnown.destroy();

    const hostileUnknown = '<div data-mindy-signature="unknown"><table><tbody><tr><td><img src="x" onerror="alert(1)"><img src="https://tracker.example/p.png">Evil</td></tr></tbody></table></div>';
    const edUnknown = createEditor(hostileUnknown, [rawSig]);
    expect(edUnknown.view.dom.innerHTML).not.toContain("onerror");
    expect(edUnknown.getHTML()).not.toContain("onerror");
    expect(edUnknown.getHTML()).not.toContain("<table");
    edUnknown.destroy();
  });

  it("keeps ordinary signatures editable inline and serialising as before", () => {
    const ed = createEditor(composeHtml(ordinarySig, ""), [ordinarySig]);
    const domSig = ed.view.dom.querySelector('[data-mindy-signature="ord1"]');
    expect(domSig?.getAttribute("contenteditable")).not.toBe("false");
    expect(ed.getHTML()).toContain('<div data-mindy-signature="ord1"><p>Best,<br>Ana</p></div>');
    ed.destroy();
  });

  it("ignores untrusted attrs and raw html on inserted rawSignatureBlock nodes", () => {
    const ed = createEditor("<p>Body</p>", [rawSig]);
    ed.commands.insertContent({
      type: "rawSignatureBlock",
      attrs: { signatureId: '"><img src=x onerror=alert(1)>', html: "<script>alert(1)</script>" },
    });
    expect(ed.view.dom.querySelector("script")).toBeNull();
    expect(ed.view.dom.querySelector("img[onerror]")).toBeNull();
    ed.destroy();
  });

  it("strips onclick and flattens table when setting content to an ordinary signature id wrapping a table", () => {
    const ed = createEditor('<div data-mindy-signature="ord1"><table style="position:fixed"><tr><td onclick="alert(1)">Cell</td></tr></table></div>', [ordinarySig]);
    expect(ed.view.dom.querySelector("[onclick]")).toBeNull();
    expect(ed.getHTML()).not.toContain("<table");
    expect(ed.getHTML()).toContain("Cell");
    ed.destroy();
  });

  it("strips non-data images from the composer DOM while keeping them in getHTML()", () => {
    const remoteSig: Signature = {
      id: "rem1",
      name: "Remote",
      html: '<table><tr><td><img src="https://evil.example/beacon.png"><img src="data:image/png;base64,AAAA"></td></tr></table>',
    };
    const ed = createEditor(composeHtml(remoteSig, ""), [remoteSig]);
    expect(ed.view.dom.innerHTML).not.toContain("evil.example");
    expect(ed.view.dom.innerHTML).toContain("data:image/png;base64,AAAA");
    expect(ed.getHTML()).toContain("https://evil.example/beacon.png");
    ed.destroy();
  });

  it("prevents default navigation when clicking an external link inside RawSignatureBlock", () => {
    const linkSig: Signature = {
      id: "link1",
      name: "Linked",
      html: '<table><tr><td><a href="https://dvdistribuidora.com.ar"><span>Website</span></a></td></tr></table>',
    };
    const ed = createEditor(composeHtml(linkSig, ""), [linkSig]);
    const span = ed.view.dom.querySelector('[data-mindy-signature="link1"] a span')!;
    expect(span).not.toBeNull();
    const clickEvent = new MouseEvent("click", { bubbles: true, cancelable: true });
    span.dispatchEvent(clickEvent);
    expect(clickEvent.defaultPrevented).toBe(true);

    const auxClickEvent = new MouseEvent("auxclick", { bubbles: true, cancelable: true });
    span.dispatchEvent(auxClickEvent);
    expect(auxClickEvent.defaultPrevented).toBe(true);

    const textClickEvent = new MouseEvent("click", { bubbles: true, cancelable: true });
    span.firstChild!.dispatchEvent(textClickEvent);
    expect(textClickEvent.defaultPrevented).toBe(true);
    ed.destroy();
  });

  it("serialises rawSignatureBlock in an inert document without assigning remote-bearing innerHTML on the live document", () => {
    const remoteSig: Signature = {
      id: "rem-inert",
      name: "Remote",
      html: '<table><tr><td><img src="https://evil.example/beacon.png"></td></tr></table>',
    };
    const ed = createEditor(composeHtml(remoteSig, ""), [remoteSig]);
    const origCreate = document.createElement.bind(document);
    const assignedHtml: string[] = [];
    const spy = vi.spyOn(document, "createElement").mockImplementation(((tagName: string, options?: ElementCreationOptions) => {
      const el = origCreate(tagName, options);
      const desc = Object.getOwnPropertyDescriptor(Element.prototype, "innerHTML");
      if (desc?.set && desc?.get) {
        Object.defineProperty(el, "innerHTML", {
          configurable: true,
          get() { return desc.get!.call(this); },
          set(value: string) {
            assignedHtml.push(String(value));
            desc.set!.call(this, value);
          },
        });
      }
      return el;
    }) as typeof document.createElement);
    try {
      const html = ed.getHTML();
      expect(html).toContain("https://evil.example/beacon.png");
      expect(assignedHtml.some((v) => v.includes("https://evil.example/beacon.png"))).toBe(false);
    } finally {
      spy.mockRestore();
      ed.destroy();
    }
  });

  it("never creates or adopts a live-document node containing saved raw signature HTML during getHTML()", () => {
    const remoteSig: Signature = {
      id: "rem-live",
      name: "Remote",
      html: '<table cellpadding="6" style="color: rgb(1, 2, 3)"><tr><td><img src="https://evil.example/b.png"></td></tr></table>',
    };
    const ed = createEditor(composeHtml(remoteSig, ""), [remoteSig]);
    const origCreateFragment = document.createDocumentFragment.bind(document);
    const origCreateElement = document.createElement.bind(document);
    const fragments: DocumentFragment[] = [];
    const elements: HTMLElement[] = [];

    const fragSpy = vi.spyOn(document, "createDocumentFragment").mockImplementation(() => {
      const frag = origCreateFragment();
      fragments.push(frag);
      return frag;
    });
    const elSpy = vi.spyOn(document, "createElement").mockImplementation(((tagName: string, options?: ElementCreationOptions) => {
      const el = origCreateElement(tagName, options);
      elements.push(el);
      return el;
    }) as typeof document.createElement);

    try {
      const html = ed.getHTML();
      expect(html).toContain("<table");
      expect(html).toContain('cellpadding="6"');
      expect(html).toContain("color: rgb(1, 2, 3)");
      expect(html).toContain('src="https://evil.example/b.png"');

      for (const frag of fragments) {
        for (const img of frag.querySelectorAll('img[src="https://evil.example/b.png"]')) {
          expect(img.ownerDocument).not.toBe(document);
        }
      }
      for (const el of elements) {
        for (const img of el.querySelectorAll('img[src="https://evil.example/b.png"]')) {
          expect(img.ownerDocument).not.toBe(document);
        }
      }
    } finally {
      fragSpy.mockRestore();
      elSpy.mockRestore();
      ed.destroy();
    }
  });

  it("round-trips getHTML() through setContent() with stable output and same signatureId", () => {
    const ed = createEditor(composeHtml(rawSig, "<p>Quote</p>"), [rawSig]);
    const first = ed.getHTML();
    ed.commands.setContent(first);
    const second = ed.getHTML();
    ed.commands.setContent(second);
    expect(ed.getHTML()).toBe(second);
    expect(second).toContain(`<div data-mindy-signature="raw1">${tableHtml}</div>`);

    const rawNodes: string[] = [];
    ed.state.doc.forEach((node) => {
      if (node.type.name === "rawSignatureBlock") rawNodes.push(String(node.attrs.signatureId ?? ""));
    });
    expect(rawNodes).toEqual(["raw1"]);
    ed.destroy();
  });
});

describe("injectRawSignatures", () => {
  const isRaw = (html: string) => /<table\b/i.test(html);

  it("injects one block and two blocks", () => {
    const map = new Map([
      ["s1", "<table><tr><td>One</td></tr></table>"],
      ["s2", "<table><tr><td>Two</td></tr></table>"],
    ]);
    const resolve = (id: string) => map.get(id) ?? null;

    expect(injectRawSignatures('<p>Hi</p><div data-mindy-signature="s1"></div>', resolve, isRaw))
      .toBe('<p>Hi</p><div data-mindy-signature="s1"><table><tr><td>One</td></tr></table></div>');

    expect(injectRawSignatures('<div data-mindy-signature="s1"></div><p>Mid</p><div data-mindy-signature="s2"></div>', resolve, isRaw))
      .toBe('<div data-mindy-signature="s1"><table><tr><td>One</td></tr></table></div><p>Mid</p><div data-mindy-signature="s2"><table><tr><td>Two</td></tr></table></div>');
  });

  it("leaves unknown ids empty and ordinary wrappers with children untouched, while injecting plain markup for an empty wrapper", () => {
    const map = new Map([["ord1", "<p>Ordinary</p>"]]);
    const resolve = (id: string) => map.get(id) ?? null;

    expect(injectRawSignatures('<div data-mindy-signature="missing"></div>', resolve, isRaw))
      .toBe('<div data-mindy-signature="missing"></div>');
    expect(injectRawSignatures('<div data-mindy-signature="ord1"><p>Ordinary</p></div>', resolve, isRaw))
      .toBe('<div data-mindy-signature="ord1"><p>Ordinary</p></div>');
    expect(injectRawSignatures('<div data-mindy-signature="ord1"></div>', resolve, isRaw))
      .toBe('<div data-mindy-signature="ord1"><p>Ordinary</p></div>');
  });

  it("ignores ids with characters outside [A-Za-z0-9-]{1,64}", () => {
    const resolve = vi.fn(() => "<table><tr><td>X</td></tr></table>");
    const bad = '<div data-mindy-signature="bad_id!"></div><div data-mindy-signature="a.b"></div>';
    expect(injectRawSignatures(bad, resolve, isRaw)).toBe(bad);
    expect(resolve).not.toHaveBeenCalled();
  });

  it("inserts saved HTML containing $&, $1, and backslashes literally", () => {
    const tricky = "<table><tr><td>$& $1 \\n \\\\ $$</td></tr></table>";
    const resolve = (id: string) => (id === "s1" ? tricky : null);
    expect(injectRawSignatures('<div data-mindy-signature="s1"></div>', resolve, isRaw))
      .toBe(`<div data-mindy-signature="s1">${tricky}</div>`);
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
