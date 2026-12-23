// @vitest-environment happy-dom
import type { Editor } from "@tiptap/core";
import { joinForward } from "@tiptap/pm/commands";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import RichTextEditor from "./RichTextEditor.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

afterEach(cleanup);

const IMAGE = "data:image/png;base64,AAAA";
const picked = { src: IMAGE, width: 120, height: 40, name: "logo.png" };

async function setup(props: Record<string, unknown> = {}) {
  const onchange = vi.fn();
  const view = render(RichTextEditor, { content: "<p>Ana</p>", label: "Signature", onchange, ...props });
  await tick();
  return { onchange, ...view };
}
const insertButton = () => screen.getByRole("button", { name: "Insert image" });

describe("RichTextEditor image insertion", () => {
  it("with a native picker, inserts the optimized image it returns and never opens the file input", async () => {
    const pickImage = vi.fn().mockResolvedValue(picked);
    const { onchange, container } = await setup({ pickImage });
    const fileClick = vi.spyOn(container.querySelector<HTMLInputElement>("input[type=file]")!, "click");
    await userEvent.setup().click(insertButton());
    await vi.waitFor(() => expect(onchange).toHaveBeenCalled());
    expect(pickImage).toHaveBeenCalledOnce();
    expect(fileClick).not.toHaveBeenCalled();
    const html = onchange.mock.calls.at(-1)![0] as string;
    expect(html).toContain(`src="${IMAGE}"`);
    expect(html).toContain('width="120"');
  });

  it("a cancelled native picker inserts nothing", async () => {
    const pickImage = vi.fn().mockResolvedValue(null);
    const { onchange } = await setup({ pickImage });
    await userEvent.setup().click(insertButton());
    await vi.waitFor(() => expect(pickImage).toHaveBeenCalled());
    await tick();
    expect(onchange.mock.calls.some(([html]) => String(html).includes("<img"))).toBe(false);
  });

  it("without a native picker, the button falls back to the image file input", async () => {
    const { container } = await setup();
    const input = container.querySelector<HTMLInputElement>("input[type=file]")!;
    expect(input.accept).toBe("image/*");
    const click = vi.spyOn(input, "click");
    await userEvent.setup().click(insertButton());
    expect(click).toHaveBeenCalledOnce();
  });

  it("refuses, with a message, an image that does not fit in the space left (both pickers)", async () => {
    const big = { ...picked, src: "data:image/png;base64," + "A".repeat(5000) };
    const { onchange } = await setup({ pickImage: vi.fn().mockResolvedValue(big), maxHtmlBytes: 1000 });
    await userEvent.setup().click(insertButton());
    expect((await screen.findByRole("alert")).textContent).toContain("does not fit in the space left");
    expect(onchange.mock.calls.some(([html]) => String(html).includes("<img"))).toBe(false);
  });

  it("a file chosen in the fallback input is refused the same way when it does not fit", async () => {
    const { onchange, container } = await setup({ maxHtmlBytes: 1000 });
    const input = container.querySelector<HTMLInputElement>("input[type=file]")!;
    const file = new File(["x".repeat(5000)], "big.png", { type: "image/png" });
    await userEvent.setup().upload(input, file);
    expect((await screen.findByRole("alert")).textContent).toContain("does not fit in the space left");
    expect(onchange.mock.calls.some(([html]) => String(html).includes("<img"))).toBe(false);
  });
});

describe("RichTextEditor toolbar keyboard navigation", () => {
  it("keeps all toolbar buttons out of the forward Tab path (tabindex=-1) until Alt+F10, then uses roving tabindex with arrows and Escape", async () => {
    const { container } = await setup();
    const toolbar = screen.getByRole("toolbar", { name: "Formatting" });
    const buttons = [...toolbar.querySelectorAll<HTMLButtonElement>("button")];
    expect(buttons.length).toBeGreaterThan(2);
    for (const btn of buttons) {
      expect(btn.getAttribute("tabindex")).toBe("-1");
    }

    const textbox = container.querySelector<HTMLElement>("[role=textbox]")!;
    textbox.focus();
    await fireEvent.keyDown(textbox, { key: "F10", altKey: true });
    await tick();

    expect(document.activeElement).toBe(buttons[0]);
    expect(buttons[0].getAttribute("tabindex")).toBe("0");
    for (const btn of buttons.slice(1)) {
      expect(btn.getAttribute("tabindex")).toBe("-1");
    }

    await fireEvent.keyDown(toolbar, { key: "ArrowRight" });
    await tick();
    expect(document.activeElement).toBe(buttons[1]);
    expect(buttons[1].getAttribute("tabindex")).toBe("0");
    expect(buttons[0].getAttribute("tabindex")).toBe("-1");

    await fireEvent.keyDown(toolbar, { key: "End" });
    await tick();
    expect(document.activeElement).toBe(buttons.at(-1));
    expect(buttons.at(-1)!.getAttribute("tabindex")).toBe("0");

    await fireEvent.keyDown(toolbar, { key: "Home" });
    await tick();
    expect(document.activeElement).toBe(buttons[0]);

    await fireEvent.keyDown(toolbar, { key: "ArrowLeft" });
    await tick();
    expect(document.activeElement).toBe(buttons.at(-1));

    await fireEvent.keyDown(toolbar, { key: "Escape" });
    await tick();
    expect(document.activeElement).toBe(textbox);
    for (const btn of buttons) {
      expect(btn.getAttribute("tabindex")).toBe("-1");
    }
  });
});

