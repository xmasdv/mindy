// TipTap building blocks shared by the composer and the signature editor.
import { mergeAttributes, Node } from "@tiptap/core";
import type { Editor } from "@tiptap/core";
import Image, { type ImageOptions } from "@tiptap/extension-image";
import { DOMSerializer, type Node as ProseMirrorNode } from "@tiptap/pm/model";
import { NodeSelection, Plugin, TextSelection } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import { escapeHtml } from "#lib/format";
import { isDataImageUrl, needsHtmlMode, stripNonDataImages } from "#lib/signatures";
import type { Signature } from "#lib/types";

export { isDataImageUrl };

export interface RawSignatureBlockOptions {
  resolve: (id: string) => string | null;
}

function rawHtmlToPlainText(html: string): string {
  if (!html.trim()) return "";
  const doc = new DOMParser().parseFromString(html, "text/html");
  doc.querySelectorAll("br").forEach((br) => br.replaceWith("\n"));
  doc.querySelectorAll("tr").forEach((tr) => {
    const cells = tr.querySelectorAll(":scope > td, :scope > th");
    cells.forEach((cell, idx) => {
      if (idx > 0 && (cell.textContent ?? "").trim()) {
        cell.insertAdjacentText("beforebegin", " ");
      }
    });
    tr.insertAdjacentText("afterend", "\n");
  });
  doc.querySelectorAll("p, div, li, h1, h2, h3, h4, h5, h6, blockquote").forEach((el) => {
    el.insertAdjacentText("afterend", "\n");
  });
  return (doc.body.textContent ?? "")
    .replace(/[ \t]+\n/g, "\n")
    .replace(/\n[ \t]+/g, "\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

/** Atomic block node for HTML-mode signatures (tables, inline styles) resolved from saved signatures only. */
export const RawSignatureBlock = Node.create<RawSignatureBlockOptions>({
  name: "rawSignatureBlock",
  group: "block",
  atom: true,
  selectable: true,
  defining: true,
  addOptions() {
    return { resolve: () => null };
  },
  addAttributes() {
    return {
      signatureId: {
        default: "",
        parseHTML: (el) => el.getAttribute("data-mindy-signature") ?? "",
        renderHTML: (attrs) => ({ "data-mindy-signature": String(attrs.signatureId ?? "") }),
      },
    };
  },
  parseHTML() {
    return [
      {
        tag: "div[data-mindy-signature]",
        priority: 60,
        getAttrs: (el) => {
          if (typeof el === "string") return false;
          const id = el.getAttribute("data-mindy-signature") ?? "";
          const html = this.options.resolve(id);
          if (html === null || !needsHtmlMode(html)) return false;
          return { signatureId: id };
        },
      },
    ];
  },
  renderHTML({ node }) {
    const id = String(node.attrs.signatureId ?? "");
    return ["div", { "data-mindy-signature": id }];
  },
  renderText({ node }) {
    const id = String(node.attrs.signatureId ?? "");
    const resolved = this.options.resolve(id);
    return resolved ? rawHtmlToPlainText(resolved) : "";
  },
  addStorage() {
    return { refreshers: new Set<() => void>() };
  },
  addNodeView() {
    return ({ node }) => {
      const dom = document.createElement("div");
      let current = node;
      const render = (currentNode: typeof node) => {
        const id = String(currentNode.attrs.signatureId ?? "");
        dom.setAttribute("data-mindy-signature", id);
        dom.contentEditable = "false";
        const resolved = this.options.resolve(id);
        dom.innerHTML = resolved ? stripNonDataImages(resolved) : "";
      };
      render(current);
      const refresh = () => render(current);
      this.storage.refreshers.add(refresh);
      const blockLinkNavigation = (event: MouseEvent) => {
        const target = event.target;
        const el = target instanceof Element ? target : target instanceof globalThis.Node ? target.parentElement : null;
        if (el?.closest("a")) {
          event.preventDefault();
        }
      };
      dom.addEventListener("click", blockLinkNavigation);
      dom.addEventListener("auxclick", blockLinkNavigation);
      return {
        dom,
        update: (updatedNode) => {
          if (updatedNode.type !== this.type) return false;
          current = updatedNode;
          render(current);
          return true;
        },
        destroy: () => {
          dom.removeEventListener("click", blockLinkNavigation);
          dom.removeEventListener("auxclick", blockLinkNavigation);
          this.storage.refreshers.delete(refresh);
        },
      };
    };
  },
});

/** Wraps the signature in the message so switching signatures can replace it. */
export const SignatureBlock = Node.create({
  name: "signatureBlock",
  group: "block",
  content: "block+",
  defining: true,
  addAttributes() {
    return {
      signatureId: {
        default: "",
        parseHTML: (el) => el.getAttribute("data-mindy-signature") ?? "",
        renderHTML: (attrs) => ({ "data-mindy-signature": String(attrs.signatureId ?? "") }),
      },
    };
  },
  parseHTML() {
    return [{ tag: "div[data-mindy-signature]" }];
  },
  renderHTML({ HTMLAttributes }) {
    return ["div", mergeAttributes(HTMLAttributes), 0];
  },
});

/** Wraps the quoted original (reply) or forwarded message, so the signature goes above it. */
export const QuotedOriginal = Node.create({
  name: "quotedOriginal",
  group: "block",
  content: "block+",
  defining: true,
  parseHTML() {
    return [{ tag: "div[data-mindy-quote]" }];
  },
  renderHTML({ HTMLAttributes }) {
    return ["div", mergeAttributes(HTMLAttributes, { "data-mindy-quote": "" }), 0];
  },
});

/**
 * Where a click on the blank space under the text puts the cursor when the message ends with the signature: the
 * end of the author's own text. The browser would put it inside the signature, and what is typed there is lost
 * when the signature changes. Null when the message does not end with a signature.
 */
export function blankClickSelection(doc: ProseMirrorNode, quoteHidden = false): TextSelection | null {
  let at = doc.content.size;
  for (let i = doc.childCount - 1; i >= 0; i--) {
    const node = doc.child(i);
    at -= node.nodeSize;
    const { name } = node.type;
    if (name === "signatureBlock" || name === "rawSignatureBlock") {
      if (i === 0) return null;
      const near = TextSelection.near(doc.resolve(at), -1);
      return near instanceof TextSelection && near.head < at ? near : null;
    }
    const skipped = (node.isTextblock && node.childCount === 0) || (quoteHidden && name === "quotedOriginal");
    if (!skipped) return null;
  }
  return null;
}

const DROPPED_ELEMENTS = "script,style,iframe,object,embed,form,link,meta,svg,math,template,noscript,base";

const DATA_IMAGE_PREFIX = /^data:(image\/(?:png|jpeg|gif|webp));base64,([\s\S]*)$/i;
const BASE64_BODY = /^[A-Za-z0-9+/]+$/;

function isStrictBase64(s: string): boolean {
  if (s.length === 0 || s.length % 4 !== 0) return false;
  const pad = s.endsWith("==") ? 2 : s.endsWith("=") ? 1 : 0;
  if (pad === s.length) return false;
  const body = s.slice(0, s.length - pad);
  if (!BASE64_BODY.test(body)) return false;
  const last = body[body.length - 1];
  if (pad === 2) return "AQgw".includes(last);
  if (pad === 1) return "AEIMQUYcgkosw048".includes(last);
  return true;
}

/** Widest an image goes in when pasted or inserted: about the width of a mail body, so a big
 *  screenshot does not arrive at full size. Its original size stays one click away (Original). */
export const MAX_INSERT_WIDTH = 600;

export function insertSize(width?: number | null, height?: number | null): { width?: number; height?: number } {
  if (!width || width <= 0) return {};
  if (width <= MAX_INSERT_WIDTH) return height && height > 0 ? { width, height } : { width };
  return {
    width: MAX_INSERT_WIDTH,
    ...(height && height > 0 ? { height: Math.max(1, Math.round((height * MAX_INSERT_WIDTH) / width)) } : {}),
  };
}

function canonicalizeDataImageUri(raw: string): string | null {
  const trimmed = raw.trim();
  const match = DATA_IMAGE_PREFIX.exec(trimmed);
  if (!match) return null;
  const compact = match[2].replace(/\s+/g, "");
  if (!isStrictBase64(compact)) return null;
  return `data:${match[1].toLowerCase()};base64,${compact}`;
}

function canonicalizeImageSrc(src: string, allowHttpsImages: boolean): string | null {
  const dataUri = canonicalizeDataImageUri(src);
  if (dataUri) return dataUri;
  const trimmed = src.trim();
  return allowHttpsImages && /^https:\/\//i.test(trimmed) ? trimmed : null;
}

function parsePositiveInt(raw: string | null): number | null {
  if (!raw) return null;
  const trimmed = raw.trim();
  if (!/^\d+$/.test(trimmed)) return null;
  const n = Number(trimmed);
  return Number.isSafeInteger(n) && n > 0 ? n : null;
}

/**
 * Cleans HTML pasted into an editor before TipTap reads it. The editor schema
 * already keeps only supported formatting; this also removes remote images
 * (tracking beacons), scripts, inline styles and event handlers. The backend
 * sanitizes again on save and send.
 */
export function sanitizePastedHtml(html: string, allowHttpsImages = false): string {
  const doc = new DOMParser().parseFromString(html, "text/html");
  doc.querySelectorAll(DROPPED_ELEMENTS).forEach((el) => el.remove());
  doc.querySelectorAll("img").forEach((img) => {
    const canonical = canonicalizeImageSrc(img.getAttribute("src") ?? "", allowHttpsImages);
    if (!canonical) {
      img.remove();
      return;
    }
    img.setAttribute("src", canonical);
    const w = parsePositiveInt(img.getAttribute("width"));
    const h = parsePositiveInt(img.getAttribute("height"));
    img.removeAttribute("width");
    img.removeAttribute("height");
    if (w !== null) {
      const sized = insertSize(w, h);
      if (sized.width) img.setAttribute("width", String(sized.width));
      if (sized.height) img.setAttribute("height", String(sized.height));
    } else if (h !== null) {
      img.setAttribute("height", String(h));
    }
  });
  doc.querySelectorAll("*").forEach((el) => {
    for (const attr of [...el.attributes]) {
      const name = attr.name.toLowerCase();
      const unsafeLink = name === "href" && /^\s*(javascript|data|vbscript):/i.test(attr.value);
      if (name.startsWith("on") || name === "style" || name === "srcset" || unsafeLink) el.removeAttribute(attr.name);
    }
  });
  return doc.body.innerHTML;
}

/**
 * True when pasted HTML is just a single `<img>` whose `src` cannot be used
 * directly (e.g. `blob:`, `file:`, or a blocked `https:`), so a clipboard
 * image file accompanying the paste should be used instead.
 */
export function isSingleUnusableImageHtml(html: string, allowHttpsImages = false): boolean {
  if (!html.trim()) return false;
  const doc = new DOMParser().parseFromString(html, "text/html");
  const imgs = doc.body.querySelectorAll("img");
  if (imgs.length !== 1) return false;
  if ((doc.body.textContent ?? "").trim().length > 0) return false;
  return !canonicalizeImageSrc(imgs[0].getAttribute("src") ?? "", allowHttpsImages);
}

/** Total decoded byte size of distinct base64 `data:image/...` URIs in HTML. */
export function inlineImageBytes(html: string): number {
  if (!/data:image\//i.test(html)) return 0;
  const seen = new Set<string>();
  let total = 0;
  for (const match of html.matchAll(/\bsrc\s*=\s*"([^"]*)"/gi)) {
    const canonical = canonicalizeDataImageUri(match[1]);
    if (!canonical || seen.has(canonical)) continue;
    seen.add(canonical);
    const compact = canonical.slice(canonical.indexOf(",") + 1);
    const padding = compact.endsWith("==") ? 2 : compact.endsWith("=") ? 1 : 0;
    total += Math.max(0, Math.floor((compact.length * 3) / 4) - padding);
  }
  return total;
}

export interface ResizableImageOptions extends ImageOptions {
  /** Block every non-`data:` image in the editor (used by the signature editor). */
  blockNonDataImages: boolean;
  /** Returns placeholder text (and optional failed state) for a blocked image `src`. */
  placeholderForSrc?: (src: string) => { label: string; failed?: boolean };
  /** Registers a refresh callback for active placeholder node views. */
  registerPlaceholder?: (refresh: () => void) => () => void;
}

/**
 * Fail-closed check for whether an `image` node at `pos` must render as a
 * neutral placeholder instead of a live `<img>`. Inline `data:image/...` URIs
 * are always allowed; non-`data:` images are allowed ONLY inside
 * `quotedOriginal` (when `blockNonDataImages` is false) and never inside
 * `signatureBlock`, body prose, or when `pos` is unavailable.
 */
export function isImageBlockedInDoc(
  doc: ProseMirrorNode,
  pos: number | undefined,
  src: unknown,
  blockNonDataImages: boolean,
): boolean {
  if (isDataImageUrl(src)) return false;
  if (blockNonDataImages) return true;
  if (typeof pos !== "number" || pos < 0 || pos > doc.content.size) return true;
  const $pos = doc.resolve(pos);
  let inQuote = false;
  for (let d = $pos.depth; d > 0; d--) {
    const name = $pos.node(d).type.name;
    if (name === "signatureBlock") return true;
    if (name === "quotedOriginal") inQuote = true;
  }
  return !inQuote;
}

/**
 * Extends TipTap's Image so `width` and `height` attributes on the DOM `<img>`
 * stay in sync with `updateAttributes` when `ResizableNodeView` is active, and
 * non-`data:` signature/body images render as a neutral placeholder instead of a
 * live `<img>` element.
 */
export const ResizableImage = Image.extend<ResizableImageOptions>({
  addOptions() {
    const parent = this.parent?.() ?? ({} as ImageOptions);
    return {
      ...parent,
      blockNonDataImages: false,
      placeholderForSrc: undefined,
      registerPlaceholder: undefined,
    };
  },
  addProseMirrorPlugins() {
    const { blockNonDataImages } = this.options;
    return [
      ...(this.parent?.() ?? []),
      new Plugin({
        props: {
          // Attaching a node decoration whenever an image is blocked forces ProseMirror
          // to call `nodeView.update()` if an ancestor wrapper changes in place (e.g.
          // `setNodeMarkup` turning `quotedOriginal` into `signatureBlock`), so a live
          // `<img>` is immediately destroyed and rebuilt as a placeholder.
          decorations(state) {
            const decos: Decoration[] = [];
            state.doc.descendants((node, pos) => {
              if (node.type.name === "image" && isImageBlockedInDoc(state.doc, pos, node.attrs.src, blockNonDataImages)) {
                decos.push(Decoration.node(pos, pos + node.nodeSize, { "data-mindy-blocked": "1" }));
              }
            });
            return decos.length ? DecorationSet.create(state.doc, decos) : DecorationSet.empty;
          },
          handleDOMEvents: {
            dragstart(view, event) {
              const target = event.target as HTMLElement | null;
              if (target?.closest?.(".mindy-blocked-image")) {
                event.preventDefault();
                return true;
              }
              const sel = view.state.selection;
              if (
                sel instanceof NodeSelection &&
                sel.node.type.name === "image" &&
                isImageBlockedInDoc(view.state.doc, sel.from, sel.node.attrs.src, blockNonDataImages)
              ) {
                event.preventDefault();
                return true;
              }
              return false;
            },
          },
        },
      }),
    ];
  },
  addNodeView() {
    const parent = this.parent?.();
    if (!parent) return null;
    const { blockNonDataImages, placeholderForSrc, registerPlaceholder } = this.options;
    return (props) => {
      const getPos = () => (typeof props.getPos === "function" ? props.getPos() : undefined);
      const isBlocked = (node: ProseMirrorNode, pos: number | undefined) =>
        isImageBlockedInDoc(props.editor.state.doc, pos, node.attrs.src, blockNonDataImages);

      if (isBlocked(props.node, getPos())) {
        let current = props.node;
        const dom = document.createElement("span");
        dom.className = "mindy-blocked-image";
        dom.setAttribute("role", "img");
        dom.contentEditable = "false";
        dom.draggable = false;
        const renderPlaceholder = (node: ProseMirrorNode) => {
          const src = String(node.attrs.src ?? "");
          const info = placeholderForSrc?.(src) ?? { label: "Image not saved in the signature" };
          dom.setAttribute("aria-label", info.label);
          dom.textContent = info.label;
          if (info.failed) dom.setAttribute("data-state", "failed");
          else dom.removeAttribute("data-state");
        };
        renderPlaceholder(current);
        const unregister = registerPlaceholder?.(() => renderPlaceholder(current));
        return {
          dom,
          update: (updatedNode) => {
            if (updatedNode.type !== this.type) return false;
            if (!isBlocked(updatedNode, getPos())) return false;
            current = updatedNode;
            renderPlaceholder(current);
            return true;
          },
          ignoreMutation: () => true,
          destroy: () => {
            unregister?.();
          },
        };
      }

      const view = parent(props);
      const syncAttrs = (attrs: Record<string, unknown>) => {
        const img = view.dom.querySelector("img");
        if (!img) return;
        for (const key of ["width", "height"] as const) {
          const val = attrs[key];
          if (val != null && val !== "") {
            img.setAttribute(key, String(val));
            img.style[key] = `${val}px`;
          } else {
            img.removeAttribute(key);
            img.style[key] = "";
          }
        }
      };
      syncAttrs(props.node.attrs);
      const origUpdate = view.update?.bind(view);
      view.update = (node, decorations, innerDecorations) => {
        if (isBlocked(node, getPos())) return false;
        const ok = origUpdate ? origUpdate(node, decorations, innerDecorations) : true;
        if (ok) syncAttrs(node.attrs);
        return ok;
      };
      return view;
    };
  },
});

export function signatureBlockHtml(signature: Signature): string {
  return `<div data-mindy-signature="${escapeHtml(signature.id)}">${signature.html || "<p></p>"}</div>`;
}

/** Initial editor content: the optional body or empty line, the signature, then the quoted original. */
export function composeHtml(signature: Signature | null, quote: string, bodyHtml = ""): string {
  return `${bodyHtml || "<p></p>"}${signature ? signatureBlockHtml(signature) : ""}${quote ? `<div data-mindy-quote>${quote}</div>` : ""}`;
}

function isSignatureNodeName(name: string): boolean {
  return name === "signatureBlock" || name === "rawSignatureBlock";
}

/** Replaces the signature block in the editor (or inserts it above the quote); null removes it. */
export function applySignature(editor: Editor, signature: Signature | null) {
  const blocks: { from: number; to: number }[] = [];
  let quoteAt: number | undefined;
  editor.state.doc.forEach((node, offset) => {
    if (isSignatureNodeName(node.type.name)) {
      blocks.push({ from: offset, to: offset + node.nodeSize });
    }
    if (node.type.name === "quotedOriginal" && quoteAt === undefined) quoteAt = offset;
  });
  const html = signature ? signatureBlockHtml(signature) : "";
  let chain = editor.chain();
  for (let i = blocks.length - 1; i >= 1; i--) {
    chain = chain.deleteRange(blocks[i]);
  }
  if (blocks.length > 0) {
    if (html) chain.insertContentAt(blocks[0], html).run();
    else chain.deleteRange(blocks[0]).run();
  } else if (html) {
    chain.insertContentAt(quoteAt ?? editor.state.doc.content.size, html).run();
  }
}

/** Removes any `rawSignatureBlock` node (matching `signatureId` if given) from the editor. */
export function removeRawSignature(editor: Editor, signatureId?: string): boolean {
  const ranges: { from: number; to: number }[] = [];
  editor.state.doc.forEach((node, offset) => {
    if (node.type.name === "rawSignatureBlock" && (!signatureId || node.attrs.signatureId === signatureId)) {
      ranges.push({ from: offset, to: offset + node.nodeSize });
    }
  });
  if (ranges.length === 0) return false;
  let chain = editor.chain();
  for (let i = ranges.length - 1; i >= 0; i--) {
    chain = chain.deleteRange(ranges[i]);
  }
  return chain.run();
}

/** Removes every `rawSignatureBlock` node whose `signatureId` is not in `validIds`, returning the removed ids. */
export function removeMissingRawSignatures(editor: Editor, validIds: ReadonlySet<string>): string[] {
  const ranges: { from: number; to: number; id: string }[] = [];
  editor.state.doc.forEach((node, offset) => {
    if (node.type.name !== "rawSignatureBlock") return;
    const id = String(node.attrs.signatureId ?? "");
    if (!validIds.has(id)) ranges.push({ from: offset, to: offset + node.nodeSize, id });
  });
  if (ranges.length === 0) return [];
  let chain = editor.chain();
  for (let i = ranges.length - 1; i >= 0; i--) {
    chain = chain.deleteRange(ranges[i]);
  }
  chain.run();
  return ranges.map((r) => r.id);
}

/** Re-renders every `rawSignatureBlock` node view in the editor (e.g. after saved signatures reload). */
export function refreshRawSignatures(editor: Editor): boolean {
  const storage = (editor.storage as unknown as Record<string, { refreshers?: Set<() => void> }>).rawSignatureBlock;
  if (!storage?.refreshers?.size) return false;
  for (const refresh of storage.refreshers) refresh();
  return true;
}

const SIGNATURE_ID_RE = /^[A-Za-z0-9-]{1,64}$/;
const EMPTY_RAW_SIGNATURE_RE = /<div\s+data-mindy-signature="([A-Za-z0-9-]{1,64})"><\/div>/g;

/**
 * Inserts saved raw-signature HTML into empty `<div data-mindy-signature="ID"></div>`
 * wrappers on the serialized HTML string so `getHTML()` never places saved HTML into
 * live-document DOM nodes.
 */
export function injectRawSignatures(
  html: string,
  resolve: (id: string) => string | null,
  _isRaw?: (html: string) => boolean,
): string {
  if (!html.includes("data-mindy-signature")) return html;
  return html.replace(EMPTY_RAW_SIGNATURE_RE, (full, id: string) => {
    if (!SIGNATURE_ID_RE.test(id)) return full;
    const resolved = resolve(id);
    if (resolved === null) return full;
    return `<div data-mindy-signature="${id}">${resolved}</div>`;
  });
}

/**
 * Wraps `editor.getHTML` so serialization happens in an inert document and raw
 * signature blocks are injected as strings after ProseMirror serialization.
 */
export function wrapEditorGetHTML(editor: Editor, resolve: (id: string) => string | null): Editor {
  editor.getHTML = () => {
    const inertDoc = document.implementation.createHTMLDocument();
    const fragment = DOMSerializer.fromSchema(editor.schema).serializeFragment(editor.state.doc.content, {
      document: inertDoc,
    });
    const container = inertDoc.createElement("div");
    container.appendChild(fragment);
    return injectRawSignatures(container.innerHTML, resolve);
  };
  return editor;
}

/** Whether the editor document currently contains a quoted original node. */
export function hasQuotedOriginal(editor: Editor | null | undefined): boolean {
  if (!editor) return false;
  let found = false;
  editor.state.doc.forEach((node) => {
    if (node.type.name === "quotedOriginal") found = true;
  });
  return found;
}

/** Removes any quotedOriginal node from the editor document (undoable via editor history). */
export function removeQuotedOriginal(editor: Editor | null | undefined): boolean {
  if (!editor) return false;
  const ranges: { from: number; to: number }[] = [];
  editor.state.doc.forEach((node, offset) => {
    if (node.type.name === "quotedOriginal") {
      ranges.push({ from: offset, to: offset + node.nodeSize });
    }
  });
  if (ranges.length === 0) return false;
  let chain = editor.chain();
  for (let i = ranges.length - 1; i >= 0; i--) {
    chain = chain.deleteRange(ranges[i]);
  }
  return chain.run();
}
