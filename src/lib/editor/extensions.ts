// TipTap building blocks shared by the composer and the signature editor.
import { mergeAttributes, Node } from "@tiptap/core";
import type { Editor } from "@tiptap/core";
import Image from "@tiptap/extension-image";
import { escapeHtml } from "#lib/format";
import type { Signature } from "#lib/types";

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

const DROPPED_ELEMENTS = "script,style,iframe,object,embed,form,link,meta,svg,math,template,noscript,base";

const ALLOWED_DATA_IMAGE = /^data:image\/(?:png|jpeg|gif|webp);base64,[a-z0-9+/=\s]+$/i;

function isAllowedImageSrc(src: string, allowHttpsImages: boolean): boolean {
  const trimmed = src.trim();
  return ALLOWED_DATA_IMAGE.test(trimmed) || (allowHttpsImages && /^https:\/\//i.test(trimmed));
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
    const src = img.getAttribute("src") ?? "";
    if (!isAllowedImageSrc(src, allowHttpsImages)) img.remove();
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
  return !isAllowedImageSrc(imgs[0].getAttribute("src") ?? "", allowHttpsImages);
}

/** Total decoded byte size of distinct base64 `data:image/...` URIs in HTML. */
export function inlineImageBytes(html: string): number {
  if (!html.includes("data:image/")) return 0;
  const seen = new Set<string>();
  let total = 0;
  for (const match of html.matchAll(/\bsrc\s*=\s*"(data:image\/[^"]+)"/gi)) {
    const uri = match[1];
    if (seen.has(uri)) continue;
    seen.add(uri);
    const comma = uri.indexOf(",");
    if (comma === -1) continue;
    const meta = uri.slice(5, comma).toLowerCase();
    if (!meta.endsWith(";base64")) continue;
    const compact = uri.slice(comma + 1).replace(/\s+/g, "");
    if (!compact) continue;
    const padding = compact.endsWith("==") ? 2 : compact.endsWith("=") ? 1 : 0;
    total += Math.max(0, Math.floor((compact.length * 3) / 4) - padding);
  }
  return total;
}

/**
 * Extends TipTap's Image so `width` and `height` attributes on the DOM `<img>`
 * stay in sync with `updateAttributes` when `ResizableNodeView` is active.
 */
export const ResizableImage = Image.extend({
  addNodeView() {
    const parent = this.parent?.();
    if (!parent) return null;
    return (props) => {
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

/** Initial editor content: an empty line for the user, the signature, then the quoted original. */
export function composeHtml(signature: Signature | null, quote: string): string {
  return `<p></p>${signature ? signatureBlockHtml(signature) : ""}${quote ? `<div data-mindy-quote>${quote}</div>` : ""}`;
}

/** Replaces the signature block in the editor (or inserts it above the quote); null removes it. */
export function applySignature(editor: Editor, signature: Signature | null) {
  const found: { block?: { from: number; to: number }; quoteAt?: number } = {};
  editor.state.doc.forEach((node, offset) => {
    if (node.type.name === "signatureBlock" && !found.block) {
      found.block = { from: offset, to: offset + node.nodeSize };
    }
    if (node.type.name === "quotedOriginal" && found.quoteAt === undefined) found.quoteAt = offset;
  });
  const html = signature ? signatureBlockHtml(signature) : "";
  const chain = editor.chain();
  if (found.block) {
    if (html) chain.insertContentAt(found.block, html).run();
    else chain.deleteRange(found.block).run();
  } else if (html) {
    chain.insertContentAt(found.quoteAt ?? editor.state.doc.content.size, html).run();
  }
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
