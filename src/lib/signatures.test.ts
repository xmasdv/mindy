import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { adoptCanonical, createAutosave, imageFitsBudget, previewHtml, replaceImageSrc, SIGNATURE_MAX_HTML_BYTES, remoteImageUrls, signatureKindFor, SIGNATURE_UNDO_SECONDS, type AutosaveState } from "./signatures";
import { mockInvoke } from "./mock";
import { Window as HappyWindow } from "happy-dom";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

describe("signature autosave", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("saves once after the quiet period, however many edits came before", async () => {
    const save = vi.fn(async () => true);
    const states: AutosaveState[] = [];
    const autosave = createAutosave({ delay: 500, save, onState: (s) => states.push(s) });
    autosave.schedule();
    await vi.advanceTimersByTimeAsync(300);
    autosave.schedule();
    await vi.advanceTimersByTimeAsync(300);
    expect(save).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(200);
    expect(save).toHaveBeenCalledTimes(1);
    expect(states).toEqual(["pending", "pending", "saving", "saved"]);
  });

  it("reports idle (not saved) when there was nothing to save", async () => {
    const states: AutosaveState[] = [];
    const autosave = createAutosave({ delay: 10, save: async () => false, onState: (s) => states.push(s) });
    autosave.schedule();
    await vi.advanceTimersByTimeAsync(10);
    expect(states.at(-1)).toBe("idle");
  });

  it("flush saves pending edits immediately and does nothing when clean", async () => {
    const save = vi.fn(async () => true);
    const autosave = createAutosave({ delay: 5000, save, onState: () => {} });
    await autosave.flush();
    expect(save).not.toHaveBeenCalled();
    autosave.schedule();
    await autosave.flush();
    expect(save).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(save).toHaveBeenCalledTimes(1);
  });

  it("saves an edit made during a save right after it", async () => {
    let release!: () => void;
    const save = vi.fn(() => new Promise<boolean>((resolve) => { release = () => resolve(true); }));
    const states: AutosaveState[] = [];
    const autosave = createAutosave({ delay: 10, save, onState: (s) => states.push(s) });
    autosave.schedule();
    await vi.advanceTimersByTimeAsync(10);
    autosave.schedule(); // while the first save is running
    release();
    await vi.advanceTimersByTimeAsync(10);
    release();
    await vi.advanceTimersByTimeAsync(0);
    expect(save).toHaveBeenCalledTimes(2);
    expect(states.at(-1)).toBe("saved");
  });

  it("reports an error and rejects flush", async () => {
    const states: AutosaveState[] = [];
    const autosave = createAutosave({ delay: 10, save: async () => { throw new Error("nope"); }, onState: (s) => states.push(s) });
    autosave.schedule();
    await expect(autosave.flush()).rejects.toThrow("nope");
    expect(states.at(-1)).toBe("error");
  });
});

describe("signature preview", () => {
  beforeEach(() => vi.stubGlobal("DOMParser", new HappyWindow().DOMParser));
  afterEach(() => vi.unstubAllGlobals());

  it("drops remote images, keeps text and inline images", () => {
    const out = previewHtml('<p>Ana</p><img src="https://x.example/l.png"><img src="data:image/png;base64,AAA">');
    expect(out).toContain("Ana");
    expect(out).not.toContain("x.example");
    expect(out).toContain("data:image/png");
  });

  it("drops remote images even with tricky attributes like src=data: or > inside quotes", () => {
    const out = previewHtml('<table><tr><td><img alt="src=data:x" title="a > b" src="https://evil.example/leak.png"><img src="data:image/png;base64,AAAA"></td></tr></table>');
    expect(out).not.toContain("evil.example");
    expect(out).toContain("data:image/png;base64,AAAA");
  });

  it("treats NBSP-prefixed or non-raster data URIs as non-data images", () => {
    const out = previewHtml('<img src="\u00A0data:image/png;base64,AAAA"><img src="data:image/svg+xml;base64,PHN2Zz4="><img src="  DATA:image/webp;base64,UklGRg==">');
    expect(out).not.toContain("\u00A0data:");
    expect(out).not.toContain("svg+xml");
    expect(out).toContain("DATA:image/webp;base64,UklGRg==");
  });
});