function pasteEvent(files: File[], html = "") {
  const event = new Event("paste", { bubbles: true, cancelable: true }) as ClipboardEvent;
  const items = files.map((file) => ({
    kind: "file" as const,
    type: file.type,
    getAsFile: () => file,
  }));
  Object.defineProperty(event, "clipboardData", {
    value: {
      files,
      items,
      types: html ? ["text/html", "Files"] : ["Files"],
      getData: (type: string) => (type === "text/html" ? html : ""),
    },
  });
  return event;
}

describe("RichTextEditor image paste and resize", () => {
  it("pastes a clipboard image File via prepareImage and inserts an inline image node", async () => {
    const prepareImage = vi.fn().mockResolvedValue(picked);
    const { container, onchange } = await setup({ prepareImage });
    const textbox = container.querySelector<HTMLElement>("[role=textbox]")!;
    const file = new File([new Uint8Array([137, 80, 78, 71])], "shot.png", { type: "image/png" });

    textbox.dispatchEvent(pasteEvent([file]));
    await vi.waitFor(() => expect(prepareImage).toHaveBeenCalledOnce());
    await vi.waitFor(() => expect(onchange.mock.calls.some(([html]) => String(html).includes(`src="${IMAGE}"`))).toBe(true));
  });

  it("uses the clipboard image File when pasted HTML has a single unusable blob/file img", async () => {
    const prepareImage = vi.fn().mockResolvedValue(picked);
    const { container, onchange } = await setup({ prepareImage });
    const textbox = container.querySelector<HTMLElement>("[role=textbox]")!;
    const file = new File([new Uint8Array([137, 80, 78, 71])], "copy.png", { type: "image/png" });

    textbox.dispatchEvent(pasteEvent([file], '<img src="blob:https://example.com/abc">'));
    await vi.waitFor(() => expect(prepareImage).toHaveBeenCalledOnce());
    await vi.waitFor(() => expect(onchange.mock.calls.some(([html]) => String(html).includes(`src="${IMAGE}"`))).toBe(true));
  });

  it("shows an alert message and inserts nothing when prepareImage rejects", async () => {
    const prepareImage = vi.fn().mockRejectedValue({ kind: "invalid", detail: "image_too_big" });
    const { container, onchange } = await setup({ prepareImage });
    const textbox = container.querySelector<HTMLElement>("[role=textbox]")!;
    const file = new File([new Uint8Array([1, 2, 3])], "huge.png", { type: "image/png" });

    textbox.dispatchEvent(pasteEvent([file]));
    expect((await screen.findByRole("alert")).textContent).toBeTruthy();
    expect(onchange.mock.calls.some(([html]) => String(html).includes("<img"))).toBe(false);
  });

  it("shows keyboard-accessible size presets when an image is selected and updates width/height", async () => {
    let ed!: Editor;
    const { onchange } = await setup({
      pickImage: vi.fn().mockResolvedValue({ src: IMAGE, width: 400, height: 200, name: "photo.png" }),
      onready: (instance: Editor) => { ed = instance; },
    });
    await userEvent.setup().click(insertButton());
    await vi.waitFor(() => expect(onchange.mock.calls.some(([h]) => String(h).includes("<img"))).toBe(true));

    let imgPos = -1;
    ed.state.doc.descendants((node, pos) => {
      if (node.type.name === "image" && imgPos === -1) imgPos = pos;
    });
    expect(imgPos).toBeGreaterThan(-1);
    ed.commands.setNodeSelection(imgPos);
    await tick();

    const smallBtn = await screen.findByRole("button", { name: "Small" });
    smallBtn.focus();
    await userEvent.setup().click(smallBtn);
    await vi.waitFor(() => {
      const html = ed.getHTML();
      expect(html).toContain('width="100"');
      expect(html).toContain('height="50"');
    });
    expect(document.activeElement).toBe(smallBtn);

    const mediumBtn = screen.getByRole("button", { name: "Medium" });
    mediumBtn.focus();
    await userEvent.setup().click(mediumBtn);
    await vi.waitFor(() => {
      const html = ed.getHTML();
      expect(html).toContain('width="200"');
      expect(html).toContain('height="100"');
    });
    expect(document.activeElement).toBe(mediumBtn);
  });

  it("keeps a remote image inside quotedOriginal mounted as an img when outside a signature block", async () => {
    let ed!: Editor;
    await setup({
      content: '<p>Reply</p><div data-mindy-quote><p>Orig <img src="https://quoted.example/pic.png"></p></div>',
      onready: (instance: Editor) => { ed = instance; },
    });
    const img = ed.view.dom.querySelector<HTMLImageElement>('[data-mindy-quote] img');
    expect(img).not.toBeNull();
    expect(img?.getAttribute("src")).toBe("https://quoted.example/pic.png");
  });

  it("never mounts a non-data img inside an ordinary signatureBlock, shows a placeholder, and preserves src in getHTML()", async () => {
    const remoteUrl = "https://evil.example/beacon.png";
    const origCreateElement = document.createElement.bind(document);
    const origCreateFragment = document.createDocumentFragment.bind(document);
    const createdImgs: HTMLImageElement[] = [];
    const createdFragments: DocumentFragment[] = [];

    const elSpy = vi.spyOn(document, "createElement").mockImplementation(((tagName: string, options?: ElementCreationOptions) => {
      const el = origCreateElement(tagName, options);
      if (tagName.toLowerCase() === "img") createdImgs.push(el as HTMLImageElement);
      return el;
    }) as typeof document.createElement);
    const fragSpy = vi.spyOn(document, "createDocumentFragment").mockImplementation(() => {
      const frag = origCreateFragment();
      createdFragments.push(frag);
      return frag;
    });

    let ed!: Editor;
    try {
      await setup({
        content: `<p>Body</p><div data-mindy-signature="ord1"><p>Ana <img src="${remoteUrl}"></p></div>`,
        onready: (instance: Editor) => { ed = instance; },
      });

      expect(ed.view.dom.querySelector(`img[src="${remoteUrl}"]`)).toBeNull();
      expect(ed.view.dom.querySelectorAll("img").length).toBe(0);
      const placeholder = screen.getByRole("img", { name: "Image not saved in the signature" });
      expect(placeholder.textContent).toContain("Image not saved in the signature");
      expect(ed.getHTML()).toContain(`src="${remoteUrl}"`);

      // Transaction (setContent) must also never create a live <img> with the remote URL.
      ed.commands.setContent(`<p>Updated</p><div data-mindy-signature="ord1"><p>Ana <img src="${remoteUrl}"></p></div>`);
      await tick();
      expect(ed.view.dom.querySelectorAll("img").length).toBe(0);
      expect(ed.getHTML()).toContain(`src="${remoteUrl}"`);

      for (const img of createdImgs) {
        expect(img.getAttribute("src")).not.toBe(remoteUrl);
      }
      for (const frag of createdFragments) {
        expect(frag.querySelector(`img[src="${remoteUrl}"]`)).toBeNull();
      }
    } finally {
      elSpy.mockRestore();
      fragSpy.mockRestore();
    }
  });

  it("still renders a data: image inside a signatureBlock as an img and keeps size presets working", async () => {
    let ed!: Editor;
    await setup({
      content: `<div data-mindy-signature="ord1"><p>Ana <img src="${IMAGE}" width="200" height="100"></p></div>`,
      onready: (instance: Editor) => { ed = instance; },
    });
    const img = ed.view.dom.querySelector<HTMLImageElement>('[data-mindy-signature="ord1"] img');
    expect(img).not.toBeNull();
    expect(img?.getAttribute("src")).toBe(IMAGE);
    expect(ed.view.dom.querySelector('[data-resize-wrapper]')).not.toBeNull();
  });

  it("never mounts a non-data signature image when joined out of signatureBlock, cleared, wrapper-changed, or prefixed with NBSP", async () => {
    const realImgs = (root: ParentNode) => [...root.querySelectorAll<HTMLImageElement>("img:not(.ProseMirror-separator)")];
    let ed!: Editor;
    await setup({
      content: '<p></p><div data-mindy-signature="ord1"><p>Ana <img src="https://evil.example/beacon.png"></p></div>',
      onready: (instance: Editor) => { ed = instance; },
    });
    expect(realImgs(ed.view.dom)).toHaveLength(0);

    // Delete on the empty line above the signature joins it into top-level prose.
    ed.commands.setTextSelection(1);
    joinForward(ed.state, ed.view.dispatch);
    await tick();
    expect(realImgs(ed.view.dom)).toHaveLength(0);

    // Clear formatting lifts nodes out of signatureBlock.
    ed.commands.setContent('<div data-mindy-signature="ord1"><p>Ana <img src="https://evil.example/beacon.png"></p></div>');
    ed.commands.selectAll();
    ed.commands.clearNodes();
    ed.commands.unsetAllMarks();
    await tick();
    expect(realImgs(ed.view.dom)).toHaveLength(0);

    // NBSP prefix before data: is not stripped by HTML URL parsing and must stay blocked.
    ed.commands.setContent('<div data-mindy-signature="ord1"><p><img src="\u00A0data:image/png;base64,AAAA"></p></div>');
    await tick();
    expect(realImgs(ed.view.dom)).toHaveLength(0);

    // In-place wrapper mutation turning quotedOriginal into signatureBlock must immediately unmount the live img.
    ed.commands.setContent('<div data-mindy-quote><p>Orig <img src="https://quoted.example/pic.png"></p></div>');
    await tick();
    expect(realImgs(ed.view.dom)).toHaveLength(1);
    const sigType = ed.schema.nodes.signatureBlock;
    ed.view.dispatch(ed.state.tr.setNodeMarkup(0, sigType, { signatureId: "ord1" }));
    await tick();
    expect(realImgs(ed.view.dom)).toHaveLength(0);
  });

  it("shows the Image size toolbar for a live remote image inside quotedOriginal and hides it for a blocked signature image", async () => {
    let ed!: Editor;
    await setup({
      content: '<p>Reply</p><div data-mindy-signature="ord1"><p><img src="https://sig.example/b.png"></p></div><div data-mindy-quote><p>Orig <img src="https://quoted.example/pic.png" width="400" height="200"></p></div>',
      onready: (instance: Editor) => { ed = instance; },
    });
    const positions: number[] = [];
    ed.state.doc.descendants((node, pos) => {
      if (node.type.name === "image") positions.push(pos);
    });
    expect(positions).toHaveLength(2);

    // Blocked signature image: toolbar stays hidden.
    ed.commands.setNodeSelection(positions[0]);
    await tick();
    expect(screen.queryByRole("group", { name: "Image size" })).toBeNull();

    // Live remote image inside quotedOriginal: toolbar shows.
    ed.commands.setNodeSelection(positions[1]);
    await tick();
    expect(screen.queryByRole("group", { name: "Image size" })).not.toBeNull();
  });

  it("prevents default navigation when clicking an external link inside RawSignatureBlock or prose", async () => {
    const rawHtml = '<table><tr><td><a href="https://dvdistribuidora.com.ar">Website</a></td></tr></table>';
    const { container } = await setup({
      content: '<p><a href="https://example.com">Prose link</a></p><div data-mindy-signature="raw1"></div>',
      resolveSignature: (id: string) => (id === "raw1" ? rawHtml : null),
    });

    const sigLink = container.querySelector<HTMLAnchorElement>('[data-mindy-signature="raw1"] a')!;
    expect(sigLink).not.toBeNull();
    const sigClick = new MouseEvent("click", { bubbles: true, cancelable: true });
    sigLink.dispatchEvent(sigClick);
    expect(sigClick.defaultPrevented).toBe(true);

    const sigTextClick = new MouseEvent("click", { bubbles: true, cancelable: true });
    sigLink.firstChild!.dispatchEvent(sigTextClick);
    expect(sigTextClick.defaultPrevented).toBe(true);

    const proseLink = container.querySelector<HTMLAnchorElement>('[role="textbox"] p a')!;
    expect(proseLink).not.toBeNull();
    const proseClick = new MouseEvent("click", { bubbles: true, cancelable: true });
    proseLink.dispatchEvent(proseClick);
    expect(proseClick.defaultPrevented).toBe(true);
  });

  it("calls onHtmlTextPaste when raw HTML is pasted from a code block carrying both text/plain and text/html", async () => {
    const onHtmlTextPaste = vi.fn();
    await setup({ onHtmlTextPaste });
    const raw = "<table><tr><td>Christian</td></tr></table>";
    const escapedHtml = `<pre><code>${raw.replace(/</g, "&lt;").replace(/>/g, "&gt;")}</code></pre>`;
    const event = new Event("paste", { bubbles: true, cancelable: true }) as ClipboardEvent;
    Object.defineProperty(event, "clipboardData", {
      value: {
        files: [],
        items: [],
        getData: (type: string) => (type === "text/plain" ? raw : type === "text/html" ? escapedHtml : ""),
      },
    });
    screen.getByRole("textbox").dispatchEvent(event);
    expect(onHtmlTextPaste).toHaveBeenCalledWith(raw);
    expect(event.defaultPrevented).toBe(true);
  });
});
