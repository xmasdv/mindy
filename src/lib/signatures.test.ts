import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { adoptCanonical, createAutosave, imageFitsBudget, previewHtml, SIGNATURE_MAX_HTML_BYTES, remoteImageUrls, signatureKindFor, SIGNATURE_UNDO_SECONDS, type AutosaveState } from "./signatures";
import { mockInvoke } from "./mock";
import composer from "./components/Composer.svelte?raw";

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
  it("drops remote images, keeps text and inline images", () => {
    const out = previewHtml('<p>Ana</p><img src="https://x.example/l.png"><img src="data:image/png;base64,AAA">');
    expect(out).toContain("Ana");
    expect(out).not.toContain("x.example");
    expect(out).toContain("data:image/png");
  });
});

/** Lets mock-API calls (which wait on a timer) finish under fake timers. */
const settle = (ms = 1000) => vi.advanceTimersByTimeAsync(ms);

describe("soft-deleting a signature", () => {
  beforeEach(async () => {
    mail.signatures = [];
    mail.pendingSignatureDeletes = [];
    toasts.items.splice(0);
    await mail.loadSignatures();
    vi.useFakeTimers();
  });
  afterEach(() => vi.useRealTimers());

  it("hides it at once, keeps it during the undo window and restores it on Undo", async () => {
    const target = mail.signatures[0];
    mail.softDeleteSignature(target);
    expect(mail.visibleSignatures.map((s) => s.id)).not.toContain(target.id);
    expect(mail.signatures.map((s) => s.id)).toContain(target.id);
    const toast = toasts.items.at(-1)!;
    expect(toast.action?.label).toBe("Undo");

    toast.action!.run();
    await settle((SIGNATURE_UNDO_SECONDS + 1) * 1000);
    expect(mail.visibleSignatures.map((s) => s.id)).toContain(target.id);
    const read = mockInvoke("list_signatures", {});
    await settle();
    const data = (await read) as { signatures: { id: string }[] };
    expect(data.signatures.map((s) => s.id)).toContain(target.id);
  });

  it("deletes for real after the window and clears its defaults (new and reply)", async () => {
    const target = mail.signatures[0];
    const first = mail.setDefaultSignature("demo-1", target.id, "new");
    const second = mail.setDefaultSignature("demo-1", target.id, "reply");
    await settle();
    await Promise.all([first, second]);
    mail.softDeleteSignature(target);
    await settle((SIGNATURE_UNDO_SECONDS - 1) * 1000);
    expect(mail.signatures.map((s) => s.id)).toContain(target.id);
    expect(mail.signatureDefaults["demo-1"]).toBe(target.id);

    await settle(2000);
    expect(mail.signatures.map((s) => s.id)).not.toContain(target.id);
    expect(mail.pendingSignatureDeletes).toEqual([]);
    expect(mail.signatureDefaults["demo-1"]).toBeUndefined();
    expect(mail.signatureReplyDefaults["demo-1"]).toBeUndefined();
    const read = mockInvoke("list_signatures", {});
    await settle();
    const data = (await read) as { defaults: object; replyDefaults: object };
    expect(data.defaults).not.toHaveProperty("demo-1");
    expect(data.replyDefaults).not.toHaveProperty("demo-1");
  });
});