/** Lets mock-API calls (which wait on a timer) finish under fake timers. */
const settle = (ms = 1000) => vi.advanceTimersByTimeAsync(ms);

describe("soft-deleting a signature", () => {
  beforeEach(async () => {
    mail.prefs.signatures = [];
    mail.prefs.pendingSignatureDeletes = [];
    toasts.items.splice(0);
    await mail.loadSignatures();
    vi.useFakeTimers();
  });
  afterEach(() => vi.useRealTimers());

  it("hides it at once, keeps it during the undo window and restores it on Undo", async () => {
    const target = mail.prefs.signatures[0];
    mail.softDeleteSignature(target);
    expect(mail.prefs.visibleSignatures.map((s) => s.id)).not.toContain(target.id);
    expect(mail.prefs.signatures.map((s) => s.id)).toContain(target.id);
    const toast = toasts.items.at(-1)!;
    expect(toast.action?.label).toBe("Undo");

    toast.action!.run();
    await settle((SIGNATURE_UNDO_SECONDS + 1) * 1000);
    expect(mail.prefs.visibleSignatures.map((s) => s.id)).toContain(target.id);
    const read = mockInvoke("list_signatures", {});
    await settle();
    const data = (await read) as { signatures: { id: string }[] };
    expect(data.signatures.map((s) => s.id)).toContain(target.id);
  });

  it("deletes for real after the window and clears its defaults (new and reply)", async () => {
    const target = mail.prefs.signatures[0];
    const first = mail.setDefaultSignature("demo-1", target.id, "new");
    const second = mail.setDefaultSignature("demo-1", target.id, "reply");
    await settle();
    await Promise.all([first, second]);
    mail.softDeleteSignature(target);
    await settle((SIGNATURE_UNDO_SECONDS - 1) * 1000);
    expect(mail.prefs.signatures.map((s) => s.id)).toContain(target.id);
    expect(mail.prefs.signatureDefaults["demo-1"]).toBe(target.id);

    await settle(2000);
    expect(mail.prefs.signatures.map((s) => s.id)).not.toContain(target.id);
    expect(mail.prefs.pendingSignatureDeletes).toEqual([]);
    expect(mail.prefs.signatureDefaults["demo-1"]).toBeUndefined();
    expect(mail.prefs.signatureReplyDefaults["demo-1"]).toBeUndefined();
    const read = mockInvoke("list_signatures", {});
    await settle();
    const data = (await read) as { defaults: object; replyDefaults: object };
    expect(data.defaults).not.toHaveProperty("demo-1");
    expect(data.replyDefaults).not.toHaveProperty("demo-1");
  });
});

describe("new vs reply default signature", () => {
  beforeEach(async () => {
    mail.prefs.signatures = [];
    await mail.loadSignatures();
  });

  it("maps compose modes to the default kind", () => {
    expect(signatureKindFor("new")).toBe("new");
    for (const mode of ["reply", "replyAll", "forward"] as const) expect(signatureKindFor(mode)).toBe("reply");
  });

  it("picks the default by kind, independently", async () => {
    // The shared mock may have lost its samples to earlier tests: create two.
    const a = await mail.saveSignature({ id: "", name: "A", html: "<p>a</p>" });
    const b = await mail.saveSignature({ id: "", name: "B", html: "<p>b</p>" });
    await mail.setDefaultSignature("demo-1", a.id, "new");
    await mail.setDefaultSignature("demo-1", b.id, "reply");
    expect(mail.defaultSignature("demo-1", "new")?.id).toBe(a.id);
    expect(mail.defaultSignature("demo-1", "reply")?.id).toBe(b.id);
    expect(mail.defaultSignature("demo-1")?.id).toBe(a.id);

    await mail.setDefaultSignature("demo-1", null, "reply");
    expect(mail.defaultSignature("demo-1", "reply")).toBeNull();
    expect(mail.defaultSignature("demo-1", "new")?.id).toBe(a.id);
    const data = (await mockInvoke("list_signatures", {})) as { defaults: Record<string, string>; replyDefaults: Record<string, string> };
    expect(data.defaults["demo-1"]).toBe(a.id);
    expect(data.replyDefaults["demo-1"]).toBeUndefined();
  });

});

