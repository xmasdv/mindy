// TipTap building blocks shared by the composer and the signature editor.
import { mergeAttributes, Node } from "@tiptap/core";
import type { Editor } from "@tiptap/core";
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
    const src = (img.getAttribute("src") ?? "").trim();
    const allowed = /^data:image\//i.test(src) || (allowHttpsImages && /^https:\/\//i.test(src));
    if (!allowed) img.remove();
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