describe("new vs reply default signature", () => {
  beforeEach(async () => {
    mail.signatures = [];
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

  it("the composer asks for the default of its mode", () => {
    expect(composer).toContain("mail.defaultSignature(start.accountId, signatureKindFor(start.mode))");
    expect(composer).toContain("mail.defaultSignature(accountId, signatureKindFor(draft.mode))");
  });
});

describe("signature image budget", () => {
  it("refuses an image that would exceed the remaining budget", () => {
    const html = "<p>" + "x".repeat(1000) + "</p>";
    expect(imageFitsBudget(html, "data:image/png;base64,AAAA", 5000)).toBe(true);
    expect(imageFitsBudget(html, "data:image/png;base64," + "A".repeat(5000), 5000)).toBe(false);
    expect(imageFitsBudget("", "data:image/png;base64,AAAA", SIGNATURE_MAX_HTML_BYTES)).toBe(true);
  });

  it("the editor checks the budget for both pickers and says so", async () => {
    const editor = (await import("./components/RichTextEditor.svelte?raw")).default;
    expect(editor).toContain("fitsBudget(image.src)");
    expect(editor).toContain("fitsBudget(src)");
    expect(editor).toContain("does not fit in the space left");
    const sheet = (await import("./components/SignaturesSettings.svelte?raw")).default;
    expect(sheet).toContain("maxHtmlBytes={SIGNATURE_MAX_HTML_BYTES}");
  });
});

describe("canonical signature HTML", () => {
  const sent = '<p>Ana</p><img src="https://cdn.example/logo.png">';
  const canonical = '<p>Ana</p><img src="data:image/png;base64,AAAA" width="6" height="4">';

  it("is adopted when the editor still holds what was sent", () => {
    expect(adoptCanonical(sent, sent, canonical)).toBe(canonical);
  });

  it("nothing is adopted when nothing changed", () => {
    expect(adoptCanonical(canonical, canonical, canonical)).toBeNull();
    expect(adoptCanonical(sent, sent + "<p>more</p>", "<p>Ana</p><img src=\"https://cdn.example/logo.png\">")).toBeNull();
  });

  it("merges the embedded images into what the user typed meanwhile", () => {
    const typed = '<p>Ana, Acme</p><img src="https://cdn.example/logo.png" alt="logo"><p>more</p>';
    expect(adoptCanonical(sent, typed, canonical)).toBe(
      '<p>Ana, Acme</p><img src="data:image/png;base64,AAAA" alt="logo" width="6" height="4"><p>more</p>',
    );
  });

  it("never restores an image the user deleted meanwhile", () => {
    const deleted = "<p>Ana edited</p>";
    expect(adoptCanonical(sent, deleted, canonical)).toBeNull();
  });

  it("matches images by exact src, in order, even when the backend dropped one", () => {
    const sentTwo = '<img src="http://plain.example/a.png"><img src="https://cdn.example/b.png?x=1&amp;y=2"><img src="https://other.example/c.png">';
    const saved = '<img src="data:image/png;base64,BBBB" width="2" height="2"><img src="https://other.example/c.png">';
    const current = '<p>t</p><img src="https://other.example/c.png"><img src="https://cdn.example/b.png?x=1&amp;y=2" width="9">';
    expect(adoptCanonical(sentTwo, current, saved)).toBe(
      '<p>t</p><img src="https://other.example/c.png"><img src="data:image/png;base64,BBBB" width="9" height="2">',
    );
  });

  it("lists the remote images that were not embedded, decoding entities", () => {
    expect(remoteImageUrls(canonical)).toEqual([]);
    const html = '<img src="https://a.example/x.png?a=1&amp;b=2"><img src="data:image/png;base64,AA"><img src="https://a.example/x.png?a=1&amp;b=2"><img src="http://b.example/y.png"><img>';
    expect(remoteImageUrls(html)).toEqual(["https://a.example/x.png?a=1&b=2", "http://b.example/y.png"]);
  });

  it("the sheet adopts the saved HTML and skips images that already failed", async () => {
    const source = (await import("./components/SignaturesSettings.svelte?raw")).default;
    expect(source).toContain("adoptCanonical(sent, html, saved.html)");
    expect(source).toContain("[...failedImages]");
    expect(source).toContain("remoteImageUrls(saved.html)");
  });

  it("the store returns the canonical result and keeps only the signature in the list", async () => {
    const saved = await mail.saveSignature({ id: "", name: "Canon", html: "<p>c</p>" }, ["https://x.example/a.png"]);
    expect(saved.html).toBe("<p>c</p>");
    expect(mail.signatures.find((s) => s.id === saved.id)).toEqual({ id: saved.id, name: "Canon", html: "<p>c</p>" });
  });
});