describe("signature image budget", () => {
  it("refuses an image that would exceed the remaining budget", () => {
    const html = "<p>" + "x".repeat(1000) + "</p>";
    expect(imageFitsBudget(html, "data:image/png;base64,AAAA", 5000)).toBe(true);
    expect(imageFitsBudget(html, "data:image/png;base64," + "A".repeat(5000), 5000)).toBe(false);
    expect(imageFitsBudget("", "data:image/png;base64,AAAA", SIGNATURE_MAX_HTML_BYTES)).toBe(true);
  });

});


describe("canonical signature HTML", () => {
  beforeEach(() => vi.stubGlobal("DOMParser", new HappyWindow().DOMParser));

  it("keeps an edited image whose URL ends in a nonbreaking space", () => {
    const src = "https://cdn.example/logo.png";
    expect(adoptCanonical(`<img src="${src}&#160;">`, [{ src, replacement: "data:image/png;base64,AAAA" }])).toBeNull();
  });

  afterEach(() => vi.unstubAllGlobals());
  const canonical = '<p>Ana</p><img src="data:image/png;base64,AAAA" width="6" height="4">';

  const map = [{ src: "https://cdn.example/logo.png", replacement: "data:image/png;base64,AAAA" }];

  it("swaps only images whose src exactly equals a mapped src", () => {
    const current = '<p>Ana, Acme</p><img src="https://cdn.example/logo.png" alt="logo" width="9"><img src="https://cdn.example/other.png"><p>more</p>';
    expect(adoptCanonical(current, map)).toBe(
      '<p>Ana, Acme</p><img src="data:image/png;base64,AAAA" alt="logo" width="9"><img src="https://cdn.example/other.png"><p>more</p>',
    );
  });

  it("changes nothing without a mapping or a match, and never restores a deleted image", () => {
    expect(adoptCanonical("<p>x</p>", [])).toBeNull();
    expect(adoptCanonical("<p>Ana edited</p>", map)).toBeNull();
    expect(adoptCanonical('<img src="https://cdn.example/other.png">', map)).toBeNull();
  });

  it("decodes entities when matching and escapes them when writing", () => {
    const m = [{ src: "https://cdn.example/b.png?x=1&y=2", replacement: "data:image/png;base64,BBBB" }];
    expect(adoptCanonical('<img src="https://cdn.example/b.png?x=1&amp;y=2">', m)).toBe('<img src="data:image/png;base64,BBBB">');
  });

  it("the verifier counterexample: local A optimized and remote B embedded, user deleted or typed over A", () => {
    // Sent: A (local data, re-encoded to A2) then B (remote, embedded as B2).
    const mapping = [
      { src: "data:image/png;base64,AAAA", replacement: "data:image/png;base64,A2A2" },
      { src: "https://cdn.example/b.png", replacement: "data:image/png;base64,B2B2" },
    ];
    // The user deleted A while the save ran: B gets B's bytes, A does not come back.
    expect(adoptCanonical('<p>t</p><img src="https://cdn.example/b.png">', mapping)).toBe('<p>t</p><img src="data:image/png;base64,B2B2">');
    // The user typed and swapped the order: each slot keeps its own image.
    expect(adoptCanonical('<p>typed</p><img src="https://cdn.example/b.png"><img src="data:image/png;base64,AAAA">', mapping)).toBe(
      '<p>typed</p><img src="data:image/png;base64,B2B2"><img src="data:image/png;base64,A2A2">',
    );
  });

  it("never rewrites text or attributes that merely look like a src (verifier counterexample)", () => {
    const m = [{ src: "A", replacement: "data:image/png;base64,ZZZZ" }];
    expect(adoptCanonical(`<p>src="A" and src='A'</p><img alt="src='A'" src="B"><img alt="src='A'">`, m)).toBeNull();
    expect(adoptCanonical('<!-- <img src="A"> --><p>t</p>', m)).toBeNull();
    // A real match still changes only the src, keeping an alt that mentions it.
    expect(adoptCanonical(`<img alt="src='A'" src="A">`, m)).toBe('<img alt="src=\'A\'" src="data:image/png;base64,ZZZZ">');
  });

  it("rewrites every occurrence of a mapped src", () => {
    const m = [{ src: "https://cdn.example/logo.png", replacement: "data:image/png;base64,QQ" }];
    const tag = '<img src="https://cdn.example/logo.png">';
    expect(adoptCanonical(`${tag}<p>x</p>${tag}`, m)).toBe('<img src="data:image/png;base64,QQ"><p>x</p><img src="data:image/png;base64,QQ">');
  });

  it("lists the remote images that were not embedded, decoding entities", () => {
    expect(remoteImageUrls(canonical)).toEqual([]);
    const html = '<img src="https://a.example/x.png?a=1&amp;b=2"><img src="data:image/png;base64,AA"><img src="https://a.example/x.png?a=1&amp;b=2"><img src="http://b.example/y.png"><img>';
    expect(remoteImageUrls(html)).toEqual(["https://a.example/x.png?a=1&b=2", "http://b.example/y.png"]);
  });


  it("the store returns the canonical result and keeps only the signature in the list", async () => {
    const saved = await mail.saveSignature({ id: "", name: "Canon", html: "<p>c</p>" }, ["https://x.example/a.png"]);
    expect(saved.html).toBe("<p>c</p>");
    expect(mail.prefs.signatures.find((s) => s.id === saved.id)).toEqual({ id: saved.id, name: "Canon", html: "<p>c</p>" });
  });
});

describe("replaceImageSrc", () => {
  beforeEach(() => vi.stubGlobal("DOMParser", new HappyWindow().DOMParser));
  afterEach(() => vi.unstubAllGlobals());

  it("replaces an exact matching src and leaves surrounding table/style HTML intact", () => {
    const html = '<table cellpadding="0" style="color:red"><tbody><tr><td><img src="https://cdn.example/logo.png" alt="Logo" width="80"></td></tr></tbody></table>';
    const out = replaceImageSrc(html, "https://cdn.example/logo.png", "data:image/png;base64,AAAA");
    expect(out).toBe('<table cellpadding="0" style="color:red"><tbody><tr><td><img src="data:image/png;base64,AAAA" alt="Logo" width="80"></td></tr></tbody></table>');
  });

  it("matches URLs with &amp; HTML entities and ASCII whitespace trimming", () => {
    const html = '<p><img src="  https://www.dropbox.com/scl/fi/abc/logo.png?rlkey=abc&amp;dl=1  " alt="Dropbox"></p>';
    const out = replaceImageSrc(html, " https://www.dropbox.com/scl/fi/abc/logo.png?rlkey=abc&dl=1 ", "data:image/png;base64,BBBB");
    expect(out).toBe('<p><img src="data:image/png;base64,BBBB" alt="Dropbox"></p>');
  });

  it("replaces multiple occurrences of the target src", () => {
    const html = '<img src="https://cdn.example/a.png"><p>mid</p><img src="https://cdn.example/a.png" width="10">';
    const out = replaceImageSrc(html, "https://cdn.example/a.png", "data:image/png;base64,CCCC");
    expect(out).toBe('<img src="data:image/png;base64,CCCC"><p>mid</p><img src="data:image/png;base64,CCCC" width="10">');
  });

  it("returns null when there is no match or inputs are empty", () => {
    expect(replaceImageSrc('<img src="https://cdn.example/other.png">', "https://cdn.example/a.png", "data:image/png;base64,AAAA")).toBeNull();
    expect(replaceImageSrc("", "https://cdn.example/a.png", "data:image/png;base64,AAAA")).toBeNull();
    expect(replaceImageSrc('<img alt="no src">', "", "data:image/png;base64,AAAA")).toBeNull();
  });

  it("matches a query-redacted backend failure URL against an img src carrying query parameters", () => {
    const html = '<img src="https://www.dropbox.com/scl/fi/abc/yo3.jpg?rlkey=secret&amp;dl=1" width="82">';
    const redacted = "https://www.dropbox.com/scl/fi/abc/yo3.jpg";
    expect(replaceImageSrc(html, redacted, "data:image/png;base64,LOCAL")).toBe(
      '<img src="data:image/png;base64,LOCAL" width="82">',
    );
  });
});
